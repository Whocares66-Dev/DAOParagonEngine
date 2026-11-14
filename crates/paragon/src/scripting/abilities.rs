//! Abilities (DAOLib dev/ABILITIES.md, read in the exe by lib-agent-2; dev/TURN_BASED.md, "A
//! command's timed phases"). One CommandUseAbility is one use, carried out by `use_abilities` for
//! the hero and the placed creatures alike (the hero has no Performer: its clips are not loaded,
//! and its use is timed without them). Its phases: the checks (`paragon_core::can_use`, the
//! queuing step 0x00743F50); the approach, into melee reach for a Range 0 ability, else to
//! ranges.gda's PrimaryRange (line of sight taken as clear: the level's ray test isn't wired); the
//! turn (stand-in: at once); COMMAND_PENDING on the caster's script (`ability_pending`); the
//! conjure, ConjureAnim and loops of its loop clip (`conjure_seconds`); ABILITY_CAST_START on
//! ability_core (`cast_start`: the scripts take the cost); the cast, CastAnim, whose impact comes
//! at a fixed fraction of it (stand-in: the engine's is the clip's animation event, which Paragon's
//! clips do not carry); at the impact, for an ability with a projectile, PROJECTILE_LAUNCHED
//! (`projectile_launched`: the scripts set the cooldown) and a projectile flying to the target's
//! place as it was at the launch (a small glowing ball, its model not drawn; prj_base's speeds
//! integrated simply, `Flight`), whose arrival queues ABILITY_CAST_IMPACT (`cast_impact`); without
//! one, CAST_IMPACT at once. The command completes at the step after the cast ends (`CastPhase::Done`), the projectile flying on
//! (read: the engine's projectile is an object of its own, made by the creature's slot 61 `0x006B6F60`; DAOLib
//! dev/ANIMATION.md:1132, dev/COMBAT.md:161 and dev/ABILITIES.md:91). An aimed ability (abi_base Flags
//! & 1, a bow talent) is shot as a ranged attack is: Aim, its loop, Fire and Withdraw (`CastPhase::Aimed`).

use super::approach::{Approach, Cx, Ranged, Walk, ranged_goal, walk};
use super::attack::{aim_wait_failure, approach_timeout, melee_place, shot_sight};
use super::install_data::InstallData;
use super::move_update::reach_asked;
use super::performer::effects::ability_impacts_of;
use super::performer::{BLEND, MOVE_BLEND, Performer, TABLE_ANIMATIONS, TRANSITION_BLEND, overlay_stance, play_stance};
use super::{ScriptCache, ScriptObject, ScriptTrace, ScriptWorld, creature_clock, with_functions};
use crate::creature::clipset::{ClipSet, Next, PAUSE_ROW};
use crate::vector::{ToCore, ToGlam};
use bevy::prelude::*;
use paragon_core::cast::{
    CAST_SECONDS, CONJURE_CLIP_SECONDS, Impacts, PROJECTILE_HEIGHT, cast_command_seconds, cast_end_row, cast_impacts,
    conjure_loop_from, plan_aimed,
};
use paragon_core::swing::{AIM, AIM_LOOP, FIRE, NO_SPACE, WITHDRAW};
use paragon_core::{
    ATTACK, CommandData, SUBACTION_ANIMATION, SUBACTION_CAST, SUBACTION_CONJURE, SUBACTION_PENDING, SUCCESSFUL,
    USE_ABILITY, World,
};
use std::time::Duration;

/// A cast clip's events (anim2-cast): when the projectile is made (9 Projectile Load), launched (10
/// Projectile Fire) and an area cast lands (7 Ability Cast Impact), seconds into the clip.
pub fn cast_events(install: &daolib_sys::Index, file: &str) -> [Option<f32>; 3] {
    let _phase = daolib_sys::profile::phase("cast_events");
    let stem = file.strip_suffix(".ani").unwrap_or(file);
    let events = install
        .read(&format!("{stem}.evt"))
        .ok()
        .and_then(|b| daolib_sys::clip_events(&b).ok())
        .unwrap_or_default();
    let first = |id: u32| events.iter().find(|e| e.id == id).map(|e| e.time as f32);
    [first(7), first(9), first(10)]
}
pub(super) use paragon_core::cast::MISSING_NODE_MS;
pub use paragon_core::performing::CASTS;

/// The projectile drawn: its radius in metres and the height above the feet it flies at (neither
/// read).
const PROJECTILE_RADIUS: f32 = 0.12;
/// m2da_base's Projectiles, prj_base.
const PROJECTILES: i32 = 1006;

/// The approach's countdown of the creature whose turn it is (`CCCreature::TickApproachTimer` 0x006A2D10), run in the host's part of
/// its statue block ([`super::world_pass::CreatureStatue`]): its one caller is the statue block of `CCCreature::Update` (0x006BE7F5, after
/// the threat table), so it ticks by the update's own milliseconds every turn the block is reached, whatever the command is doing, and
/// an approach armed in the turn's command step first ticks in the next turn's. The countdown is the creature's (+0xCEC); here it is
/// kept in the state of the command that armed it, an attack's, an ability's or a move to an object's.
pub(super) fn tick_approach(
    time: Res<Time>,
    world: Res<ScriptWorld>,
    pass: Res<super::world_pass::PassCreature>,
    mut creatures: Query<(&ScriptObject, Option<&mut Performer>, Option<&mut Casting>)>,
) {
    let mut turn = creatures.iter_many_mut(&pass.entities);
    while let Some(Ok((object, performer, casting))) = turn.fetch_next() {
        let update_ms = world
            .0
            .update_ms(object.0, time.delta_secs() * paragon_core::ai_slice::MS_PER_SECOND);
        if let Some(mut casting) = casting {
            casting.approach.tick_in_update(update_ms);
        }
        if let Some(mut performer) = performer {
            if let Some(attack) = performer.attack.as_mut() {
                attack.approach.tick_in_update(update_ms);
            }
            let p = &mut *performer;
            let searched = p.searching.as_mut().and_then(|s| match &mut s.then {
                super::route::Then::Object { timer } => timer.as_mut(),
                _ => None,
            });
            if let Some(timer) = searched.or(p.approach_timer.as_mut()) {
                timer.tick_in_update(update_ms);
            }
        }
    }
}

/// A creature's use-ability command under way.
#[derive(Component, Clone, Copy)]
pub struct Casting {
    command: u64,
    ability: i32,
    /// The target, OBJECT_INVALID for a ground target.
    target: u32,
    /// The ground target's place (the command's vector), the game's coordinates.
    point: Vec3,
    /// An object target's place when last seen alive, for a projectile launched after the target is gone.
    seen: Vec3,
    /// The item an item ability is used from (the command's object 1, or found by its string's tag), else OBJECT_INVALID.
    item: u32,
    row: paragon_core::AbilityRow,
    /// The distance between centres it is used from; none for the caster itself.
    reach: Option<f32>,
    /// Used from its place on the target's melee ring (`Range` 0 at another object: the UseAbility
    /// step queues sub-action 4, 0x00743F50; DAOLib dev/TURN_BASED.md), not from `reach` alone.
    melee: bool,
    /// The conjure's loop clip's row (`AbilityRow::conjure_loop_anim`).
    loop_anim: Option<i32>,
    flight: Option<paragon_core::Flight>,
    /// Whether the use approaches and turns, as its start read the caster's effects (`paragon_core::use_moves`).
    moves: paragon_core::UseMoves,
    /// The conjure's seconds as the start computed them (`paragon_core::conjure_seconds`), and the id of its held visual
    /// effect, 0 for none (the use's int 3, `paragon_core::add_conjure_effect`).
    conjure: f32,
    conjure_effect: i32,
    /// The stance the use asks ([`paragon_core::ability_stance`]), and whether its approach has yet had to move, the
    /// first run that must walk being the one that draws or sheathes over the legs (`CSSubActionHandler::ApproachRanged`
    /// 0x007AA200, past its within-band return).
    stance: Option<bool>,
    walked_off: bool,
    /// The turn to face the target (sub-action 39, 0x007A51F0) has begun: the arrival is not asked again.
    turning: bool,
    /// The approach's and the turn's sub-actions have had their first step (their `begin` on the progress record is once).
    approach_begun: bool,
    turn_begun: bool,
    /// The pending step saw its target and the ability's rules column 0xD97C90C5 has bit 0 (abi_base `Flags` & 1): it queued the
    /// aim steps (`QueueAimFireIfSeen`, 0x007A4DD0, called at 0x007A876F), which [`CastPhase::Aimed`] plays.
    aim_fire: bool,
    /// The walk into range, the same as an attack's (approach.rs); its timeout is the command's float 5 ([`approach_timeout`]).
    approach: Approach,
    phase: CastPhase,
    /// When the clip's "Projectile Load" (event 9) makes the projectile, for a use that flies one: `CCCreature::OnAnimEventProjectileLoad`
    /// (0x006B6F60, CALL 0x0069EBF0 at 0x006B729A) hands the caster's cast record to it and resets the caster's, at the load, not the launch.
    load: Option<f32>,
    /// The resistance of the record the load handed on, which the impact the launch makes carries.
    loaded: Option<i32>,
    /// The creature's seconds out of the scene (`paragon_core::scene_away`) the phase's animation times have been put back for.
    away: f64,
}

impl Casting {
    /// Puts the cast clip's events back by the seconds the creature has been out of the scene since last asked: its
    /// animation did not run (see `paragon_core::Scene::away`). The command's own end is a sub-action's wait, not the
    /// animation's, and stays.
    fn wait_for_scene(&mut self, away: f64) {
        let lost = (away - self.away) as f32;
        self.away = away;
        if lost > 0.0 {
            self.phase = self.phase.postponed(lost);
            self.load = self.load.map(|t| t + lost);
        }
    }

    /// The ability this use is conjuring, none before or past its conjure: what `CanUseAbility`'s last test asks
    /// (395779, "Ability is being cast"; DAOLib dev/ABILITIES.md, "Why an ability is greyed").
    pub fn conjuring(&self) -> Option<i32> {
        matches!(self.phase, CastPhase::Conjure { .. }).then_some(self.ability)
    }
}

/// The ability a creature's use is conjuring now ([`Casting::conjuring`]).
pub fn conjuring_of(casts: &Query<(&ScriptObject, &Casting)>, o: u32) -> Option<i32> {
    casts.iter().find(|(s, _)| s.0 == o).and_then(|(_, c)| c.conjuring())
}

impl CastPhase {
    /// The phase with its animation's event times `lost` seconds later (the aim's wait and the phases' ends are sub-actions').
    fn postponed(self, lost: f32) -> Self {
        match self {
            Self::Conjure { from, until, loop_from } => Self::Conjure {
                from,
                until,
                loop_from: loop_from.map(|(at, row)| (at + lost, row)),
            },
            Self::Cast {
                mut impacts,
                until,
                then,
            } => {
                impacts.postpone(lost);
                Self::Cast {
                    impacts,
                    until,
                    then: then.map(|(at, row, length, begun)| (at + lost, row, length, begun)),
                }
            }
            Self::Aimed {
                wait,
                loop_at,
                fire_at,
                withdraw_at,
                impact_at,
                impacted,
                until,
            } => Self::Aimed {
                wait,
                loop_at: loop_at.map(|t| t + lost),
                fire_at: fire_at.map(|t| t + lost),
                withdraw_at: withdraw_at.map(|t| t + lost),
                impact_at: impact_at + lost,
                impacted,
                until,
            },
            other => other,
        }
    }
}

/// A cast row a creature has no clip loaded for, timed from its own trees' clip (`Abilities::own_cast_timing`): the
/// command's seconds, the clip's events 7, 9 and 10 (`cast_events`), and each of its ability impacts' seconds.
struct OwnCast {
    command: f32,
    events: [Option<f32>; 3],
    impacts: Vec<f32>,
}

/// The clip of a cast row in a creature's animation set's trees, in the order the list has them; none where core's lookup falls
/// back to the pause (not a cast). The weapon set's tree is in the creature's animation set (0x006C1812 -> 0x006B78D0, DAOLib
/// dev/ANIMATION.md "Drawing"; `HasAnimation` 0x00694E70 asks each of its trees), and the talents' cast rows are there (#304).
fn own_cast_clip(
    install: &daolib_sys::Index,
    tree: &crate::world::level::ClipTree,
    trees: &paragon_core::animation::trees::TreeSet,
    row: i32,
) -> Option<String> {
    trees
        .ask("", |name| install.anim_clip_in_tree(&format!("{name}.anb"), row))
        .or_else(|| {
            let file = install.anim_clip(tree.appearance, tree.gender, row)?;
            (install.anim_clip(tree.appearance, tree.gender, 1).as_deref() != Some(file.as_str())).then_some(file)
        })
}

#[derive(Clone, Copy)]
enum CastPhase {
    Approach,
    /// The conjure, until when, and when its loop clip takes over from its start.
    Conjure {
        /// When the conjure sub-action began, for its progress bar (`CSSubActionHandler::StoreProgress` 0x007A3130).
        from: f32,
        until: f32,
        loop_from: Option<(f32, i32)>,
    },
    /// The use's own draw or sheathe before its cast clip (`CSSubActionHandler::UseAbility` 0x007A7440 puts sub-action 48 at
    /// the front of the list and 37 at the back: `CCObject::LinkSubAction` 0x0073CF20), until when.
    Stance {
        until: f32,
    },
    /// The cast: when it strikes (or launches), and when it ends.
    Cast {
        impacts: Impacts,
        until: f32,
        /// When the cast clip is done and the clip that follows it (cast-end, anim2-cast) takes
        /// over, its node and when it is over.
        then: Option<(f32, i32, f32, bool)>,
    },
    /// An aimed ability's shot (abi_base `Flags` & 1, a bow talent: after the conjure `0x007A4DD0` queues sub-action 37
    /// playing Aim 249, the aim 6 and 37 playing Fire 243 before the use; DAOLib dev/ABILITIES.md): when the aim's loop,
    /// Fire and Withdraw begin (each none once begun, or where the creature has no clip), when it strikes, and when it ends.
    Aimed {
        /// The aim's wait, sub-action 6, from when until when.
        wait: (f32, f32),
        loop_at: Option<f32>,
        fire_at: Option<f32>,
        withdraw_at: Option<f32>,
        impact_at: f32,
        impacted: bool,
        until: f32,
    },
    /// Every sub-action done (the last one, 8 or 37, has answered 1 and been taken off the list); the command ends with
    /// success at the creature's next step, not in this one (DAOLib 5996ac5, dev/script_commands/commands.md "Running a
    /// command", dev/TURN_BASED.md). `CCObject::RunCurrentCommand` (0x0073CB60) returns the last handler's answer,
    /// starting at 1: after a 1 it walks the list again from its head (0x0073CC84), so sub-actions finishing together all
    /// run in one call, and a 0 stops it with the frame's time spent (0x0073CC9D). Its 1 does not itself end anything:
    /// `CCObject::StepCommands` (0x0073D320) ends a current command with no sub-actions left (+0x14 == 0) through
    /// `ClearCurrentCommand(1, 1, 1, 0)` at the head of its next run. The events queued meanwhile run first: the world
    /// pass runs `AIMaster::Update` (0x0064AF00, `AIMaster::UpdateState` 0x0064AE30) before the objects' updates, and an
    /// impact queued with no delay (`AIMaster::AddEventDeltaTime` 0x0064ACE0 -> `AddEventNow` 0x0064A630, a list
    /// insert; DAOLib 5996ac5 dev/COMBAT.md:35) is delivered at that drain. So a CastAnim 0 use's impact (sub-action 8,
    /// 0x007A7440; dev/ABILITIES.md) runs while the use is still current, and an ExecuteEffect its script queues
    /// (Overwhelm's grab) clears it (-2) before it can end. The world holds the command as finished (`World::complete`,
    /// `World::finished`), and its step's head ends it (`paragon_core::end_finished_command`, at its turn in the world pass after
    /// the frame's drain), as every command's end is; the use waits here for that end, with the cast-end clip still to
    /// hand back to the pause (`Abilities::ended`'s `until`).
    /// The creature's next step is its next turn in the world pass: the AIMaster's time slice (DAOLib dev/TURN_BASED.md:209,
    /// per-AI-level budgets; `paragon_core::ai_slice`, `World_Update` 0x0064B010) can leave a creature un-updated for a
    /// frame, and `world_pass` runs each creature's step only at the turn the slice gives it.
    /// The finished sub-action is taken off the list by `CurrentActionQueue::RemoveSubAction` (0x00745240, the call at
    /// 0x0073CC65: every node of the command id off the list at +0xC) and its record let go by `SubActionPool::Release`
    /// (0x0073C810, the call at 0x0073CC7A), both in `RunCurrentCommand` (0x0073CB60) right after the handler's answer when
    /// that is not 0 (or the command was cleared meanwhile, -2); a 1 then goes on to the next sub-action.
    Done {
        keep: Option<(f32, AnimationNodeIndex)>,
    },
}

/// A projectile in flight (the engine's object made by the creature's slot 61, `0x006B6F60`).
#[derive(Component)]
pub struct Projectile {
    caster: u32,
    ability: i32,
    /// The item of an item ability (a grenade): carried to the impact.
    item: u32,
    /// The caster's cast record's result as the launch took it (`paragon_core::launch_record`, 0x006B6F60): the
    /// arrival's int 1.
    result: i32,
    /// Its prj_base row.
    row: i32,
    /// The caster's hook it is held at (abi_base's Crust_ID; 0 the node Prop01).
    crust: i32,
    /// Where it flies from, in the game's coordinates: where the caster held it.
    start: Vec3,
    target: u32,
    from: Vec3,
    to: Vec3,
    flight: paragon_core::Flight,
    launched: f32,
    /// The arrival as predicted at the launch (`Flight::seconds_to`, a 60 Hz prediction): for the launch sound's length
    /// and as the bound past which a flight that never moves is ended; the arrival itself is the per-frame flight's.
    arrives: f32,
    /// The flight (`paragon_core::Flying`, the one every projectile flies: `CProjectile::UpdateFlying`, 0x007E9170, stepping by
    /// each frame's own dt) and the game time of its last step.
    flying: paragon_core::Flying,
    last: f32,
    /// When it has struck: its target's health then, so the next frame (after the dispatcher has
    /// run the impact) can say what it did.
    struck: Option<Option<f32>>,
}

/// A depletable's current value as the scripts left it (PROPERTY_VALUE_CURRENT, 3), for the
/// trace: 7 health, 8 mana or stamina.
fn current_of(world: &World, object: u32, property: i32) -> Option<f32> {
    world.get(object)?.properties.get(&(property, 3)).copied()
}

/// What an ability's frame needs besides the caster's own components.
struct Abilities<'a> {
    ground: Option<&'a crate::movement::ground::Ground>,
    now: f32,
    /// The frame's milliseconds, the creature's own (`Time`).
    ms: f32,
    grid: Option<&'a mut crate::movement::walk::Grid>,
    world: &'a mut ScriptWorld,
    install: &'a daolib_sys::Index,
    cache: &'a mut ScriptCache,
    talks: Option<&'a crate::conversation::dialogue::Talks>,
    trace: &'a mut ScriptTrace,
    log: bool,
}

/// A caster's own components for the frame: its clips and players where it has them.
struct Caster<'a> {
    at: &'a Transform,
    /// The trees its animations are looked up by (its weapon set's among them), where it has a body.
    tree: Option<crate::world::level::ClipTree>,
    walker: &'a mut crate::world::level::Walker,
    performer: Option<&'a mut Performer>,
    player: Option<&'a mut AnimationPlayer>,
    transitions: Option<&'a mut ClipSet>,
}

impl Caster<'_> {
    /// The clip of an animation row and its length, where the creature has one loaded.
    fn clip(&self, row: i32) -> Option<(AnimationNodeIndex, f32)> {
        self.performer.as_ref()?.clips.get(&row).copied()
    }

    /// The events of a cast clip's row (`cast_events`).
    fn cast_events(&self, row: i32) -> [Option<f32>; 3] {
        self.performer
            .as_ref()
            .and_then(|p| p.cast_events.get(&row).copied())
            .unwrap_or_default()
    }

    /// The animation table's `row` played, `node` its clip (its row recorded by [`ClipSet::play`]).
    fn play(&mut self, row: i32, node: AnimationNodeIndex, repeat: bool) {
        self.play_with(row, node, repeat, BLEND);
    }

    /// `play` at another blend: a TransitionTo's (`TRANSITION_BLEND`).
    fn overlay_stance(&mut self, world: &mut World, object: u32, drawn: bool, now: f32) {
        match (self.performer.as_deref_mut(), self.player.as_deref_mut()) {
            (Some(performer), Some(player)) => overlay_stance(world, performer, player, object, drawn, now),
            _ => {
                // No performer to play it: the bytes change at once, as the clipless change does (0x007A28E8).
                if let Some(o) = world.get_mut(object) {
                    paragon_core::set_weapons_drawn(o, drawn, paragon_core::DrawnHand::Both);
                }
            }
        }
    }

    /// `0x007A4F90` with its overlay clear, as the use's sub-action 8 calls it: weapons not as asked get sub-action 48, whose
    /// clip's length is answered; weapons as asked only have the combat trees set to match, where the combat flag +0xB29 is not already the wanted
    /// state (0x007A509F, once `WeaponsDrawn` agrees with the wanted state, 0x007A4FDD) and the weapon set record is none (0x007A5099,
    /// 0x007A50CC, [`paragon_core::performing::as_asked_trees`]).
    fn full_stance(&mut self, world: &mut World, object: u32, drawn: bool, now: f32) -> Option<f32> {
        let (was, combat_state, has_weapon_set) = world.get(object).map_or((drawn, 0, false), |o| {
            (
                paragon_core::weapons_drawn(o),
                o.state.get("combat_state").copied().unwrap_or(0),
                // 0x007A50CC: the weapon set record (`CCCombatData` +0x1C) is not `s_weaponSetNone`, a record of -1.
                o.state.get(paragon_core::WEAPON_RECORD).copied().unwrap_or(-1) != -1,
            )
        });
        if was == drawn {
            // 0x007A509F, 0x007A50CC: weapons as asked leave the trees alone where the combat flag already is (`stance_wanted`) or
            // the creature has a weapon set record, else the combat trees follow.
            if let Some(performer) = self.performer.as_deref_mut()
                && let Some(on) =
                    paragon_core::performing::as_asked_trees(performer.stance_wanted, drawn, has_weapon_set)
            {
                performer.stance_wanted = on;
            }
            return None;
        }
        if let (Some(performer), Some(player), Some(transitions)) = (
            self.performer.as_deref_mut(),
            self.player.as_deref_mut(),
            self.transitions.as_deref_mut(),
        ) {
            return play_stance(world, performer, player, transitions, object, drawn, combat_state, now);
        }
        if let Some(o) = world.get_mut(object) {
            paragon_core::set_weapons_drawn(o, drawn, paragon_core::DrawnHand::Both);
        }
        None
    }

    /// What the main clip hands to when it is done (`ClipSet::then`).
    fn then(&mut self, next: Next) {
        if let Some(clips) = self.transitions.as_deref_mut() {
            clips.then(next);
        }
    }

    fn play_with(&mut self, row: i32, node: AnimationNodeIndex, repeat: bool, blend: Duration) {
        if let (Some(player), Some(transitions)) = (self.player.as_deref_mut(), self.transitions.as_deref_mut()) {
            let active = transitions.play(player, row, node, blend);
            if repeat {
                active.repeat();
            }
        }
    }

    /// Stopped where it is, its pause playing (a Performer's; the hero's walk.rs plays its own).
    fn stand(&mut self) {
        self.walker.stop_movement(true);
        if let Some(pause) = self.performer.as_ref().map(|p| p.pause) {
            self.play(PAUSE_ROW, pause, true);
        }
    }
}

impl Abilities<'_> {
    fn say(&mut self, line: String) {
        if self.log {
            info!("{line}");
        }
        self.trace.push(line);
    }

    fn with<T>(&mut self, call: impl FnOnce(&mut paragon_core::Functions<'_>) -> T) -> T {
        with_functions(self.world, self.install, self.cache, self.talks, call)
    }

    /// The use begun: the checks, then its state; or the command ended at once.
    fn begin(&mut self, object: u32, command: &CommandData, body: &Caster<'_>) -> Option<Casting> {
        let now = self.now;
        let ability = command.ints.first().copied().unwrap_or(0);
        // An object 0 no object answers is a use on the ground at the command's vector 0 (`paragon_core::use_target`).
        let target = paragon_core::use_target(
            &self.world.0,
            command.objects.first().copied().unwrap_or(paragon_core::OBJECT_INVALID),
        );
        let point = command.location.map_or(Vec3::ZERO, |l| l.position.glam());
        // The item an item ability is used from: the command's object 1, else found by its string 0's tag (CommandUseAbility's
        // sAbilitySourceItemTag; the UseAbility step, 0x00743F50).
        let given = command.objects.get(1).copied().unwrap_or(paragon_core::OBJECT_INVALID);
        let tag = command.strings.first().cloned().unwrap_or_default();
        self.say(format!(
            "{now:.2} s: object {object} begins command {USE_ABILITY} {:?} {:?}: ability {ability} at {target}{}",
            command.ints,
            command.floats,
            if tag.is_empty() {
                String::new()
            } else {
                format!(" with item {tag:?}")
            }
        ));
        let checked = self.with(|f| {
            let (mut row, item) = paragon_core::check_use_why(f, object, ability, &tag, given)?;
            // An archer's shot (Flags bit 0) flies the weapon's projectile, any other its own (0x006B71B8).
            row.projectile = paragon_core::ability_projectile(f, object, &row);
            // The engine's target test (0x00742E00), for every use (0x00744191-0x007441D4): a neutral target is no hostile
            // ability's, and no target only a ground ability's; the command ends at once with no mana spent.
            if !paragon_core::target_valid(f.world, object, target, row.target_type) {
                return Err((-1, "the target is not valid for the ability's target type".to_owned()));
            }
            let reach = if target == object {
                None
            } else if row.range == 0 && f.world.get(target).is_some() {
                Some(paragon_core::reach(f, object, target))
            } else if row.range == 0 && target == paragon_core::OBJECT_INVALID && command.location.is_some() {
                // A Range 0 use at a ground point: sub-action 14 with floats 0 and 1 left 0, so it walks to within 0.05 m of
                // the point (0x00743F50, 0x007A99B0; DAOLib dev/ABILITIES.md, "The ground target" [C]).
                Some(0.0)
            } else {
                Some(f.data.and_then(|d| row.reach(d)).unwrap_or(paragon_core::MAX_RANGE))
            };
            let (loops, loop_anim, flight, stance) = f.data.map_or((0, None, None, None), |d| {
                (
                    row.conjure_loops(d),
                    row.conjure_loop_anim(d),
                    paragon_core::Flight::read(d, row.projectile),
                    paragon_core::ability_stance(f.world, d, object, ability),
                )
            });
            // The conjure's loop clip counts only where it loops on the caster (`IsAnimationLooping`, 0x0074462A).
            let looping = loop_anim.is_some_and(|r| f.animation_loops(object, r));
            let moves = paragon_core::use_moves(f.world, f.data, object, target);
            Ok((row, item, reach, loops, loop_anim, flight, stance, looping, moves))
        });
        let (row, item, reach, loops, loop_anim, flight, stance, looping, moves) = match checked {
            Ok(c) => c,
            Err((status, why)) => {
                // A refusal queues no sub-action (`Commands::UseAbilityStart` 0x00743F50), and a command with none ends in
                // success at the next step (`CCObject::StepCommands` 0x0073D320). Eluvian: Deadly Strike ordered at a neutral
                // creature ended `success` one frame after it began.
                self.world.0.complete(object, SUCCESSFUL);
                // Why: the checks' own reason, else the target's validity for the ability's TargetType.
                self.say(format!(
                    "{now:.2} s: object {object} may not use ability {ability}: {status} ({why})"
                ));
                return None;
            }
        };
        // The step's checks passed: it writes the target at the creature's combat data +4 (0x00744204), before the approach.
        self.world.0.ability_target_written(object, target);
        let melee = target != object && row.range == 0 && self.world.0.get(target).is_some();
        // The conjure's length, its clip's speed and its visual effect, all made by the builder before the approach
        // (`Commands::UseAbilityStart` 0x00743F50: 0x007445D6..0x0074479A): the start clip's length, the loop clip's where it
        // loops, `loops` of it, or the command's time.
        let start = body.clip(row.conjure_anim).map_or(CONJURE_CLIP_SECONDS, |c| c.1);
        let looped = looping.then(|| {
            loop_anim
                .and_then(|r| body.clip(r))
                .map_or(CONJURE_CLIP_SECONDS, |c| c.1)
        });
        let command_time = command.floats.first().copied().unwrap_or(-1.0);
        let (conjure, effect) = if row.conjure_anim > 0 {
            let seconds = paragon_core::conjure_seconds(start, looped, loops, command_time);
            let speed = paragon_core::conjure_speed(start, looped, seconds);
            let ms = paragon_core::conjure_effect_ms(seconds, speed);
            let effect = self.with(|f| paragon_core::add_conjure_effect(f, object, row.conjure_vfx, ability, ms));
            (seconds, effect)
        } else {
            // No ConjureAnim: the builder's conjure block is skipped whole, whatever the command's time.
            (0.0, 0)
        };
        Some(Casting {
            command: command.id,
            ability,
            target,
            point,
            seen: point,
            item,
            row,
            reach,
            melee,
            loop_anim,
            flight,
            stance,
            moves,
            conjure,
            conjure_effect: effect,
            walked_off: false,
            turning: false,
            approach_begun: false,
            turn_begun: false,
            aim_fire: false,
            approach: Approach::new(now, approach_timeout(command)),
            phase: CastPhase::Approach,
            load: None,
            loaded: None,
            away: paragon_core::scene_away(&self.world.0, object),
        })
    }

    /// The use fails with a status (a sub-action's answer other than 0 or 1): the command ended at once if still the one
    /// under way (StepCommands 0x0073D3C3-0x0073D436), the creature standing. The end handler's clearing of a party
    /// member's target (0x00746D32) is the world's, at every end of a use (`World::command_completed`).
    fn end(&mut self, object: u32, state: &Casting, status: i32, body: &mut Caster<'_>) {
        let current = self.world.0.get(object).and_then(|o| o.current.as_ref()).map(|c| c.id);
        if current == Some(state.command) {
            self.world.0.complete(object, status);
        }
        self.ended(object, state, body, None, None);
        let now = self.now;
        self.say(format!(
            "{now:.2} s: object {object} ends ability {}: {status}",
            state.ability
        ));
    }

    /// Every sub-action of the use done (the last, 8 or 37, has answered 1): the command stays current, finished, and
    /// ends in success at the creature's next step unless something clears it first (`World::complete`;
    /// `CastPhase::Done`), with `keep` the cast-end clip still to hand back to the pause.
    fn finish(&mut self, object: u32, state: &mut Casting, keep: Option<(f32, AnimationNodeIndex)>) {
        let current = self.world.0.get(object).and_then(|o| o.current.as_ref()).map(|c| c.id);
        if current == Some(state.command) {
            self.world.0.complete(object, SUCCESSFUL);
        }
        state.phase = CastPhase::Done { keep };
    }

    /// The host's side of the use's end, however it ended: its melee place let go (the command's end, 0x00746BA0), and
    /// its body handed on: to `after`, a command that has taken over and plays its own clips (an
    /// attack's walk or swing, an ExecuteEffect's pose), with only its walk dropped; else with `until` a clip still
    /// playing (the cast's end) handing back to the pause at that time (the clip set's Done); else the pause now.
    fn ended(
        &mut self,
        object: u32,
        state: &Casting,
        body: &mut Caster<'_>,
        until: Option<(f32, AnimationNodeIndex)>,
        after: Option<i32>,
    ) {
        self.world.0.melee.release(object, None);
        if after.is_some_and(|k| k == ATTACK || k == paragon_core::EXECUTE_EFFECT) {
            body.walker.path.clear();
            body.walker.next = 0;
            return;
        }
        match (until, body.performer.as_deref_mut()) {
            (Some((_, clip)), Some(performer)) => {
                body.walker.path.clear();
                body.walker.next = 0;
                // The end clip hands back to the pause when it is done (0x00696C50), unless another clip has taken over.
                if let Some(clips) = body.transitions.as_deref_mut()
                    && clips.main() == Some(clip)
                {
                    clips.then(Next::looping(performer.pause, PAUSE_ROW));
                }
            }
            _ => {
                // A use that did not end in success has its pause played (the creature's slot 0xB0 with row 1, CALL at
                // 0x00746D07), which `stand` is; its form package's release after it (0x00706EB0) is the resource manager's,
                // replaced (ledger). A use that ended in success with no end clip (a talent with no end row) lets its cast clip play on to its
                // own end, where Done hands to the pause (0x00696C50), rather than cutting it at four fifths.
                let playing = matches!(state.phase, CastPhase::Done { .. })
                    && body.performer.is_some()
                    && match (body.player.as_deref(), body.transitions.as_deref()) {
                        (Some(player), Some(clips)) => {
                            clips.main().and_then(|m| player.animation(m)).is_some_and(|a| {
                                a.repeat_mode() == bevy::animation::RepeatAnimation::Never && !a.is_finished()
                            })
                        }
                        _ => false,
                    };
                if playing {
                    body.walker.path.clear();
                    body.walker.next = 0;
                    let pause = body.performer.as_ref().map_or_else(|| unreachable!(), |p| p.pause);
                    body.then(Next::looping(pause, PAUSE_ROW));
                } else {
                    body.stand();
                }
            }
        }
    }

    /// The conjure effects of the uses that ended other than in success (`Commands::UseAbilityEnd` 0x00746BA0, past the
    /// status test at 0x00746BE6; `World::failed_uses`): the ability's `ConjureVFX` (`CRules::GetInt` with the column hash
    /// 0x2B6BDC9F) taken off the creature where it names one (0x00746C29), each going to its cessation at once. A use that
    /// ends in success keeps its effect until the effect's own time is out (`add_conjure_effect`'s duration).
    fn take_failed_uses(&mut self) {
        for (object, ability) in std::mem::take(&mut self.world.0.failed_uses) {
            self.with(|f| {
                let row = f
                    .data
                    .and_then(|d| paragon_core::AbilityRow::read(d, ability))
                    .map_or(0, |r| r.conjure_vfx);
                if row != 0 {
                    paragon_core::remove_visual_effects(f, object, row, ability);
                }
            });
        }
    }

    /// Where the use is aimed: the target's place, else the ground point; none for a target gone
    /// or dead.
    fn aim(&self, state: &Casting) -> Option<Vec3> {
        if state.target == paragon_core::OBJECT_INVALID {
            return Some(state.point);
        }
        self.world
            .0
            .get(state.target)
            .filter(|_| !self.world.0.creature_dead(state.target))
            .map(|o| o.position.glam())
    }

    /// One frame of a use: the state while it goes on, and the projectile it launched this frame.
    fn carry_out(
        &mut self,
        object: u32,
        mut state: Casting,
        body: &mut Caster<'_>,
    ) -> (Option<Casting>, Option<Projectile>) {
        let now = self.now;
        let current = self
            .world
            .0
            .get(object)
            .and_then(|o| o.current.as_ref())
            .map(|c| (c.id, c.kind));
        if current.map(|c| c.0) != Some(state.command) {
            // Ended: by its step's head, in success, its sub-actions done (`CastPhase::Done`), or cleared before. An
            // attack put in its place plays its own walk or swing, perhaps already this frame (`carry_out`); an
            // ExecuteEffect, the use's own impact having queued it (Overwhelm's grab on its caster), its effect's pose.
            let (keep, how) = match state.phase {
                CastPhase::Done { keep } => (keep, "has ended"),
                _ => (None, "is cleared"),
            };
            self.ended(object, &state, body, keep, current.map(|c| c.1));
            self.say(format!("{now:.2} s: object {object}'s ability {} {how}", state.ability));
            return (None, None);
        }
        // The clip's events (a cast's impact, its projectile's load and launch, the clips that follow it) are the animation's,
        // which does not run while the creature is out of the scene; a CastAnim 0 use's impact is not one (sub-action 8 queues
        // it itself, 0x007A7440) and is scheduled in the step that raises it.
        state.wait_for_scene(paragon_core::scene_away(&self.world.0, object));
        // The clip's "Projectile Load" (0x006B6F60) before the launch: the cast record handed to the projectile, the caster's reset.
        if state.load.is_some_and(|at| now >= at) {
            state.load = None;
            // The record copied to the projectile and the caster's reset.
            state.loaded = Some(paragon_core::launch_record(&mut self.world.0, object).resistance); // CALL 0x006B72A2, CALL 0x006B72B0
            // The look-at's loaded set from 0x006B72DD, until the launch clears it (`RaiseProjectileLaunched` 0x006AFA40).
            if let Some(o) = self.world.0.get_mut(object) {
                o.creature.loaded.load_look_at(); // the stores at 0x006B72DD of 0x006B6F60
            }
        }
        match state.phase {
            CastPhase::Approach => self.approach(object, state, body),
            // Its sub-actions done, still current: it waits for its next step's head (0x0073D320) to end it.
            CastPhase::Done { .. } => (Some(state), None),
            CastPhase::Aimed {
                wait,
                mut loop_at,
                mut fire_at,
                mut withdraw_at,
                impact_at,
                mut impacted,
                until,
            } => {
                if now >= wait.0 && now < wait.1 {
                    let ray = self.with(|f| paragon_core::attack_sight_ray(f, object, state.target));
                    let failure = aim_wait_failure(
                        self.ground,
                        &self.world.0,
                        object,
                        state.target,
                        ray,
                        Some(state.point),
                        body.walker.facing,
                    );
                    if let Some(status) = failure {
                        self.end(object, &state, status, body);
                        return (None, None);
                    }
                }
                for (at, row, repeat, blend) in [
                    (&mut loop_at, AIM_LOOP, true, TRANSITION_BLEND),
                    (&mut fire_at, FIRE, false, BLEND),
                    (&mut withdraw_at, WITHDRAW, false, TRANSITION_BLEND),
                ] {
                    if at.is_some_and(|t| now >= t) {
                        *at = None;
                        if let Some((node, _)) = body.clip(row) {
                            body.play_with(row, node, repeat, blend);
                        }
                    }
                }
                let mut launched = None;
                if !impacted && now >= impact_at {
                    impacted = true;
                    launched = self.impact(object, &state, body);
                }
                state.phase = CastPhase::Aimed {
                    wait,
                    loop_at,
                    fire_at,
                    withdraw_at,
                    impact_at,
                    impacted,
                    until,
                };
                if now >= until {
                    self.finish(object, &mut state, None);
                }
                (Some(state), launched)
            }
            CastPhase::Stance { until } => {
                if now < until {
                    return (Some(state), None);
                }
                self.cast_clip(object, state, body, 0.0)
            }
            CastPhase::Conjure { from, until, loop_from } => {
                // Every run of the conjure asks the disabling flags again (0x007A66DA).
                if self.with(|f| paragon_core::conjure_disabled(f.world, f.data, object, state.row.ability_type)) {
                    self.end(object, &state, paragon_core::DISABLED, body);
                    return (None, None);
                }
                if let Some((from, row)) = loop_from
                    && now >= from
                {
                    if let Some((node, _)) = body.clip(row) {
                        body.play_with(row, node, true, TRANSITION_BLEND);
                    }
                    state.phase = CastPhase::Conjure {
                        from,
                        until,
                        loop_from: None,
                    };
                }
                // The conjure's step stores its progress (`CSSubActionHandler::Execute` 0x007A7300 -> `StoreProgress`): its time
                // over its length going on, full when it answers done.
                // Milliseconds: the sub-action record's elapsed (+0xC, field 0x415E) and length (+0x14, 0x4160) are in ms
                // (`SubAction::Read` 0x00744FC0; DAOLib dev/SAVES.md), which `StoreProgress` 0x007A3130 divides.
                let length = ((until - from) * 1000.0).round() as i32;
                // The elapsed ms, never past the length.
                let spent = (((now - from) * 1000.0).round() as i32).min(length); // record +0xC, `SubAction::Read` 0x00744FC0
                let result = i32::from(now >= until);
                self.progress_end(object, SUBACTION_CONJURE, spent, length, result);
                if now < until {
                    return (Some(state), None);
                }
                self.cast(object, state, body)
            }
            CastPhase::Cast {
                mut impacts,
                until,
                then,
            } => {
                let mut launched = None;
                let mut then = then;
                for _ in 0..impacts.due(now) {
                    launched = self.impact(object, &state, body).or(launched);
                }
                state.phase = CastPhase::Cast { impacts, until, then };
                // The cast clip done, the clip that follows it plays: the animation set's Done (0x00696C50), asked of the
                // clip set when the cast clip began (`cast_clip`); here only that it has begun is noted.
                if let Some((at, row, length, false)) = then
                    && now >= at
                {
                    then = Some((at, row, length, true));
                    state.phase = CastPhase::Cast { impacts, until, then };
                }
                if now >= until {
                    // The command is done a fifth of the cast and its end early; the end plays on and
                    // hands back to the pause when it is over (Done, 0x00696C50). It ends at the next step
                    // (`CastPhase::Done`).
                    let keep = match then {
                        Some((at, row, length, true)) => body.clip(row).map(|(node, _)| (at + length, node)),
                        _ => None,
                    };
                    self.finish(object, &mut state, keep);
                }
                (Some(state), launched)
            }
        }
    }

    /// The approach into range, then COMMAND_PENDING and the conjure.
    fn approach(
        &mut self,
        object: u32,
        mut state: Casting,
        body: &mut Caster<'_>,
    ) -> (Option<Casting>, Option<Projectile>) {
        let now = self.now;
        let (ability, target, point) = (state.ability, state.target, state.point.core());
        let Some(there) = self.aim(&state) else {
            self.end(object, &state, paragon_core::TARGET_DESTROYED, body);
            return (None, None);
        };
        state.seen = there;
        // The approach's sub-action takes its first step (`CSSubActionHandler::Execute` 0x007A7300 begins every sub-action's
        // progress): 4 for a melee use, 15 for another object, 14 for a point; none for the user itself.
        if !state.approach_begun {
            state.approach_begun = true;
            if state.moves.approach {
                let kind = paragon_core::approach_kind(state.row.range, state.target == paragon_core::OBJECT_INVALID);
                self.progress_begin(object, kind);
            }
        }
        let here = body.at.translation;
        let stop_left = super::approach::stop_left(
            self.install,
            &self.world.0,
            object,
            body.tree,
            body.walker,
            body.performer.as_deref(),
            body.player.as_deref(),
        );
        // A melee use walks to its place on the target's melee ring, as an attack does (-5 where the
        // ring has no room); any other to within its reach.
        let (arrived, goal) = if state.turning || !state.moves.approach {
            // The turn's sub-actions are separate from the approach's: the arrival is not asked again; and a use that queued
            // no approach (its caster may not move, or the target is itself) is where it is.
            (true, there.truncate())
        } else if state.melee {
            let place = melee_place(
                self.world,
                self.install,
                self.cache,
                self.talks,
                self.grid.as_deref_mut(),
                object,
                target,
            );
            let Some(place) = place else {
                self.end(object, &state, NO_SPACE, body);
                return (None, None);
            };
            let arrived = paragon_core::on_place(here.truncate().core(), place.core())
                || (reach_asked(self.world, state.approach.begun, target)
                    && self.with(|f| paragon_core::in_melee_reach(f, object, target, place.core())));
            (arrived, place)
        } else if let Some(reach) = state.reach {
            // The same sub-action 15 as an attack's (0x007AA200, flag 7 for a projectile: DAOLib dev/ABILITIES.md; the band and its cut,
            // dev/TURN_BASED.md:194): within the band of the target's place stored at the first run, and with a line of sight too,
            // else float 2 is cut a metre a run; given up (-6, no line of sight) where a cut would reach both spaces.
            let ray = self.with(|f| paragon_core::attack_sight_ray(f, object, state.target));
            let sees = state.row.projectile == 0
                || state.target == paragon_core::OBJECT_INVALID
                || shot_sight(self.ground, ray, state.target);
            let spaces = self.with(|f| paragon_core::ranged_spaces(f, object, state.target));
            // The least distance of an ability's approach is 0, so float 2 starts as the range. An approach that gives up for
            // want of a sight is an arrival too (sub-action 15 with flags 7 into the move update; DAOLib dev/ABILITIES.md, "An
            // ability's approach that gives up for want of a sight is an arrival too"), as an attack's is.
            // Floats 0 and 1 are the reach and 0: the band is about the goal, the target's place made safe (0x007A6CA0).
            let run = Ranged {
                here: here.truncate().core(),
                target: there.truncate().core(),
                most: reach,
                least: 0.0,
                sight: sees,
                spaces,
                stop_left,
            };
            let arrived = state.approach.ranged_over(run, || {
                ranged_goal(
                    self.world,
                    self.install,
                    self.cache,
                    self.talks,
                    self.grid.as_deref(),
                    object,
                    here.truncate(),
                    there,
                    reach,
                    0.0,
                )
                .core()
            });
            (
                arrived,
                state.approach.band_goal().map_or(there.truncate(), |goal| goal.glam()),
            )
        } else {
            (true, there.truncate())
        };
        if !arrived {
            if !state.walked_off {
                state.walked_off = true;
                if let Some(drawn) = state.stance {
                    body.overlay_stance(&mut self.world.0, object, drawn, now);
                }
            }
            // The ability's approach (sub-action 4, 15 or 14: 0x00743F50) runs the move update 0x007A9130 as an attack's does,
            // with each approach's flag 1 set, so it runs on a long path (#277; approach.rs).
            let ground = self.ground;
            let mut unblocked = paragon_core::in_way::Blocked::Clear;
            // A melee use's approach is `ApproachMelee` (sub-action 4), its look-ahead only toward a creature.
            let look_ahead = state.melee && super::approach::is_creature(&self.world.0, target);
            let cx = Cx {
                object,
                ms: self.ms,
                here: here.truncate(),
                z: here.z,
                world: &mut self.world.0,
                install: self.install,
                grid: self.grid.as_deref_mut(),
                walker: &mut *body.walker,
                blocked: body.performer.as_deref_mut().map_or(&mut unblocked, |p| &mut p.blocked),
                view: &|w, a, b| ground.is_none_or(|g| g.views(w, a, b)),
                look_ahead,
                stop_left,
            };
            match walk(&mut state.approach, cx, goal, true) {
                Walk::Ended(status) => {
                    self.end(object, &state, status, body);
                    return (None, None);
                }
                Walk::Going(Some(started)) => {
                    if started.first
                        && let Some((walk, rate)) = body.performer.as_ref().and_then(|p| p.cycle(started.running))
                        && let (Some(player), Some(transitions)) =
                            (body.player.as_deref_mut(), body.transitions.as_deref_mut())
                    {
                        transitions
                            .play_movement(player, walk, MOVE_BLEND)
                            .repeat()
                            .set_speed(rate);
                    }
                }
                Walk::Going(None) => {}
            }
            return (Some(state), None);
        }
        // In range: stop, turn to face the target, and ask the scripts.
        body.stand();
        if !state.turn_begun && state.moves.turn {
            state.turn_begun = true;
            let kind = paragon_core::turn_kind(state.target == paragon_core::OBJECT_INVALID);
            self.progress_begin(object, kind);
        }
        // The turn (sub-action 39 for an object target, 40 for a point: `CSSubActionHandler::TurnToward` 0x007A51F0): within a
        // degree nothing to do; else `SetDesiredFacing` gives the movement controller its state 4 (movement/walk.rs: out of
        // the first 30 degrees its turn clip, 59 or 61, at 120 degrees a second, 240 with the combat flag, else the fast turn),
        // and the command waits while the angle before the step is over a degree. A creature whose effects' flags have bit 2
        // fails -8. Vanilla's Heal on Wynne facing away takes 85 ms + 4.2 ms a degree longer than facing the target (Eluvian:
        // 269 ms at 55 degrees, 473 at 117, 635 at 160, 703 at 180), the turn clip's `angle / 240` seconds, Wynne's combat flag
        // being on. `TurnToward` also steps the controller itself for a creature not drawn (`turn_toward_update`, the byte +0xAA4).
        // The turn's goal: a point's own (TurnToPoint, sub-action 40, 0x007A6AF0); an object's (TurnToObject, 39, 0x007A69E0,
        // `turn_goal`) its position for an owner with a ranged weapon, else its strike point as seen from the owner.
        let goal = if !state.moves.turn {
            // No turn queued: the use goes on facing as it is.
            None
        } else if state.target == paragon_core::OBJECT_INVALID {
            Some(Some(there))
        } else {
            Some(
                self.with(|f| paragon_core::turn_goal(f, object, state.target))
                    .map(|goal| goal.glam()),
            )
        };
        if let Some(None) = goal {
            self.end(object, &state, paragon_core::FAILED, body);
            return (None, None);
        }
        let goal = goal.flatten();
        let way = goal.map_or(Vec3::ZERO, |g| g - body.at.translation);
        // `TurnToward` 0x007A51F0: a way under the float 1e-6 at 0x00B21168 is done at once (0x007A522A).
        if way.truncate().length_squared() > 1e-6 {
            let desired = f32::atan2(-way.x, way.y);
            // `CSSubActionHandler::TurnToward` (0x007A51F0, `paragon_core::turn_toward_run`), as the attack's turn: done within a
            // degree, -8 over it with the effects' bit 2 (0x007A5301), else the controller given the way to the target where it
            // now is each run (0x007A5345).
            let facing = body.walker.facing.to_degrees();
            let run = self.with(|f| paragon_core::turn_toward_run(f, object, way.core(), facing));
            if run == paragon_core::TurnRun::Disabled {
                self.end(object, &state, paragon_core::TURN_DISABLED, body);
                return (None, None);
            }
            let wait = run == paragon_core::TurnRun::Turning;
            if wait || state.turning {
                state.turning = true;
                // A later run within a degree still gives the controller the way and steps it once before it ends the turn (0x007A5345,
                // 0x007A534E); the first run within a degree returns at once (0x007A52D3) with no step.
                body.walker.turning = Some(desired);
                let (drawn, ms) = (
                    paragon_core::drawn(&self.world.0, object),
                    self.world.0.update_ms(object, self.ms),
                );
                crate::movement::transition::turn_toward_update(body.walker, drawn, desired, ms); // 0x007A534E
                if wait {
                    return (Some(state), None);
                }
                // The angle measured before the step at most a degree (0x007A53F8): `ClearMoveTarget` and `RequestStop`, no write of the
                // goal's own direction, so the facing stays where the last step put it, within a degree of it.
                body.walker.turning = None;
            }
        }
        // The builder queued no sub-action 50 for a row with an unreadable conjure column (`AbilityRow::conjure_unread`,
        // 0x00744576, 0x00744596, 0x007445B6): the approach and the turn were all there was, and the command ends after them.
        if state.row.conjure_unread {
            self.end(object, &state, SUCCESSFUL, body);
            return (None, None);
        }
        let mana = current_of(&self.world.0, object, 8);
        // Sub-action 50's first step begins its progress before the handler runs (`Execute` 0x007A7300), refused or not.
        self.progress_begin(object, SUBACTION_PENDING);
        let pending = self.with(|f| paragon_core::ability_pending(f, object, ability, target, state.item, point));
        if let Err(status) = pending {
            self.say(format!(
                "{now:.2} s: object {object}: COMMAND_PENDING refuses ability {ability}"
            ));
            self.end(object, &state, status, body);
            return (None, None);
        }
        self.say(format!(
            "{now:.2} s: object {object}: COMMAND_PENDING allows ability {ability} (mana {mana:?})"
        ));
        // `UseAbilityPending` (0x007A83F0) clears the creature's progress record once it has queued the conjure and the use.
        paragon_core::cast::sub_action_pending_done(&mut self.world.0, object);
        // Steps 7 and 8 are the conjure and the use below, copies of this step's data (the queueing at 0x007A86BD). The use's step 8 carries flag 1 = !(column & 1) (0x007A8704-0x007A870E), which the cast below reads as `Flags` & 1: no
        // instant impact for an aimed ability. With the bit set and the target seen the aim steps are queued (the column test at
        // 0x007A8752, `QueueAimFireIfSeen` at 0x007A876F).
        state.aim_fire = state.row.flags & 1 != 0
            && self.with(|f| paragon_core::queue_aim_fire_if_seen(f, object, state.target, state.point.core())); // the call at 0x007A876F
        // The conjure (sub-action 7), its first run (`paragon_core::conjure_first_run`): −8 for a disabling effect; with a
        // ConjureAnim its held visual effect started and the caster's walk dropped.
        let (ability_type, conjure_anim, effect) =
            (state.row.ability_type, state.row.conjure_anim, state.conjure_effect);
        let first = self.with(|f| {
            let data = f.data;
            paragon_core::conjure_first_run(f.world, data, object, ability_type, conjure_anim, effect)
        });
        match first {
            Err(status) => {
                self.end(object, &state, status, body);
                return (None, None);
            }
            Ok(true) => body.walker.drop_walk(),
            Ok(false) => {}
        }
        let start = body.clip(state.row.conjure_anim);
        let looped = state.loop_anim.and_then(|r| body.clip(r));
        let seconds = state.conjure;
        // The conjure's own draw or sheathe, over its clip, also with no clip for a conjure time of 0; a use with no
        // ConjureAnim has no conjure (0x007A66A0).
        if state.row.conjure_anim > 0
            && let Some(drawn) = state.stance
        {
            body.overlay_stance(&mut self.world.0, object, drawn, now);
        }
        if seconds > 0.0 {
            if let Some((node, _)) = start {
                body.play(state.row.conjure_anim, node, false);
            }
            let loop_from = state.loop_anim.and_then(|row| {
                conjure_loop_from(now, seconds, start.map(|c| c.1), looped.is_some()).map(|at| (at, row))
            });
            self.say(format!(
                "{now:.2} s: object {object} conjures ability {ability} for {seconds:.2} s"
            ));
            // The sub-action record's length is in ms (+0x14, field 0x4160, `SubAction::Read` 0x00744FC0).
            let length = (seconds * 1000.0).round() as i32;
            self.progress_begin(object, SUBACTION_CONJURE);
            self.progress_end(object, SUBACTION_CONJURE, 0, length, 0);
            state.phase = CastPhase::Conjure {
                from: now,
                until: now + seconds,
                loop_from,
            };
            return (Some(state), None);
        }
        self.cast(object, state, body)
    }

    /// A sub-action of this creature's use begins its first step: the progress record taken or held (`CSSubActionHandler::Execute`
    /// 0x007A7300, [`paragon_core::cast::sub_action_begin`]): every sub-action of the use does, whatever its kind; the dispatch has no
    /// list of kinds for the begin, only for the end's `StoreProgress`.
    fn progress_begin(&mut self, object: u32, kind: u32) {
        paragon_core::cast::sub_action_begin(&mut self.world.0, object, kind, 0);
    }

    /// After a step ([`paragon_core::cast::sub_action_end`]).
    fn progress_end(&mut self, object: u32, kind: u32, spent_ms: i32, length_ms: i32, result: i32) {
        paragon_core::cast::sub_action_end(&mut self.world.0, object, kind, spent_ms, length_ms, result);
    }

    /// Sub-action 8: ABILITY_CAST_START, then the cast clip played (or none, the impact at once).
    fn cast(
        &mut self,
        object: u32,
        mut state: Casting,
        body: &mut Caster<'_>,
    ) -> (Option<Casting>, Option<Projectile>) {
        let now = self.now;
        let (ability, target, point) = (state.ability, state.target, state.point.core());
        let mana = current_of(&self.world.0, object, 8);
        self.progress_begin(object, SUBACTION_CAST);
        // Sub-action 8's checks before CAST_START (0x007A7440; DAOLib 5996ac5 dev/ABILITIES.md, "The instant impact with
        // CastAnim 0 and the other answers of sub-action 8"), `paragon_core::cast_start`'s: −8 for a disabling effect, then
        // −1 for a `Range` 0 ability at another creature out of striking reach (the ring is not asked again).
        if let Err(status) = self.with(|f| paragon_core::cast_start(f, object, ability, target, state.item, point)) {
            self.say(format!(
                "{now:.2} s: object {object}'s ability {ability} fails before ABILITY_CAST_START ({status})"
            ));
            self.end(object, &state, status, body);
            return (None, None);
        }
        let after = current_of(&self.world.0, object, 8);
        self.say(format!(
            "{now:.2} s: object {object}: ABILITY_CAST_START {ability} on ability_core (mana {mana:?} -> {after:?})"
        ));
        // After CAST_START, the use's own stance (0x007A763B): its clip goes before the cast clip, sub-action 37; with no
        // cast clip the impact does not wait for it (0x007A7440 queues it there and then), the command does.
        let stance = state
            .stance
            .and_then(|drawn| body.full_stance(&mut self.world.0, object, drawn, now));
        if let Some(seconds) = stance {
            if state.row.cast_anim > 0 {
                state.phase = CastPhase::Stance { until: now + seconds };
                return (Some(state), None);
            }
            return self.cast_clip(object, state, body, seconds);
        }
        self.cast_clip(object, state, body, 0.0)
    }

    /// The use past CAST_START and its stance: the cast clip played (or none, the impact at once), the command lasting at
    /// least `hold`, a stance clip's time.
    fn cast_clip(
        &mut self,
        object: u32,
        mut state: Casting,
        body: &mut Caster<'_>,
        hold: f32,
    ) -> (Option<Casting>, Option<Projectile>) {
        let now = self.now;
        let ability = state.ability;
        // The stance's and the cast clip's sub-actions (37) begin here, as do the aim's.
        self.progress_begin(object, SUBACTION_ANIMATION);
        if state.aim_fire
            && let Some((aim, aim_length)) = body.clip(AIM)
        {
            return self.aimed(object, state, body, aim, aim_length);
        }
        // With CastAnim 0 the impact is raised at once only when the step's flag 1 is set, that is `Flags` & 1 clear
        // (0x007A7440, data flag 1 clear at 0x007A76AB: DAOLib 5996ac5 dev/ABILITIES.md). An aimed ability (`Flags` & 1) raises
        // none there in the exe, its shot's clips do (`0x007A4DD0`); a caster with no Aim clip (the hero, timed without clips)
        // comes here and gets the instant impact: Paragon's timing for it, with no shot clips to raise the shot's own.
        let clip = (state.row.cast_anim > 0).then(|| body.clip(state.row.cast_anim));
        // The impact comes from the cast animation's own event (0x007A7440, DAOLib dev/ABILITIES.md): a body whose
        // animation set has no such clip plays nothing, so the use ends at once with the cost paid and no impact,
        // no projectile and no cooldown (Eluvian: Arcane Bolt as a mouse or a stone golem). Only the rows a creature
        // is given clips for (`CASTS`): any other row's clip is not loaded, and its cast is timed by a stand-in.
        if matches!(clip, Some(None)) && body.performer.is_some() && CASTS.contains(&state.row.cast_anim) {
            self.say(format!(
                "{now:.2} s: object {object} has no cast clip (row {}) for ability {ability}: no impact",
                state.row.cast_anim
            ));
            // Sub-action 8 has returned 1: the use ends at the next step (`CastPhase::Done`).
            self.finish(object, &mut state, None);
            return (Some(state), None);
        }
        // A cast row the creature has no clip loaded for (a monster's own: the bear's Rage and Slam, 2023 and 2017) is
        // timed from the files, not by the hero's Arcane Bolt stand-in: `own_cast_timing`.
        // Loaded on demand too (`fetch_clips`, #304): the clip is then played, and still timed and struck from the files,
        // its command four fifths of its length and each of its event 7s an impact.
        let own = (clip.is_some() && !CASTS.contains(&state.row.cast_anim))
            .then(|| {
                self.own_cast_timing(
                    object,
                    state.row.cast_anim,
                    body.tree,
                    body.performer.as_ref().map(|p| p.clips.trees()),
                )
            })
            .flatten();
        let seconds = match clip {
            Some(Some((node, length))) => {
                body.play(state.row.cast_anim, node, false);
                own.as_ref().map_or(length, |own| own.command)
            }
            Some(None) => own.as_ref().map_or(CAST_SECONDS, |own| own.command),
            None => 0.0,
        };
        self.say(format!(
            "{now:.2} s: object {object} casts ability {ability} for {seconds:.2} s"
        ));
        // The cast clip and what follows it (cast-end 290 and 291 after the direct and the area cast:
        // the clip's TransitionTo), the command lasting four fifths of the two; the impact at the
        // clip's event: the projectile's launch (10), else its making (9), else the area's (7).
        let end_row = cast_end_row(state.row.cast_anim);
        let end = (end_row > 0).then(|| body.clip(end_row)).flatten();
        let events = own
            .as_ref()
            .map_or_else(|| body.cast_events(state.row.cast_anim), |own| own.events);
        // The projectile of a use that flies one is made at the clip's event 9 (`CCCreature::OnAnimEventProjectileLoad` 0x006B6F60).
        // A clip with no event 9 makes it at its launch (Paragon's own shape for a clip the exe would give no projectile).
        state.load = state.flight.and(events[1].or(events[2])).map(|load| now + load);
        // A clip of the creature's own trees with no projectile raises each of its event 7s (#304: Assault's four).
        let impacts = cast_impacts(
            own.as_ref().map(|own| own.impacts.as_slice()),
            state.flight.is_some(),
            events,
            now,
            seconds,
        );
        // A loaded cast clip: the command lasts sub-action 37's time, four fifths of the cast's step length over the
        // creature's own trees, a missing node counting -1 s (`cast_command_seconds`); the arcane horror's Cast Area has
        // no Cast Area end, so its area casts end at 1.01 s, not at its 2.27 s clip's end (#213; DAOLib 26f1d38). A time
        // of 0 or less leaves no time (0x007A1AE0, signed), so sub-action 37 reaches its phase switch in the run that
        // played the clip: `SubAction::RemainingMs` (0x007A1AE0, called at 0x007A464E) answers 0 for a duration of 0 or less, and
        // with its phase 0 and no TransitionTo asked the step answers 1 (0x007A4390). The cast then ends at its next step, and
        // the end resets the cast record (`Commands::EndShared` 0x00746900, `CastRecord::Reset` at 0x00746ABF), so an impact
        // not yet due finds the record's ability 0 and raises nothing (`RaiseAbilityImpact` 0x006AF488).
        let loaded = |r: i32| body.clip(r).map(|(_, length)| length);
        let timed = matches!(clip, Some(Some(_)))
            .then(|| {
                let trees = body.performer.as_ref().map(|p| p.clips.trees());
                self.cast_command_seconds(object, state.row.cast_anim, Some(&loaded), body.tree, trees)
            })
            .flatten();
        let (command, then) = match (clip, end) {
            (Some(Some((_, length))), Some((_, end_length))) => (
                timed.unwrap_or(0.8 * (length + end_length)),
                Some((now + length, end_row, end_length, false)),
            ),
            _ => (timed.unwrap_or(seconds), None),
        };
        // The cast clip's TransitionTo, played when it is done (Done, 0x00696C50, at 3.0).
        if then.is_some()
            && let Some((node, _)) = end
        {
            body.then(Next::once(node, end_row));
        }
        state.phase = CastPhase::Cast {
            impacts,
            until: now + command.max(hold),
            then,
        };
        // With no cast clip, the impact and the last sub-action's answer come in this same frame, the end at the next step.
        self.carry_out(object, state, body)
    }

    /// How long the use command of a cast row a creature has no loaded clip for lasts, and the cast clip's events, from
    /// the files. The cast is sub-action 37 with flag 3 (0x007A767F), whose duration is `L - L * 20 / 100` in integer
    /// milliseconds (0x007A44AE..0x007A44C7, 0x00694FE0), L being `AnimationStepLength` (0x006957A0): the cast clip plus
    /// its TransitionTo chain up to the first looping clip (DAOLib dev/ANIMATION.md, "Sub-action 8, the use"; dev/PARTY.md
    /// "Activating with an animation queues a Wait" has the other length, the single clip). Each clip is the creature's
    /// own (`InstallData::animation_length`, 0x00A5F7A0). None where the tree has no clip of its own for the row (core's
    /// lookup then falls back to the pause, which is not a cast).
    /// The clip is looked up in the animation set's trees in the list's order (`AnimBase::GetNodeById` 0x00A5E390 walks the
    /// tree names from index 0 and takes the first node found; the weapon set's tree is in the list, `own_cast_clip`), then
    /// in apr_base's (#304). With the clip's ability
    /// impacts (event 7), each raised in its turn (`CCCreature::OnAnimationEvent` 0x006C0BF0's case 7 ->
    /// `RaiseAbilityImpact` 0x006AF430): Assault's `sw_tal_aslt` has four, at 0.60, 1.23, 1.80 and 2.43 s, vanilla's
    /// four ABILITY_CAST_IMPACTs at those times with nHit 1 to 4 (Eluvian, #304).
    fn own_cast_timing(
        &self,
        object: u32,
        row: i32,
        tree: Option<crate::world::level::ClipTree>,
        trees: Option<&paragon_core::animation::trees::TreeSet>,
    ) -> Option<OwnCast> {
        let tree = tree.or_else(|| self.clip_tree(object))?;
        let fallback;
        let trees = match trees {
            Some(trees) => trees,
            None => {
                fallback = crate::creature::trees::appearance_set(self.install, tree.appearance, tree.gender);
                &fallback
            }
        };
        let file = own_cast_clip(self.install, &tree, trees, row)?;
        let command = self.cast_command_seconds(object, row, None, Some(tree), Some(trees))?;
        let impacts = ability_impacts_of(self.install, &file)
            .into_iter()
            .map(|(at, _)| at)
            .collect();
        Some(OwnCast {
            command,
            events: cast_events(self.install, &file),
            impacts,
        })
    }

    /// The trees an object's animations are looked up by, from the world where its body gives none: its appearance and
    /// gender, no weapon set.
    fn clip_tree(&self, object: u32) -> Option<crate::world::level::ClipTree> {
        super::approach::clip_tree_of(&self.world.0, object)
    }

    /// How long a cast's sub-action 37 lasts (flag 3 set by sub-action 8, 0x007A767F): `L - L * 20 / 100` integer
    /// milliseconds (0x007A44AE..0x007A44C7, 0x00694FE0), L the cast row's `AnimationStepLength` (0x006957A0,
    /// [`paragon_core::animation::animation_step_length`]) over the creature's own nodes. `loaded` answers for the rows a creature is given
    /// clips for (`CASTS`, its own nodes in its trees and its weapon style's, the pause fallback dropped: level.rs);
    /// any other row is looked up in its apr_base trees. None for an object without a body's data.
    fn cast_command_seconds(
        &self,
        object: u32,
        row: i32,
        loaded: Option<&dyn Fn(i32) -> Option<f32>>,
        tree: Option<crate::world::level::ClipTree>,
        trees: Option<&paragon_core::animation::trees::TreeSet>,
    ) -> Option<f32> {
        use paragon_core::Data;
        let tree = tree.or_else(|| self.clip_tree(object))?;
        let (appearance, gender) = (tree.appearance, tree.gender);
        let fallback;
        let trees = match trees {
            Some(trees) => trees,
            None => {
                fallback = crate::creature::trees::appearance_set(self.install, appearance, gender);
                &fallback
            }
        };
        let in_trees = |r: i32| trees.ask("", |name| self.install.anim_clip_in_tree(&format!("{name}.anb"), r));
        let data = InstallData::new(self.install, self.talks);
        let own_length = |r: i32| -> Option<f32> {
            if r == 0 {
                return None;
            }
            match loaded.filter(|_| CASTS.contains(&r)) {
                Some(loaded) => loaded(r),
                // The first tree of the creature's animation set that has the node (#304: the weapon set's among them).
                None => in_trees(r).map(|file| {
                    crate::creature::anim::read_clip(self.install, &file)
                        .ok()
                        .map_or(0.0, |clip| clip.length)
                }),
            }
        };
        // No node of its own in the creature's trees: the row's AnimName is asked of the model (0x005CB720, 0x00A5EE50; core's
        // `get_node_length_by_id`).
        let node = |r: i32| -> i32 {
            let named = data
                .m2da_string(TABLE_ANIMATIONS, "AnimName", r, "")
                .is_some_and(|n| !n.is_empty());
            paragon_core::animation::get_node_length_by_id(r, own_length(r), named)
        };
        let looping = |r: i32| data.m2da_int(TABLE_ANIMATIONS, "Type", r, "").unwrap_or(0) & 1 != 0;
        let next = |r: i32| data.m2da_int(TABLE_ANIMATIONS, "TransitionTo", r, "").unwrap_or(0);
        // The row's clip, where its events are read (the weapon set's node first, then apr_base's trees').
        let file = |r: i32| in_trees(r).or_else(|| self.install.anim_clip(appearance, gender, r));
        let step = paragon_core::animation::animation_step_length(
            &paragon_core::animation::StepRows {
                length_ms: &node,
                has_node: &|r| own_length(r).is_some(),
                loops: &looping,
                transition_to: &next,
                event_ms: &|r, id| file(r).and_then(|f| super::performer::clip_event_ms(self.install, &f, id as u32)),
                killer: paragon_core::killer_rows(&self.world.0, object),
            },
            row,
        );
        Some(cast_command_seconds(step))
    }

    /// An aimed ability's shot (`CastPhase::Aimed`), its steps as a ranged attack's (`Attacking::shoot`): Aim at its own
    /// length (the game plays a talent's at speed 1.0), the aim's loop for SetAimLoopDuration's seconds where the
    /// talent's scripts set one, Fire, its impact at Fire's ProjectileFire event (else half of it), then Withdraw.
    fn aimed(
        &mut self,
        object: u32,
        mut state: Casting,
        body: &mut Caster<'_>,
        aim: AnimationNodeIndex,
        aim_length: f32,
    ) -> (Option<Casting>, Option<Projectile>) {
        let now = self.now;
        let wait = self
            .world
            .0
            .get(object)
            .and_then(|o| o.creature.attack.aim_loop)
            .unwrap_or(0.0)
            .max(0.0);
        let fire = body.clip(FIRE);
        let fire_length = fire.map_or(0.0, |(_, length)| length);
        let withdraw = body.clip(WITHDRAW).filter(|_| fire.is_some());
        let fire_launch = body
            .performer
            .as_ref()
            .and_then(|p| p.cast_events.get(&FIRE))
            .and_then(|e| e[2]);
        let plan = plan_aimed(
            now,
            aim_length,
            wait,
            fire.map(|(_, length)| length),
            withdraw.map(|(_, length)| length),
            body.clip(AIM_LOOP).is_some(),
            fire_launch,
        );
        // The shot's projectile is made at Aim's ProjectileLoad (event 9), else at Fire's (`swing::plan_shot`'s arrow, 0x006B6F60).
        let load_of = |row: i32| {
            body.performer
                .as_ref()
                .and_then(|p| p.cast_events.get(&row))
                .and_then(|e| e[1])
        };
        state.load = load_of(AIM)
            .map(|at| now + at)
            .or_else(|| load_of(FIRE).zip(plan.fire_at).map(|(at, fire)| fire + at))
            .or(Some(plan.impact_at));
        body.play(AIM, aim, false);
        self.say(format!(
            "{now:.2} s: object {object} aims ability {}: aim {aim_length:.2} s, wait {wait:.2} s, fire {:.2} s",
            state.ability,
            fire_length + withdraw.map_or(0.0, |(_, length)| length)
        ));
        state.phase = CastPhase::Aimed {
            wait: plan.wait,
            loop_at: plan.loop_at,
            fire_at: plan.fire_at,
            withdraw_at: plan.withdraw_at,
            impact_at: plan.impact_at,
            impacted: false,
            until: plan.until,
        };
        self.carry_out(object, state, body)
    }

    /// The cast's impact: a projectile launched, or CAST_IMPACT queued now.
    fn impact(&mut self, object: u32, state: &Casting, body: &Caster<'_>) -> Option<Projectile> {
        let now = self.now;
        let (ability, target) = (state.ability, state.target);
        let to = destination(&self.world.0, state.target, state.point, state.seen);
        if let Some(flight) = state.flight {
            let point = to.core();
            self.with(|f| {
                if state.row.flags & 1 != 0 {
                    // A weapon-path projectile (an archer's talent): its arrow is spent as an attack's is.
                    paragon_core::shot_fired(f, object);
                }
                paragon_core::projectile_launched(f, object, ability, target, point) // slot 55's call, 0x00694F3A
            });
            // The record was handed on at the load (0x006B6F60, `Casting::load`, always due by the launch).
            let result = state.loaded.unwrap_or(paragon_core::CastRecord::RESET.resistance);
            let from = body.at.translation;
            let distance = from.truncate().distance(to.truncate());
            let seconds = flight.seconds_to(distance);
            self.say(format!(
                "{now:.2} s: object {object} launches projectile {} of ability {ability} at {target}: {distance:.1} m, {seconds:.2} s",
                state.row.projectile
            ));
            return Some(Projectile {
                caster: object,
                ability,
                item: state.item,
                result,
                row: state.row.projectile,
                crust: state.row.crust,
                start: from + Vec3::Z * PROJECTILE_HEIGHT,
                target,
                from,
                to,
                flight,
                launched: now,
                arrives: now + seconds,
                flying: paragon_core::Flying::new((from + Vec3::Z * PROJECTILE_HEIGHT).core()),
                last: now,
                struck: None,
            });
        }
        let health = current_of(&self.world.0, target, 7);
        if state.row.cast_anim > 0 {
            // A cast clip's impact is its animation's (its event 7, or event 9 with no projectile: 0x006B6F60 goes to
            // 0x006AF430(0)), raised from the cast record SetAbilityResult filled, `nHit` from 1; none when the record
            // is empty (ABILITIES.md, ANIMATION.md "Impact timing"). The impact has no int 3 here: int 3 is set only when the
            // record's event string is not empty (0x006AF53D), which only an event 7 assigns (`OnAnimationEvent` 0x006C0C63)
            // and `CastRecord::Reset` (0x00695420) empties; no event 7 has run on this path, as 0x006AF430(0)'s.
            let data = InstallData::new(self.install, self.talks);
            let raised = paragon_core::animation_impact(&mut self.world.0, Some(&data), object, "");
            self.say(format!(
                "{now:.2} s: object {object}: ABILITY_CAST_IMPACT {ability} of its cast clip (raised {raised}) at {target} (health {health:?})"
            ));
            return None;
        }
        // No cast clip: the use raises its impact itself (sub-action 8, 0x007A7440), nHit 0.
        let item = state.item;
        self.with(|f| paragon_core::cast_impact(f, object, ability, target, item, to.core(), &[]));
        self.say(format!(
            "{now:.2} s: object {object}: ABILITY_CAST_IMPACT {ability} at {target} (health {health:?})"
        ));
        None
    }
}

/// Where a projectile flies to (`CProjectile::GetDestination` 0x007E7120): the target's place while its object exists,
/// dead or not (the body stays and its model hook is read), else the point kept (`point` for a ground target, `seen` the
/// target's last place for an object one). A killed target is not the origin, which is a ground target's unset point.
fn destination(world: &World, target: u32, point: Vec3, seen: Vec3) -> Vec3 {
    paragon_core::cast::destination(world, target, point.core(), seen.core()).glam()
}

/// The parts of `use_abilities` that are not a creature's update, each frame before the creatures' updates: the melee
/// rings' sweep (Paragon's catch of the releases its own command ends miss) and the projectiles' flight, their own objects'
/// update (0x007E9170).
#[allow(clippy::too_many_arguments)]
pub(super) fn abilities_frame(
    time: Res<Time>,
    ground: Option<Res<crate::movement::ground::Ground>>,
    mut grid: Option<ResMut<crate::movement::walk::Grid>>,
    mut world: ResMut<ScriptWorld>,
    install: Res<crate::world::level::Install>,
    mut cache: ResMut<ScriptCache>,
    talks: Option<Res<crate::conversation::dialogue::Talks>>,
    mut trace_lines: ResMut<ScriptTrace>,
    mut commands: Commands,
    mut projectiles: Query<
        (
            Entity,
            &mut Projectile,
            &mut Transform,
            Has<crate::render::vfx::ModelEffect>,
        ),
        Without<ScriptObject>,
    >,
    mut projectile_sounds: MessageWriter<crate::audio::creature_sound::ProjectileSound>,
    shapes: crate::input::controls::CreatureShapes,
) {
    let now = creature_clock(&world);
    let mut abilities = Abilities {
        ground: ground.as_deref(),
        now,
        ms: time.delta_secs() * paragon_core::ai_slice::MS_PER_SECOND,
        // An approach's RequestPath lifts and puts back its mover's stamp in place, unannounced (`route::request_path`).
        grid: grid.as_mut().map(|g| g.bypass_change_detection()),
        world: &mut world,
        install: &install.0,
        cache: &mut cache,
        talks: talks.as_deref(),
        trace: &mut trace_lines,
        log: super::script_trace(),
    };
    abilities.take_failed_uses(); // 0x007421C1
    // The melee rings: places whose holders have stopped attacking their owner are let go, and the
    // creatures their owners perceive are recorded on the places they stand on.
    paragon_core::sweep_melee_rings(&mut abilities.world.0);
    // The projectiles the scripts fired fly as the others do, swept by the level's ray (0x007E9170).
    let ground = abilities.ground;
    let index = abilities.install;
    paragon_core::fly_projectiles(
        &mut abilities.world.0,
        &mut |a, b, m| {
            ground
                .and_then(|g| g.arrow_ray(a.to_array(), b.to_array(), m))
                .map(|(at, struck)| (paragon_core::math::Vec3::from_array(at), struck))
        },
        // `World::RaycastObjectIds` (0x00648FC0): the objects whose shapes the scene meets, the level's placeables' and the
        // creatures', in the order along the segment.
        &mut |world, a, b, m| {
            let mut met = ground.map_or_else(Vec::new, |g| g.object_ids(a.to_array(), b.to_array(), m));
            met.extend(shapes.object_ids(world, index, a.to_array(), b.to_array(), m));
            met.sort_by(|x, y| x.0.total_cmp(&y.0));
            met.into_iter().map(|(_, id)| id).collect()
        },
    );
    // The projectiles: each flies on, strikes on arriving, and says what it did the frame after.
    for (entity, mut p, mut at, drawn_as_model) in &mut projectiles {
        if let Some(health) = p.struck {
            let after = current_of(&abilities.world.0, p.target, 7);
            let line = format!(
                "{now:.2} s: projectile of ability {} struck {}: health {health:?} -> {after:?}",
                p.ability, p.target
            );
            abilities.say(line);
            if drawn_as_model {
                // It stays where it stopped and is removed as CProjectile's states 3 and 4 do
                // (render/vfx/projectile.rs's Landed): prj_base's ImpactTimeout and AlphaFade.
                commands
                    .entity(entity)
                    .remove::<Projectile>()
                    .insert(crate::render::vfx::Landed::of_row(&install.0, p.row));
            } else {
                commands.entity(entity).despawn();
            }
            continue;
        }
        // One frame of the flight, by the game clock's dt (a pause stops it): the aim re-read (the target where it stands,
        // else the point it was aimed at: 0x007E7120), the velocity and the move, the step swept against the level, and the
        // arrival within a step of the aim (0x007E9170).
        let dt = (now - p.last).max(0.0);
        p.last = now;
        let aim = abilities.world.0.get(p.target).map_or(p.to, |o| o.position.glam()) + Vec3::Z * PROJECTILE_HEIGHT;
        let ground = abilities.ground;
        let mut ray = |a: paragon_core::math::Vec3, b: paragon_core::math::Vec3, m: u32| {
            ground
                .and_then(|g| g.arrow_ray(a.to_array(), b.to_array(), m))
                .map(|(at, struck)| (paragon_core::math::Vec3::from_array(at), struck))
        };
        let (flight, caster, target) = (p.flight, p.caster, p.target);
        // The caster's space as it is now, asked at each sweep (`IsInsideCasterSpace` 0x007E6A10).
        let skip = abilities.with(|f| paragon_core::arrow_sweep_skip(f, caster));
        let mut roll = || abilities.world.0.random.crt_rand();
        let (stop, arrived) = p
            .flying
            .update(&flight, dt, aim.core(), skip, caster, target, &mut roll, &mut ray);
        at.translation = p.flying.at.glam();
        let paragon_core::math::Vec3 { x: vx, y: vy, .. } = p.flying.velocity;
        if drawn_as_model && vx.hypot(vy) > 1e-3 {
            at.rotation = Quat::from_rotation_z(-vx.atan2(vy));
        }
        if arrived && stop.is_none() && p.flying.lost() {
            // Past 1000 m it is removed with no impact (0x007E9630).
            commands.entity(entity).despawn();
            continue;
        }
        if arrived || stop.is_some() {
            // It lands where it stopped, else at the target's feet: the impact's vector 0 is the projectile's own position
            // (`QueueAbilityCastImpact` 0x007E71C0 from `RaiseImpact` 0x007E89F0, called by `Arrive` 0x007E90B0 at 0x007E961E),
            // its target the cast record's (+4); what a stop hit (+0x4C0, 0x007E9170) only drives `StickInTarget`, and the
            // attack record's result 5 (0x007E94A9) is an attack's alone (`RaiseAttackImpact`).
            let point = stop.map_or(aim - Vec3::Z * PROJECTILE_HEIGHT, |s| s.stuck.glam());
            let health = current_of(&abilities.world.0, p.target, 7);
            paragon_core::cast_impact_with(
                &mut abilities.world.0,
                p.caster,
                p.ability,
                p.target,
                p.item,
                point.core(),
                &[],
                p.result,
            );
            let line = format!(
                "{now:.2} s: projectile of ability {} arrives at {}: ABILITY_CAST_IMPACT queued (at {:.1} m/s)",
                p.ability,
                p.target,
                p.flying.speed()
            );
            abilities.say(line);
            p.struck = Some(health);
            projectile_sounds.write(crate::audio::creature_sound::ProjectileSound {
                shooter: p.caster,
                target: p.target,
                row: p.row,
                phase: crate::audio::creature_sound::ProjectilePhase::Arrived { hit: stop.is_none() },
            });
            if !drawn_as_model {
                at.scale = Vec3::ZERO;
            }
        }
    }
}

/// Each creature's use-ability command carried out (S5: abilities), and each projectile flown.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn use_abilities(
    time: Res<Time>,
    ground: Option<Res<crate::movement::ground::Ground>>,
    mut grid: Option<ResMut<crate::movement::walk::Grid>>,
    mut world: ResMut<ScriptWorld>,
    install: Res<crate::world::level::Install>,
    mut cache: ResMut<ScriptCache>,
    talks: Option<Res<crate::conversation::dialogue::Talks>>,
    mut trace_lines: ResMut<ScriptTrace>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut casters: Query<(
        Entity,
        &ScriptObject,
        &Transform,
        &mut crate::world::level::Walker,
        Option<&mut Performer>,
        Option<&mut AnimationPlayer>,
        Option<&mut ClipSet>,
        Option<&Casting>,
        Option<&ChildOf>,
        Option<&crate::world::level::ClipTree>,
    )>,
    (children, hooks, names, globals, roots): (
        Query<&Children>,
        Query<&crate::creature::model_parts::CrustHook>,
        Query<&Name>,
        Query<&GlobalTransform>,
        Query<&GlobalTransform, With<crate::world::level::LevelRoot>>,
    ),
    mut projectile_sounds: MessageWriter<crate::audio::creature_sound::ProjectileSound>,
    pass: Res<super::world_pass::PassCreature>,
) {
    let to_level = roots
        .single()
        .map_or(bevy::math::Affine3A::IDENTITY, |r| r.affine().inverse());
    let now = creature_clock(&world);
    let mut abilities = Abilities {
        ground: ground.as_deref(),
        now,
        ms: time.delta_secs() * paragon_core::ai_slice::MS_PER_SECOND,
        // An approach's RequestPath lifts and puts back its mover's stamp in place, unannounced (`route::request_path`).
        grid: grid.as_mut().map(|g| g.bypass_change_detection()),
        world: &mut world,
        install: &install.0,
        cache: &mut cache,
        talks: talks.as_deref(),
        trace: &mut trace_lines,
        log: super::script_trace(),
    };
    let mut turn = casters.iter_many_mut(&pass.entities);
    while let Some(item) = turn.fetch_next() {
        // An entity of the creature that is not of this query (no performer, a stale drawing) is passed by.
        let Ok((entity, object, at, mut walker, performer, player, transitions, casting, parent, tree)) = item else {
            continue;
        };
        let object = object.0;
        // An ability's use is a command of the creature's step, run at its turn in the time slice (World_Update 0x0064B010).
        let mut body = Caster {
            at,
            tree: tree.copied(),
            walker: &mut walker,
            performer: performer.map(Mut::into_inner),
            player: player.map(Mut::into_inner),
            transitions: transitions.map(Mut::into_inner),
        };
        let state = match casting {
            Some(c) => *c,
            None => {
                // The hero takes a use from its queue itself (carry_out does not run its
                // commands); a placed creature's carry_out has taken it as current already.
                let front = abilities
                    .world
                    .0
                    .get(object)
                    .filter(|o| o.current.is_none())
                    .and_then(|o| o.commands.front())
                    .map(|c| c.kind);
                if front == Some(USE_ABILITY) {
                    abilities.world.0.start_next(object);
                }
                // A use whose sub-actions are done waits for its step's end and is not begun again (`under_way`).
                let Some(command) = abilities
                    .world
                    .0
                    .under_way(object)
                    .cloned()
                    .filter(|c| c.kind == USE_ABILITY)
                else {
                    continue;
                };
                let Some(state) = abilities.begin(object, &command, &body) else {
                    continue;
                };
                state
            }
        };
        let (left, launched) = abilities.carry_out(object, state, &mut body);
        // A shape taken this frame (level.rs "changes shape") despawns the creature under the cast: the command is dropped
        // by the app's error handler (figure.rs), not each caller's `try_` form (#250: Howe's blood mage).
        match left {
            Some(s) => _ = commands.entity(entity).insert(s),
            None => _ = commands.entity(entity).remove::<Casting>(),
        }
        if let Some(mut p) = launched {
            // Released from where the caster held it (0x007E80E0 reads the hold node's place).
            if let Some(hold) =
                crate::render::vfx::hold_point(entity, p.crust, &children, &hooks, &names, &globals, to_level)
            {
                p.start = hold;
                p.flying = paragon_core::Flying::new(hold.core());
            }
            projectile_sounds.write(crate::audio::creature_sound::ProjectileSound {
                shooter: p.caster,
                target: p.target,
                row: p.row,
                phase: crate::audio::creature_sound::ProjectilePhase::Launched {
                    from: p.start,
                    to: p.to + Vec3::Z * PROJECTILE_HEIGHT,
                    seconds: p.arrives - p.launched,
                },
            });
            // Its look: prj_base's ModelName, an effect's model, played on it as it flies and
            // facing its way (vfx.rs); a sphere where it names none.
            let model = (p.row > 0)
                .then(|| install.0.worksheet_cell(PROJECTILES, p.row, "ModelName").ok())
                .flatten()
                .and_then(|c| c.text().map(str::to_owned))
                .filter(|m| !m.trim().is_empty());
            if let Some(model) = model {
                let way = (p.to - p.from).truncate();
                let turn = Quat::from_rotation_z(-way.x.atan2(way.y));
                let start = Transform::from_translation(p.start).with_rotation(turn);
                let mut spawned = commands.spawn((
                    Name::new(format!("projectile {model}")),
                    p,
                    start,
                    Visibility::default(),
                    crate::render::vfx::ModelEffect(model),
                ));
                if let Some(parent) = parent {
                    spawned.insert(ChildOf(parent.parent()));
                }
                continue;
            }
            let mesh = meshes.add(Sphere::new(PROJECTILE_RADIUS));
            let material = materials.add(StandardMaterial {
                base_color: Color::srgb(0.6, 0.7, 1.0),
                emissive: LinearRgba::rgb(4.0, 6.0, 12.0),
                unlit: true,
                ..default()
            });
            let start = Transform::from_translation(p.start);
            let mut spawned = commands.spawn((
                Name::new("projectile"),
                p,
                start,
                Mesh3d(mesh),
                MeshMaterial3d(material),
            ));
            if let Some(parent) = parent {
                spawned.insert(ChildOf(parent.parent()));
            }
        }
    }
    // The pass's uses that ended other than in success lose their conjure visuals now, in the frame they ended (the type's end
    // handler run by `CSCommandHandler::End`, CALL EAX at 0x007421C1).
    abilities.take_failed_uses(); // 0x007421C1
}

#[cfg(test)]
mod step_length_tests {
    use crate::scripting::performer::tree_clip;

    /// The arcane horror's own nodes (apr_base row 12, `c_arcanea_*.anb`), as `HasAnimation` (0x00694E70) asks each tree of its
    /// set: Cast Area 247 and Cast Direct end 290, but not Cast Area end 291 nor Talent: Threaten 149 (its taunt), which core's
    /// lookup would give the pause for.
    #[test]
    fn the_arcane_horrors_own_nodes() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let horror = crate::creature::trees::appearance_set(&install, 12, 1);
        assert!(tree_clip(&install, &horror, 247).is_some());
        assert!(tree_clip(&install, &horror, 290).is_some());
        assert!(!tree_clip(&install, &horror, 291).is_some());
        assert!(!tree_clip(&install, &horror, 149).is_some());
    }
}

/// A use whose sub-actions are done ends at the creature's next step, after the events queued meanwhile have run
/// (`CastPhase::Done`: RunCurrentCommand 0x0073CB60, StepCommands 0x0073D320, the world pass running AIMaster::Update
/// 0x0064AF00 before the objects). Skipped where there is no install (the frame's `Abilities` borrows an index).
#[cfg(test)]
mod cast_end_tests {
    use super::*;
    use paragon_core::{CLEARED, COMMAND_COMPLETE, EXECUTE_EFFECT, ObjectType};

    fn install() -> Option<std::sync::Arc<daolib_sys::Index>> {
        crate::test_support::install()
    }

    /// A caster with Overwhelm (90129, CastAnim 0) under way at a target, its use at the cast.
    fn casting(world: &mut World) -> (u32, u32, Casting) {
        let area = world.add(
            ObjectType::Area,
            "a",
            "a",
            world.module(),
            paragon_core::math::Vec3::ZERO,
        );
        let caster = world.add(ObjectType::Creature, "caster", "", area, paragon_core::math::Vec3::ZERO);
        let target = world.add(
            ObjectType::Creature,
            "target",
            "",
            area,
            Vec3::new(1.0, 0.0, 0.0).core(),
        );
        world.add_command(
            caster,
            CommandData {
                kind: USE_ABILITY,
                ints: vec![90129],
                objects: vec![target],
                ..CommandData::default()
            },
        );
        world.start_next(caster);
        let command = world.get(caster).unwrap().current.as_ref().unwrap().id;
        let state = Casting {
            command,
            ability: 90129,
            target,
            point: Vec3::ZERO,
            seen: Vec3::ZERO,
            item: paragon_core::OBJECT_INVALID,
            row: paragon_core::AbilityRow::default(),
            reach: Some(1.0),
            melee: true,
            loop_anim: None,
            flight: None,
            stance: None,
            moves: paragon_core::UseMoves {
                approach: true,
                turn: true,
            },
            conjure: 0.0,
            conjure_effect: 0,
            walked_off: false,
            turning: false,
            approach_begun: false,
            turn_begun: false,
            aim_fire: false,
            approach: Approach::default(),
            load: None,
            loaded: None,
            away: 0.0,
            // CastAnim 0: no clip, so the impact and the end of the sub-actions come at once (0x007A7440).
            phase: CastPhase::Cast {
                impacts: Impacts::at([0.0]),
                until: 0.0,
                then: None,
            },
        };
        (caster, target, state)
    }

    /// One frame of the use, as `use_abilities` runs it.
    fn frame(world: &mut ScriptWorld, install: &daolib_sys::Index, object: u32, state: Casting) -> Option<Casting> {
        let (mut cache, mut trace) = (ScriptCache::default(), ScriptTrace::default());
        let mut abilities = Abilities {
            ground: None,
            now: world.0.now as f32,
            ms: 16.0,
            grid: None,
            world,
            install,
            cache: &mut cache,
            talks: None,
            trace: &mut trace,
            log: false,
        };
        let at = Transform::default();
        let mut walker = crate::world::level::Walker::default();
        let mut body = Caster {
            at: &at,
            tree: None,
            walker: &mut walker,
            performer: None,
            player: None,
            transitions: None,
        };
        abilities.carry_out(object, state, &mut body).0
    }

    /// The events due now, as the next frame's dispatcher takes them: (kind, ints).
    fn due(world: &mut World) -> Vec<(i32, Vec<i32>)> {
        std::iter::from_fn(|| world.next_due_to())
            .map(|(_, q)| (q.event.kind, q.event.ints))
            .collect()
    }

    #[test]
    fn a_use_with_no_cast_anim_is_current_when_its_impact_runs() {
        let Some(install) = install() else { return };
        let mut world = ScriptWorld(World::default());
        let (caster, _, state) = casting(&mut world.0);
        // The frame of the cast: the impact queued, the use still current, no COMMAND_COMPLETE yet.
        let state = frame(&mut world, &install, caster, state).expect("the use waits for its next step");
        assert!(matches!(state.phase, CastPhase::Done { keep: None }));
        assert_eq!(
            world.0.get(caster).unwrap().current.as_ref().map(|c| c.kind),
            Some(USE_ABILITY)
        );
        let events = due(&mut world.0);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].0, paragon_core::ABILITY_CAST_IMPACT);
        // The impact's script queues ExecuteEffect in front (slot 0x1C, add behaviour 2): the use is cleared under it.
        let execute = CommandData {
            kind: EXECUTE_EFFECT,
            is_static: true,
            ..CommandData::default()
        };
        paragon_core::queue_command_front(&mut world.0, caster, execute, 2);
        // The next step's head finds it cleared: nothing to end.
        world.0.advance_step();
        assert!(frame(&mut world, &install, caster, state).is_none());
        let completes: Vec<_> = due(&mut world.0)
            .into_iter()
            .filter(|(kind, _)| *kind == COMMAND_COMPLETE)
            .collect();
        assert_eq!(completes.len(), 1);
        assert_eq!(completes[0].1[..2], [USE_ABILITY, CLEARED]);
    }

    /// `CCCreature::OnAnimEventProjectileLoad` (0x006B6F60 at 0x006B729A): the projectile's making, the clip's event 9, hands the
    /// caster's cast record on (its resistance is what the impact the launch makes carries), before the launch's own step.
    #[test]
    fn a_projectile_load_hands_the_cast_record_on() {
        /// Fixture: the resistance the cast record holds when the load runs.
        const RESISTANCE: i32 = 3;
        let Some(install) = install() else { return };
        let mut world = ScriptWorld(World::default());
        let (caster, _, mut state) = casting(&mut world.0);
        world.0.get_mut(caster).unwrap().creature.cast.resistance = RESISTANCE;
        state.load = Some(0.0);
        let state = frame(&mut world, &install, caster, state).expect("the use waits for its next step");
        assert_eq!((state.load, state.loaded), (None, Some(RESISTANCE)));
        assert!(
            world.0.get(caster).unwrap().creature.loaded.look_loaded,
            "the look-at's loaded set"
        );
    }

    /// Sub-action 8 fails a `Range` 0 use with -1, before CAST_START, where its creature target is out of striking reach
    /// (0x007A74FE-0x007A7553, `InStrikingReach` 0x006A3DC0).
    #[test]
    fn a_melee_use_out_of_striking_reach_fails_before_its_cast_start() {
        let Some(install) = install() else { return };
        let mut world = ScriptWorld(World::default());
        let (caster, target, state) = casting(&mut world.0);
        world.0.get_mut(target).unwrap().position = Vec3::new(10.0, 0.0, 0.0).core();
        let (mut cache, mut trace) = (ScriptCache::default(), ScriptTrace::default());
        let mut abilities = Abilities {
            ground: None,
            now: 0.0,
            ms: 16.0,
            grid: None,
            world: &mut world,
            install: &install,
            cache: &mut cache,
            talks: None,
            trace: &mut trace,
            log: false,
        };
        let at = Transform::default();
        let mut walker = crate::world::level::Walker::default();
        let mut body = Caster {
            at: &at,
            tree: None,
            walker: &mut walker,
            performer: None,
            player: None,
            transitions: None,
        };
        assert!(abilities.cast(caster, state, &mut body).0.is_none());
        let events = due(&mut world.0);
        assert!(events.iter().all(|(kind, _)| *kind != paragon_core::ABILITY_CAST_START));
        let complete = events
            .iter()
            .find(|(kind, _)| *kind == COMMAND_COMPLETE)
            .expect("the use completed");
        assert_eq!(complete.1[..2], [USE_ABILITY, -1]);
    }

    /// #304: a hurlock with mace and shield (apr_base 16, WS.anb) has its talents' cast rows in its weapon set's tree, as
    /// vanilla's casts show (Eluvian, Arl Eamon's estate): Shield Bash (CastAnim 147, `sw_tal_sbash` 1.567 s) began at
    /// 4.17 s, struck at 5.15 s and ended at 5.44 s; Assault (2001, `sw_tal_aslt` 3.433 s) began at 4.14 s, struck at 4.74,
    /// 5.37, 5.96 and 6.57 s and ended at 6.91 s. Both commands last four fifths of the clip (sub-action 37, 0x007A44AE),
    /// the impacts at the clip's events 7. Without the weapon set's tree both lasted -0.8 s and struck once at once.
    #[test]
    fn a_hurlocks_talents_are_timed_by_its_weapon_sets_clips() {
        let Some(install) = install() else { return };
        let mut world = ScriptWorld(World::default());
        let (mut cache, mut trace) = (ScriptCache::default(), ScriptTrace::default());
        let abilities = Abilities {
            ground: None,
            now: 0.0,
            ms: 16.0,
            grid: None,
            world: &mut world,
            install: &install,
            cache: &mut cache,
            talks: None,
            trace: &mut trace,
            log: false,
        };
        // A hurlock whose weapon set is WS: its appearance's trees and WS.anb after them (`built_trees`).
        let hurlock = crate::world::level::ClipTree {
            appearance: 16,
            gender: 1,
        };
        let mut with_ws = crate::creature::trees::appearance_set(&install, 16, 1);
        with_ws.apply(paragon_core::animation::trees::APPLY, "WS.anb", None);
        let bash = abilities
            .own_cast_timing(1, 147, Some(hurlock), Some(&with_ws))
            .expect("WS.anb's talent_charge");
        assert!((bash.command - 1.253).abs() < 0.01, "{}", bash.command);
        assert_eq!(bash.impacts.len(), 1);
        assert!((bash.impacts[0] - 0.967).abs() < 0.01, "{:?}", bash.impacts);
        let assault = abilities
            .own_cast_timing(1, 2001, Some(hurlock), Some(&with_ws))
            .expect("WS.anb's talent_flurry");
        assert!((assault.command - 2.746).abs() < 0.01, "{}", assault.command);
        let expected = [0.60, 1.23, 1.80, 2.43];
        assert_eq!(assault.impacts.len(), expected.len(), "{:?}", assault.impacts);
        for (got, want) in assault.impacts.iter().zip(expected) {
            assert!((got - want).abs() < 0.02, "{:?}", assault.impacts);
        }
        // Without its weapon set (the trees apr_base gives alone) the row is missing: the -1 s node, no clip.
        let bare = crate::creature::trees::appearance_set(&install, 16, 1);
        assert!(
            abilities
                .own_cast_timing(1, 147, Some(hurlock), Some(&bare))
                .is_none_or(|own| own.command < 0.0)
        );
    }

    #[test]
    fn a_use_nothing_clears_ends_in_success_at_its_next_step() {
        let Some(install) = install() else { return };
        let mut world = ScriptWorld(World::default());
        let (caster, _, state) = casting(&mut world.0);
        let state = frame(&mut world, &install, caster, state).expect("the use waits for its next step");
        assert!(due(&mut world.0).iter().all(|(kind, _)| *kind != COMMAND_COMPLETE));
        // Its runner again in the same step (no head between): it still waits, ended by nothing.
        let state = frame(&mut world, &install, caster, state).expect("still waiting");
        assert!(world.0.finished(caster));
        assert!(due(&mut world.0).iter().all(|(kind, _)| *kind != COMMAND_COMPLETE));
        // The next step's head ends it (`end_finished_command`, at its turn in the world pass), then the runner lets it go.
        world.0.advance_step();
        assert!(world.0.get(caster).unwrap().current.is_none());
        assert!(frame(&mut world, &install, caster, state).is_none());
        let completes: Vec<_> = due(&mut world.0)
            .into_iter()
            .filter(|(kind, _)| *kind == COMMAND_COMPLETE)
            .collect();
        assert_eq!(completes.len(), 1);
        assert_eq!(completes[0].1[..2], [USE_ABILITY, SUCCESSFUL]);
    }
}

#[cfg(test)]
mod destination_tests {
    use super::*;

    /// A cast clip's impact waits for the creature's return from out of the scene (its animation did not run), and the
    /// cast's end does not (`CCObject::DispatchAnimationEvents` 0x0069A600; DAOLib dev/COMBAT.md).
    #[test]
    fn a_casts_impacts_wait_for_the_creatures_return_and_its_end_does_not() {
        let phase = CastPhase::Cast {
            impacts: Impacts::at([1.0, 2.0]),
            until: 3.0,
            then: None,
        };
        let CastPhase::Cast { mut impacts, until, .. } = phase.postponed(0.5) else {
            unreachable!()
        };
        assert_eq!(impacts.due(1.4), 0);
        assert_eq!(impacts.due(2.6), 2);
        assert_eq!(until, 3.0);
    }
}

#[cfg(test)]
mod approach_timer_tests {
    use super::super::route::{Searching, Then};
    use super::*;
    use bevy::animation::graph::AnimationNodeIndex;
    use paragon_core::approach::Approach;

    /// A move to an object's countdown (+0xCEC) runs by the creature's update in its statue block (`TickApproachTimer`
    /// 0x006A2D10), its search's while the path is searched and the walk's after, and `ApproachTimedOut` (0x007A2210) reads it
    /// out only once the update's milliseconds have used its float 5 up, not by the clock.
    #[test]
    fn a_move_to_an_objects_countdown_runs_by_the_creatures_update() {
        /// Fixture: the command's float 5, one second.
        const TIMEOUT_S: f32 = 1.0;
        /// Fixture: the update given, 600 ms.
        const UPDATE: std::time::Duration = std::time::Duration::from_millis(600);
        let mut app = App::new();
        let mut time = Time::<()>::default();
        time.advance_by(UPDATE);
        app.insert_resource(time)
            .insert_resource(ScriptWorld(paragon_core::World::default()))
            .add_systems(Update, tick_approach);
        let timer = Some(Approach::new(0.0, Some(TIMEOUT_S)));
        let mut searching = Performer::new(AnimationNodeIndex::new(0), Default::default());
        searching.searching = Some(Searching {
            command: 1,
            goal: Vec3::ZERO,
            range: (0.0, 0.0),
            calls: 0,
            then: Then::Object { timer },
        });
        let mut walking = Performer::new(AnimationNodeIndex::new(0), Default::default());
        walking.approach_timer = timer;
        /// Fixture: the searching creature's id.
        const SEARCHING: u32 = 1;
        /// Fixture: the walking creature's id.
        const WALKING: u32 = 2;
        /// Fixture: the id of a creature whose turn it is not.
        const OFF_TURN: u32 = 3;
        let a = app.world_mut().spawn((ScriptObject(SEARCHING), searching)).id();
        let b = app.world_mut().spawn((ScriptObject(WALKING), walking)).id();
        let off_turn = app
            .world_mut()
            .spawn((
                ScriptObject(OFF_TURN),
                Performer::new(AnimationNodeIndex::new(0), Default::default()),
            ))
            .id();
        app.world_mut().get_mut::<Performer>(off_turn).unwrap().approach_timer = timer;
        app.insert_resource(super::super::world_pass::PassCreature {
            entities: vec![a, b],
            ..Default::default()
        });
        let timer_of = |app: &mut App, e: Entity| {
            let mut p = app.world_mut().get_mut::<Performer>(e).unwrap();
            let p = &mut *p;
            let searched = p.searching.as_mut().and_then(|s| match &mut s.then {
                Then::Object { timer } => *timer,
                _ => None,
            });
            searched.or(p.approach_timer).unwrap()
        };
        app.update();
        for e in [a, b] {
            assert!(!timer_of(&mut app, e).timed_out());
        }
        app.update();
        for e in [a, b] {
            assert!(timer_of(&mut app, e).timed_out());
        }
        // Not this creature's turn: its countdown waits.
        assert_eq!(
            timer_of(&mut app, off_turn).countdown_ms,
            (TIMEOUT_S * paragon_core::ai_slice::MS_PER_SECOND) as i32
        );
    }
}
