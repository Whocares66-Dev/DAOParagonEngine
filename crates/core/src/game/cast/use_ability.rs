//! One CommandUseAbility carried out (DAOLib dev/ABILITIES.md, read in the exe by lib-agent-2; dev/TURN_BASED.md, "A
//! command's timed phases"), for the hero and the placed creatures alike. Its phases: the checks ([`crate::can_use`], the
//! queuing step 0x00743F50); the approach, into melee reach for a Range 0 ability, else to ranges.gda's PrimaryRange; the
//! turn; COMMAND_PENDING on the caster's script ([`crate::game::combat::ability::ability_pending`]); the conjure, ConjureAnim and loops of its
//! loop clip ([`crate::game::combat::ability::conjure_seconds`]); ABILITY_CAST_START on ability_core ([`crate::game::combat::ability::cast_start`]: the scripts take the
//! cost); the cast, CastAnim, whose impact comes at the clip's event; at the impact, for an ability with a projectile,
//! PROJECTILE_LAUNCHED ([`crate::game::combat::ability::projectile_launched`]: the scripts set the cooldown) and a projectile flying to the
//! target's place ([`Launched`]), whose arrival queues ABILITY_CAST_IMPACT; without one, CAST_IMPACT at once. The command
//! completes at the step after the cast ends ([`CastPhase::Done`]), the projectile flying on. An aimed ability (abi_base
//! Flags & 1, a bow talent) is shot as a ranged attack is: Aim, its loop, Fire and Withdraw ([`CastPhase::Aimed`]).
//!
//! The command is its steps on its owner's list ([`crate::game::carry_out::sub_actions`]), each a [`UseAbility`]: the
//! approach, the turn and COMMAND_PENDING the start adds ([`UseAbility::started`], byte 0), then the conjure and the use
//! the pending step adds ([`UseAbility::queued_by_pending`], byte 1). A step's failure is its answer, with which the runner
//! ends the command; a use that did not succeed hands its body back at the command's end ([`Casting::end_on_body`]), one
//! that did as its cast is done.
//!
//! The rule is [`Casting`]'s; what it asks of the caster's body (its clips, its walk, its turn) and of the scene (the
//! level's rays, the walk grid, the clips' files) it asks of its [`UseHost`], which the app answers with Bevy's players
//! and the install; the questions an attack's carrier asks too are [`CarrierHost`]'s.

use super::{
    CAST_SECONDS, Impacts, PROJECTILE_HEIGHT, cast_end_row, cast_impacts, conjure_loop_from, plan_aimed,
    sub_action_begin, sub_action_end, sub_action_pending_done,
};
use crate::ai::ai_slice::MS_PER_SECOND;
use crate::game::approach::{Approach, Ranged, approach_timeout};
use crate::game::carrier::{Blend, CarrierHost, turn_to_face};
use crate::game::carry_out::sub_actions::{Answer, Entry, SubAction};
use crate::game::performing::CASTS;
use crate::game::swing::{AIM, AIM_LOOP, FIRE, NO_SPACE, WITHDRAW};
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::{
    game::commands::{
        ATTACK, CommandData, SUBACTION_ANIMATION, SUBACTION_CAST, SUBACTION_CONJURE, SUBACTION_PENDING, SUCCESSFUL,
        USE_ABILITY,
    },
    world::World,
};

/// The depletable a use's cost is taken from, for the trace: property 8, mana or stamina.
const PROPERTY_MANA_STAMINA: i32 = 8;
/// A creature's health, for the trace: property 7.
const PROPERTY_HEALTH: i32 = 7;

/// A cast row a creature has no clip loaded for, timed from its own trees' clip: the command's seconds, the clip's
/// events 7, 9 and 10, and each of its ability impacts' seconds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OwnCast {
    pub command: f32,
    pub events: [Option<f32>; 3],
    pub impacts: Vec<f32>,
}

/// What a use asks of its host beside what every carrier asks ([`CarrierHost`]): the caster's body as the sub-action
/// handler drives it (the creature's animation object and movement controller) and the clips' files.
pub trait UseHost: CarrierHost {
    /// Whether the creature has a body that plays clips (the hero's use is timed without them).
    fn plays_clips(&self) -> bool;
    /// The row's clip played once now at `speed`, faded in as a step's own play ([`Blend::Usual`]): a sub-action 37 whose
    /// float 3 is set (the Aim of `QueueAimFireIfSeen` 0x007A4DD0, applied by `PlayAnimation` 0x007A4390).
    fn play_at_speed(&mut self, row: i32, speed: f32);
    /// The row's clip played once when the main clip is done (the animation set's Done, 0x00696C50).
    fn then_once(&mut self, row: i32);
    /// Stopped where it is, its pause playing.
    fn stand(&mut self);
    /// The walk dropped where it stands (the conjure's first run with a ConjureAnim).
    fn drop_walk(&mut self);
    /// The body handed back at the use's end: with `until` (a time and a row) that end clip handing to the pause when it
    /// is done; else, for a use whose sub-actions are `finished`, its cast clip left to play out where one still plays;
    /// else the pause now.
    fn hand_back(&mut self, finished: bool, until: Option<(f32, i32)>);
    /// A cast row the creature has no clip loaded for, timed from the files of its own trees; none where its trees have
    /// no clip of their own for the row.
    fn own_cast_timing(&self, world: &World, object: u32, row: i32) -> Option<OwnCast>;
    /// How long a cast row's sub-action 37 lasts: [`super::cast_command_seconds`] of the row's step length over the
    /// creature's own trees. The exe always has that length (`CCCreature::AnimationStepLength` 0x006957A0, called from
    /// `PlayAnimation` 0x007A4390): 0 for a creature with no model (the test at 0x006957A6), so the host always answers.
    fn cast_command_seconds(&self, world: &World, object: u32, row: i32) -> f32;
    /// `CCCreature::AnimationLength` (0x00694E50) of a row on the creature, in seconds:
    /// [`crate::animation::animation_length`] over its own nodes. The exe always has that length, 0 for a creature with no
    /// model (the test at 0x00694E56), so the host always answers.
    fn animation_length(&self, world: &World, object: u32, row: i32) -> f32;
}

/// A creature's use-ability command under way.
#[derive(Clone, Copy)]
pub struct Casting {
    pub command: u64,
    pub ability: i32,
    /// The target, OBJECT_INVALID for a ground target.
    pub target: u32,
    /// The ground target's place (the command's vector).
    pub point: Vec3,
    /// An object target's place when last seen alive, for a projectile launched after the target is gone.
    pub seen: Vec3,
    /// The use's sub-actions' vector 0 (`UseAbilityStart` 0x00743F50, its `SetVector(0)` on sub-action 50's data): the target's position
    /// when the command began, else the command's point. COMMAND_PENDING's location and the aim's point when the target is
    /// gone (`UseAbilityPending` 0x007A83F0: `GetVector(0)` at 0x007A846E, pushed at 0x007A8768).
    pub vector: Vec3,
    /// The item an item ability is used from (the command's object 1, or found by its string's tag), else OBJECT_INVALID.
    pub item: u32,
    pub row: crate::game::combat::ability::AbilityRow,
    /// The distance between centres it is used from; none for the caster itself.
    pub reach: Option<f32>,
    /// Used from its place on the target's melee ring (`Range` 0 at another object: the UseAbility
    /// step queues sub-action 4, 0x00743F50; DAOLib dev/TURN_BASED.md), not from `reach` alone.
    pub melee: bool,
    /// The conjure's loop clip's row (`AbilityRow::conjure_loop_anim`).
    pub loop_anim: Option<i32>,
    pub flight: Option<crate::game::combat::ability::Flight>,
    /// Whether the use approaches and turns, as its start read the caster's effects ([`crate::game::combat::ability::use_moves`]).
    pub moves: crate::game::combat::ability::UseMoves,
    /// The conjure's seconds as the start computed them ([`crate::game::combat::ability::conjure_seconds`]), and the id of its held visual
    /// effect, 0 for none (the use's int 3, [`crate::game::effects::engine_adds::add_conjure_effect`]).
    pub conjure: f32,
    pub conjure_effect: i32,
    /// The conjure clip's speed, the step's float 0 ([`crate::game::combat::ability::conjure_speed`]): `CSSubActionHandler::Conjure` 0x007A66A0
    /// plays its ConjureAnim at it (the creature's slot +0xB0, 0x007A676C).
    pub conjure_speed: f32,
    /// The stance the use asks ([`crate::game::combat::ability::ability_stance`]), and whether its approach has yet had to move, the
    /// first run that must walk being the one that draws or sheathes over the legs (`CSSubActionHandler::ApproachRanged`
    /// 0x007AA200, past its within-band return).
    pub stance: Option<bool>,
    pub walked_off: bool,
    /// The turn to face the target (sub-action 39, 0x007A51F0) has begun: the arrival is not asked again.
    pub turning: bool,
    /// The approach's and the turn's sub-actions have had their first step (their `begin` on the progress record is once).
    pub approach_begun: bool,
    pub turn_begun: bool,
    /// The pending step saw its target and the ability's rules column 0xD97C90C5 has bit 0 (abi_base `Flags` & 1): it queued the
    /// aim steps (`QueueAimFireIfSeen`, 0x007A4DD0, called at 0x007A876F), which [`CastPhase::Aimed`] plays.
    pub aim_fire: bool,
    /// The walk into range, the same as an attack's; its timeout is the command's float 5 ([`approach_timeout`]).
    pub approach: Approach,
    pub phase: CastPhase,
    /// When the clip's "Projectile Load" (event 9) makes the projectile, for a use that flies one: `CCCreature::OnAnimEventProjectileLoad`
    /// (0x006B6F60, CALL 0x0069EBF0 at 0x006B729A) hands the caster's cast record to it and resets the caster's, at the load, not the launch.
    pub load: Option<f32>,
    /// The cast record the load handed to the projectile: the launch's event reads its ability and vector
    /// (`RaiseProjectileLaunched` 0x006AFA40), and the impact the launch makes carries its resistance.
    pub loaded: Option<crate::game::combat::CastRecord>,
    /// The creature's seconds out of the scene ([`crate::world::objects::scene::away`]) the phase's animation times have been put back for.
    pub away: f64,
}

/// Where a use is in its sub-actions.
#[derive(Clone, Copy)]
pub enum CastPhase {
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
        /// over, its row and when it is over.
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
    /// `World::finished`), and its step's head ends it ([`crate::scripting::events::end_finished_command`], at its turn in the world pass after
    /// the frame's drain), as every command's end is; the use waits here for that end, with the cast-end clip still to
    /// hand back to the pause (`keep`, a time and the clip's row).
    /// The creature's next step is its next turn in the world pass: the AIMaster's time slice (DAOLib dev/TURN_BASED.md:209,
    /// per-AI-level budgets; [`crate::ai::ai_slice`], `World_Update` 0x0064B010) can leave a creature un-updated for a
    /// frame, and the world pass runs each creature's step only at the turn the slice gives it.
    /// The finished sub-action is taken off the list by `CurrentActionQueue::RemoveSubAction` (0x00745240, the call at
    /// 0x0073CC65: every node of the command id off the list at +0xC) and its record let go by `SubActionPool::Release`
    /// (0x0073C810, the call at 0x0073CC7A), both in `RunCurrentCommand` (0x0073CB60) right after the handler's answer when
    /// that is not 0 (or the command was cleared meanwhile, -2); a 1 then goes on to the next sub-action.
    Done {
        keep: Option<(f32, i32)>,
    },
}

/// Which step of a use a list's entry is (`Commands::UseAbilityStart` 0x00743F50 adds the first three,
/// `UseAbilityPending` 0x007A83F0 the last two).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UseStep {
    /// The approach: 4 to a melee ring, 15 to another object, 14 to a point ([`Casting::approach_run`]).
    Approach,
    /// The turn: 39 to an object, 40 to a point ([`Casting::turn_run`]).
    Turn,
    /// COMMAND_PENDING, 50 ([`Casting::pending_run`]).
    Pending,
    /// The conjure, 7 ([`Casting::conjure_run`]).
    Conjure,
    /// The use itself, 8: ABILITY_CAST_START, the cast clip and its impacts ([`Casting::cast_run`]).
    Cast,
}

/// A use's step on its owner's list: which one, and the use's state as the step before it left it (each step hands
/// its state on to the ones behind it when it runs: [`crate::game::carry_out::sub_actions::SubActionList::hand_on_use`]).
#[derive(Clone, Copy)]
pub struct UseAbility {
    pub step: UseStep,
    pub casting: Casting,
}

impl std::fmt::Debug for UseAbility {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.debug_struct("UseAbility")
            .field("step", &self.step)
            .field("ability", &self.casting.ability)
            .field("target", &self.casting.target)
            .finish()
    }
}

impl UseAbility {
    /// The exe's type of the step.
    pub fn number(&self) -> u32 {
        let ground = self.casting.target == crate::scripting::value::OBJECT_INVALID;
        match self.step {
            UseStep::Approach => crate::game::combat::ability::approach_kind(self.casting.row.range, ground),
            UseStep::Turn => crate::game::combat::ability::turn_kind(ground),
            UseStep::Pending => SUBACTION_PENDING,
            UseStep::Conjure => SUBACTION_CONJURE,
            UseStep::Cast => SUBACTION_CAST,
        }
    }

    /// The steps `Commands::UseAbilityStart` (0x00743F50) adds for a use begun, each with byte 0: the approach where the
    /// use moves, the turn where it turns ([`crate::game::combat::ability::use_moves`]), and the pending step, none for a
    /// row with an unreadable conjure column (`AbilityRow::conjure_unread`, 0x00744576, 0x00744596, 0x007445B6): the
    /// approach and the turn are then all there is, and the command ends with success after them.
    pub fn started(casting: Casting) -> Vec<Entry> {
        let mut steps = Vec::new();
        let entry = |step| Entry::giving_way(SubAction::Use(Box::new(UseAbility { step, casting })));
        if casting.moves.approach {
            steps.push(entry(UseStep::Approach));
        }
        if casting.moves.turn {
            steps.push(entry(UseStep::Turn));
        }
        if !casting.row.conjure_unread {
            steps.push(entry(UseStep::Pending));
        }
        steps
    }

    /// The steps the pending step adds once allowed (`UseAbilityPending` 0x007A83F0, the queueing at 0x007A86BD): the
    /// conjure (7) and the use (8), copies of its data, each with byte 1 (`AddSubAction(7, .., 0, 1, 0)` and
    /// `AddSubAction(8, .., 0, 1, 0)`), so a soft clear leaves the use from there on.
    pub fn queued_by_pending(casting: Casting) -> [Entry; 2] {
        let entry = |step| Entry::new(SubAction::Use(Box::new(UseAbility { step, casting })), true);
        [entry(UseStep::Conjure), entry(UseStep::Cast)]
    }
}

/// A projectile a use launched (the engine's object made by the creature's slot 61, `0x006B6F60`): what its making needs
/// ([`crate::scripting::commands::Functions::launch_ability_projectile`]) and its launch's sound.
#[derive(Clone, Debug)]
pub struct Launched {
    pub caster: u32,
    pub ability: i32,
    /// The item of an item ability (a grenade): carried to the impact.
    pub item: u32,
    /// The caster's cast record as the launch took it ([`crate::game::combat::ability::launch_record`], 0x006B6F60; the projectile's +0x488),
    /// the reset record where none was handed on: its arrival's impact reads it ([`crate::game::combat::ability::queue_ability_cast_impact`]).
    pub record: crate::game::combat::CastRecord,
    /// Its prj_base row.
    pub row: i32,
    /// The caster's hook it is held at (abi_base's Crust_ID; 0 the node Prop01).
    pub crust: i32,
    /// Where it flies from: where the caster held it.
    pub start: Vec3,
    pub target: u32,
    /// The target's crust hook it aims at (+0x4A8): 0 as made (0x007E8522), 1 once a read of its destination found the
    /// target's model without it ([`super::get_destination`], 0x007E6F4A).
    pub hook: u32,
    pub from: Vec3,
    pub to: Vec3,
    pub flight: crate::game::combat::ability::Flight,
    pub launched: f32,
    /// The arrival as predicted at the launch (`Flight::seconds_to`, a 60 Hz prediction): for the launch sound's length; the
    /// arrival itself is the projectile's flight's.
    pub arrives: f32,
}

/// A depletable's current value as the scripts left it, for the trace: none for a creature whose properties nothing has
/// written.
pub fn current_of(world: &World, object: u32, property: i32) -> Option<f32> {
    let properties = &world.get(object)?.properties;
    (!properties.is_empty()).then(|| properties.current(property))
}

/// The conjure effects of the uses that ended other than in success (`Commands::UseAbilityEnd` 0x00746BA0, past the
/// status test at 0x00746BE6; `World::failed_uses`): the ability's `ConjureVFX` (`CRules::GetInt` with the column hash
/// 0x2B6BDC9F) taken off the creature where it names one (0x00746C29), each going to its cessation at once. A use that
/// ends in success keeps its effect until the effect's own time is out ([`crate::game::effects::engine_adds::add_conjure_effect`]'s duration).
pub fn take_failed_uses(f: &mut Functions<'_>) {
    for (object, ability) in std::mem::take(&mut f.game.world.failed_uses) {
        let row = f
            .game
            .tables
            .and_then(|d| crate::game::combat::ability::AbilityRow::read(d, ability))
            .map_or(0, |r| r.conjure_vfx);
        if row != 0 {
            crate::game::effects::engine_adds::remove_visual_effects(f, object, row, ability);
        }
    }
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

impl Casting {
    /// Puts the cast clip's events back by the seconds the creature has been out of the scene since last asked: its
    /// animation did not run (see `Scene::away`). The command's own end is a sub-action's wait, not the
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

    /// The use begun: the checks, then its state; or the command ended at once.
    pub fn begin(f: &mut Functions<'_>, host: &mut dyn UseHost, object: u32, command: &CommandData) -> Option<Self> {
        let now = host.now();
        let ability = command.ints.first().copied().unwrap_or(0);
        // An object 0 no object answers is a use on the ground at the command's vector 0 (`use_target`).
        let target = crate::game::combat::ability::use_target(
            f.game.world,
            command
                .objects
                .first()
                .copied()
                .unwrap_or(crate::scripting::value::OBJECT_INVALID),
        );
        let point = command.location.map_or(Vec3::ZERO, |l| l.position);
        // The item an item ability is used from: the command's object 1, else found by its string 0's tag (CommandUseAbility's
        // sAbilitySourceItemTag; the UseAbility step, 0x00743F50).
        let given = command
            .objects
            .get(1)
            .copied()
            .unwrap_or(crate::scripting::value::OBJECT_INVALID);
        let tag = command.strings.first().cloned().unwrap_or_default();
        host.say(format!(
            "{now:.2} s: object {object} begins command {USE_ABILITY} {:?} {:?}: ability {ability} at {target}{}",
            command.ints,
            command.floats,
            if tag.is_empty() {
                String::new()
            } else {
                format!(" with item {tag:?}")
            }
        ));
        let checked = (|| {
            let (mut row, item) = crate::game::combat::ability::check_use_why(f, object, ability, &tag, given)?;
            // An archer's shot (Flags bit 0) flies the weapon's projectile, any other its own (0x006B71B8).
            row.projectile = crate::game::combat::attack::reach::ability_projectile(f, object, &row);
            // The engine's target test (0x00742E00), for every use (0x00744191-0x007441D4): a neutral target is no hostile
            // ability's, and no target only a ground ability's; the command ends at once with no mana spent.
            if !crate::game::combat::ability::target_valid(f.game.world, object, target, row.target_type) {
                return Err((-1, "the target is not valid for the ability's target type".to_owned()));
            }
            let reach = if target == object {
                None
            } else if row.range == 0 && f.game.world.get(target).is_some() {
                Some(crate::game::combat::attack::reach::reach(f, object, target))
            } else if row.range == 0 && target == crate::scripting::value::OBJECT_INVALID && command.location.is_some()
            {
                // A Range 0 use at a ground point: sub-action 14 with floats 0 and 1 left 0, so it walks to within 0.05 m of
                // the point (0x00743F50, 0x007A99B0; DAOLib dev/ABILITIES.md, "The ground target" [C]).
                Some(0.0)
            } else {
                Some(
                    f.game
                        .tables
                        .and_then(|d| row.reach(d))
                        .unwrap_or(crate::game::combat::ability::MAX_RANGE),
                )
            };
            let (loops, loop_anim, flight, stance) = f.game.tables.map_or((0, None, None, None), |d| {
                (
                    row.conjure_loops(d),
                    row.conjure_loop_anim(d),
                    crate::game::combat::ability::Flight::read(d, row.projectile),
                    crate::game::combat::ability::ability_stance(f.game.world, d, object, ability),
                )
            });
            // The conjure's loop clip counts only where it loops on the caster (`IsAnimationLooping`, 0x0074462A).
            let looping = loop_anim.is_some_and(|r| f.animation_loops(object, r));
            let moves = crate::game::combat::ability::use_moves(f.game.world, f.game.tables, object, target);
            Ok((row, item, reach, loops, loop_anim, flight, stance, looping, moves))
        })();
        let (row, item, reach, loops, loop_anim, flight, stance, looping, moves) = match checked {
            Ok(c) => c,
            Err((status, why)) => {
                // A refusal queues no sub-action (`Commands::UseAbilityStart` 0x00743F50), and a command with none ends in
                // success at the next step (`CCObject::StepCommands` 0x0073D320). Eluvian: Deadly Strike ordered at a neutral
                // creature ended `success` one frame after it began.
                f.game.world.complete(object, SUCCESSFUL);
                // Why: the checks' own reason, else the target's validity for the ability's TargetType.
                host.say(format!(
                    "{now:.2} s: object {object} may not use ability {ability}: {status} ({why})"
                ));
                return None;
            }
        };
        // The step's checks passed: it writes the target at the creature's combat data +4 (0x00744204), before the approach.
        let chosen = Some(target).filter(|&t| f.game.world.get(t).is_some());
        if let Some(o) = f
            .game
            .world
            .get_mut(object)
            .filter(|o| o.kind == crate::world::state::object::ObjectType::Creature)
        {
            o.creature.combat.ability_target_chosen(object, chosen);
        }
        let melee = target != object && row.range == 0 && f.game.world.get(target).is_some();
        // The conjure's length, its clip's speed and its visual effect, all made by the builder before the approach
        // (`Commands::UseAbilityStart` 0x00743F50: 0x007445D6..0x0074479A): the start clip's length, the loop clip's where it
        // loops, `loops` of it, or the command's time. Each clip is measured by `CCCreature::AnimationLength` (0x00694E50,
        // called at 0x007445F8 and 0x0074460B).
        let start = host.animation_length(f.game.world, object, row.conjure_anim);
        let looped = loop_anim
            .filter(|_| looping)
            .map(|r| host.animation_length(f.game.world, object, r));
        let command_time = command.floats.first().copied().unwrap_or(-1.0);
        let (conjure, effect, conjure_speed) = if row.conjure_anim > 0 {
            let seconds = crate::game::combat::ability::conjure_seconds(start, looped, loops, command_time);
            let speed = crate::game::combat::ability::conjure_speed(start, looped, seconds);
            let ms = crate::game::combat::ability::conjure_effect_ms(seconds, speed);
            let effect = crate::game::effects::engine_adds::add_conjure_effect(f, object, row.conjure_vfx, ability, ms);
            (seconds, effect, speed)
        } else {
            // No ConjureAnim: the builder's conjure block is skipped whole, whatever the command's time.
            (0.0, 0, 1.0)
        };
        Some(Self {
            command: command.id,
            ability,
            target,
            point,
            seen: point,
            // `UseAbilityStart` (0x00743F50): the target there (its +0x120), else the command's own vector 0.
            vector: f.game.world.object(target).map_or(point, |o| o.position),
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
            conjure_speed,
            walked_off: false,
            turning: false,
            approach_begun: false,
            turn_begun: false,
            aim_fire: false,
            approach: Approach::new(now, approach_timeout(command)),
            phase: CastPhase::Approach,
            load: None,
            loaded: None,
            away: crate::world::objects::scene::away(f.game.world, object),
        })
    }

    /// The use fails with a status (a sub-action's answer other than 0 or 1): the trace told; the runner ends the command
    /// with the answer (StepCommands 0x0073D3C3-0x0073D436), whose shared end lets go of its melee place
    /// ([`crate::game::combat::melee_ring::release_melee_ring_claim`]), and the use's end on the body is the command's end's ([`Casting::end_on_body`]). The end handler's clearing of a party member's target
    /// (0x00746D32) is the world's, at every end of a use (`World::command_completed`).
    fn end(&self, host: &mut dyn UseHost, object: u32, status: i32) -> Answer {
        let now = host.now();
        host.say(format!(
            "{now:.2} s: object {object} ends ability {}: {status}",
            self.ability
        ));
        Answer::Failed(status)
    }

    /// Every sub-action of the use done (the last, 8 or 37, has answered 1): the command stays current, finished, and
    /// ends in success at the creature's next step unless something clears it first (`World::complete`;
    /// [`CastPhase::Done`]); its body handed back now (its melee place is let go at the command's end), with `keep` the cast-end clip still to
    /// hand to the pause ([`UseHost::hand_back`]).
    fn finish(&mut self, world: &mut World, host: &mut dyn UseHost, object: u32, keep: Option<(f32, i32)>) {
        let current = world.get(object).and_then(|o| o.current.as_ref()).map(|c| c.id);
        if current == Some(self.command) {
            world.complete(object, SUCCESSFUL);
        }
        self.phase = CastPhase::Done { keep };
        host.hand_back(true, keep);
    }

    /// The end of a use that did not succeed on its body (`Commands::UseAbilityEnd` 0x00746BA0, run by the command's end
    /// whatever ended it): its body handed on: to `after`, a command that has taken over and
    /// plays its own clips (an attack's walk or swing, an ExecuteEffect's pose), with only its path dropped; else back to
    /// the host, its pause played ([`UseHost::hand_back`]).
    pub fn end_on_body(host: &mut dyn UseHost, after: Option<i32>) {
        if after.is_some_and(|k| k == ATTACK || k == crate::game::commands::EXECUTE_EFFECT) {
            host.drop_path();
            return;
        }
        host.hand_back(false, None);
    }

    /// Where the use is aimed: the target's place, else the ground point; none for a target gone
    /// or dead, unless the builder let its approach go to a dead one ([`crate::game::combat::ability::AbilityRow::approach_allows_dead`], the
    /// approach's flag 13: a use on a body, as a revival's).
    fn aim(&self, world: &World) -> Option<Vec3> {
        if self.target == crate::scripting::value::OBJECT_INVALID {
            return Some(self.point);
        }
        world
            .get(self.target)
            .filter(|_| self.row.approach_allows_dead() || !world.creature_dead(self.target))
            .map(|o| o.position)
    }

    /// What every run of the conjure and the cast does first: the clip's events (a cast's impact, its projectile's load and
    /// launch, the clips that follow it) are the animation's, which does not run while the creature is out of the scene;
    /// and the clip's "Projectile Load" (0x006B6F60) before the launch hands the cast record to the projectile, the
    /// caster's reset.
    fn each_run(&mut self, f: &mut Functions<'_>, host: &dyn UseHost, object: u32) {
        let now = host.now();
        // A CastAnim 0 use's impact is not one (sub-action 8 queues it itself, 0x007A7440) and is scheduled in the step
        // that raises it.
        self.wait_for_scene(crate::world::objects::scene::away(f.game.world, object));
        if self.load.is_some_and(|at| now >= at) {
            self.load = None;
            // The record copied to the projectile and the caster's reset.
            self.loaded = Some(crate::game::combat::ability::launch_record(f.game.world, object)); // CALL 0x006B72A2, CALL 0x006B72B0
            // The look-at's loaded set from 0x006B72DD, until the launch clears it (`RaiseProjectileLaunched` 0x006AFA40).
            if let Some(o) = f.game.world.get_mut(object) {
                o.creature.loaded.load_look_at(); // the stores at 0x006B72DD of 0x006B6F60
            }
        }
    }

    /// One run of the use's approach (sub-action 4 for a melee use, 15 for another object, 14 for a point:
    /// `UseAbilityStart` 0x00743F50): -7 for a target gone (or dead, unless the row lets its approach go to a dead one); a
    /// melee use walks to its place on the target's melee ring, as an attack does (-5 where the ring has no room); any
    /// other to within its reach. Done at the arrival, the caster stopped where it stands.
    pub fn approach_run(&mut self, f: &mut Functions<'_>, host: &mut dyn UseHost, object: u32) -> Answer {
        let target = self.target;
        let Some(there) = self.aim(f.game.world) else {
            return self.end(host, object, crate::game::combat::attack::TARGET_DESTROYED);
        };
        self.seen = there;
        // The approach's sub-action takes its first step (`CSSubActionHandler::Execute` 0x007A7300 begins every
        // sub-action's progress).
        if !self.approach_begun {
            self.approach_begun = true;
            let kind = crate::game::combat::ability::approach_kind(
                self.row.range,
                self.target == crate::scripting::value::OBJECT_INVALID,
            );
            sub_action_begin(f.game.world, object, kind, 0);
        }
        let here = host.here();
        let stop_left = host.stop_left(f.game.world, object);
        let (arrived, goal) = if self.melee {
            let Some(place) = crate::game::combat::melee_ring::melee_place(f, object, target) else {
                return self.end(host, object, NO_SPACE);
            };
            let arrived = crate::game::combat::melee_ring::on_place(here.xy(), place)
                || (crate::game::approach::reach_asked(f.game.world, self.approach.begun, target)
                    && crate::game::combat::melee_ring::in_melee_reach(f, object, target, place));
            (arrived, place)
        } else if let Some(reach) = self.reach {
            // The same sub-action 15 as an attack's (0x007AA200, flag 7 for a projectile: DAOLib dev/ABILITIES.md; the
            // band and its cut, dev/TURN_BASED.md:194): within the band of the target's place stored at the first run, and
            // with a line of sight too, else float 2 is cut a metre a run; given up (-6, no line of sight) where a cut
            // would reach both spaces.
            let ray = crate::game::combat::attack::line_of_sight::attack_sight_ray(f, object, self.target);
            // The sight is asked by the approach's flag 7, the row's own Projectile (0x00744387), not by what the use flies.
            let sees = !self.row.approach_sight
                || self.target == crate::scripting::value::OBJECT_INVALID
                || host.shot_sight(ray, self.target);
            let spaces = crate::game::combat::attack::reach::ranged_spaces(f, object, self.target);
            // The least distance of an ability's approach is 0, so float 2 starts as the range. An approach that gives up
            // for want of a sight is an arrival too (sub-action 15 with flags 7 into the move update; DAOLib
            // dev/ABILITIES.md), as an attack's is. Floats 0 and 1 are the reach and 0: the band is about the goal, the
            // target's place made safe (0x007A6CA0).
            let run = Ranged {
                here: here.xy(),
                target: there.xy(),
                most: reach,
                least: 0.0,
                sight: sees,
                spaces,
                stop_left,
            };
            let arrived = self
                .approach
                .ranged_over(run, || host.ranged_goal(f, object, here.xy(), there, reach, 0.0));
            (arrived, self.approach.band_goal().unwrap_or(there.xy()))
        } else {
            (true, there.xy())
        };
        if arrived {
            // In range: stopped where it stands.
            host.stand();
            return Answer::Done;
        }
        if !self.walked_off {
            self.walked_off = true;
            if let Some(drawn) = self.stance {
                host.overlay_stance(f.game.world, object, drawn);
            }
        }
        // The ability's approach (sub-action 4, 15 or 14: 0x00743F50) runs the move update 0x007A9130 as an attack's does,
        // with each approach's flag 1 set, so it runs on a long path (#277). A melee use's approach is `ApproachMelee`
        // (sub-action 4), its look-ahead only toward a creature.
        let look_ahead = self.melee
            && f.game
                .world
                .get(target)
                .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature);
        match host.walk(
            f.game.world,
            &mut self.approach,
            object,
            goal,
            look_ahead,
            stop_left,
            true,
        ) {
            Some(status) => self.end(host, object, status),
            None => Answer::GoingOn,
        }
    }

    /// One run of the use's turn (sub-action 39 for an object target, 40 for a point: `CSSubActionHandler::TurnToward`
    /// 0x007A51F0, [`turn_to_face`], as the attack's turn): within a degree nothing to do; else `SetDesiredFacing` gives
    /// the movement controller its state 4 (out of the first 30 degrees its turn clip, 59 or 61, at 120 degrees a second,
    /// 240 with the combat flag, else the fast turn), and the step goes on while the angle before the step is over a
    /// degree; -8 with the effects' bit 2 (0x007A5301). Vanilla's Heal on Wynne facing away takes 85 ms + 4.2 ms a degree
    /// longer than facing the target (Eluvian: 269 ms at 55 degrees, 473 at 117, 635 at 160, 703 at 180). The goal: a
    /// point's own (TurnToPoint, 0x007A6AF0); an object's (TurnToObject, 0x007A69E0, `turn_goal`) its position for an
    /// owner with a ranged weapon, else its strike point as seen from the owner, none failing -1.
    pub fn turn_run(&mut self, f: &mut Functions<'_>, host: &mut dyn UseHost, object: u32) -> Answer {
        let Some(there) = self.aim(f.game.world) else {
            return self.end(host, object, crate::game::combat::attack::TARGET_DESTROYED);
        };
        let ground = self.target == crate::scripting::value::OBJECT_INVALID;
        if !self.turn_begun {
            self.turn_begun = true;
            sub_action_begin(f.game.world, object, crate::game::combat::ability::turn_kind(ground), 0);
        }
        let goal = if ground {
            there
        } else {
            match crate::game::combat::attack::turn_toward::turn_goal(f, object, self.target) {
                Some(goal) => goal,
                None => return self.end(host, object, crate::game::combat::attack::FAILED),
            }
        };
        // TurnToObject makes its way unit (0x007A6AB5, [`crate::game::combat::attack::turn_toward::turn_to_object_way`]),
        // TurnToPoint its own (0x007A6B64, [`crate::game::combat::attack::turn_toward::turn_to_point_way`]).
        let way = if ground {
            crate::game::combat::attack::turn_toward::turn_to_point_way(goal, host.here())
        } else {
            crate::game::combat::attack::turn_toward::turn_to_object_way(goal, host.here())
        };
        match turn_to_face(f, host, object, way, &mut self.turning) {
            crate::game::combat::attack::turn_toward::TurnRun::Disabled => {
                self.end(host, object, crate::game::combat::attack::turn_toward::TURN_DISABLED)
            }
            crate::game::combat::attack::turn_toward::TurnRun::Turning => Answer::GoingOn,
            crate::game::combat::attack::turn_toward::TurnRun::Done => Answer::Done,
        }
    }

    /// The use's pending step (sub-action 50, `CSSubActionHandler::UseAbilityPending` 0x007A83F0), its one run:
    /// COMMAND_PENDING on the caster's script, a refusal failing with its answer; allowed, the progress record cleared and
    /// the aim steps asked where the row's rules column 0xD97C90C5 has bit 0 and the target is seen (`QueueAimFireIfSeen`
    /// 0x007A4DD0, called at 0x007A876F). Done: the start's caller puts the conjure and the use behind it
    /// ([`UseAbility::queued_by_pending`]).
    pub fn pending_run(&mut self, f: &mut Functions<'_>, host: &mut dyn UseHost, object: u32) -> Answer {
        let now = host.now();
        let (ability, target) = (self.ability, self.target);
        if self.aim(f.game.world).is_none() {
            return self.end(host, object, crate::game::combat::attack::TARGET_DESTROYED);
        }
        let mana = current_of(f.game.world, object, PROPERTY_MANA_STAMINA);
        // Sub-action 50's first step begins its progress before the handler runs (`Execute` 0x007A7300), refused or not.
        sub_action_begin(f.game.world, object, SUBACTION_PENDING, 0);
        let pending = crate::game::combat::ability::ability_pending(f, object, ability, target, self.item, self.vector);
        if let Err(status) = pending {
            host.say(format!(
                "{now:.2} s: object {object}: COMMAND_PENDING refuses ability {ability}"
            ));
            return self.end(host, object, status);
        }
        host.say(format!(
            "{now:.2} s: object {object}: COMMAND_PENDING allows ability {ability} (mana {mana:?})"
        ));
        // `UseAbilityPending` (0x007A83F0) clears the creature's progress record once it has queued the conjure and the use.
        sub_action_pending_done(f.game.world, object);
        // The use's step 8 carries flag 1 = !(column & 1): no instant impact for an aimed ability. With the bit set and
        // the target seen the aim steps are queued (the column test at 0x007A8752, `QueueAimFireIfSeen` at 0x007A876F).
        self.aim_fire = self.row.flags & 1 != 0
            && crate::game::combat::ability::queue_aim_fire_if_seen(f, object, self.target, self.vector); // the call at 0x007A876F
        Answer::Done
    }

    /// One run of the conjure (sub-action 7, `CSSubActionHandler::Conjure` 0x007A66A0). Its first (`conjure_first_run`):
    /// -8 for a disabling effect; with a ConjureAnim its held visual effect started, the caster's walk dropped, the
    /// ConjureAnim played at the step's speed for a conjure of some time and the conjure's own draw or sheathe over it; a
    /// conjure of no time is done at once (int 5 of 0, 0x007A6709). Its later ones ask the disabling flags again
    /// (0x007A66DA), hand the conjure's start clip to its loop clip at its time, store the step's progress and are done once
    /// its time is out. The step's length, milliseconds, is written for a save (`SubAction` +0x14).
    pub fn conjure_run(
        &mut self,
        f: &mut Functions<'_>,
        host: &mut dyn UseHost,
        object: u32,
        length_ms: &mut i32,
    ) -> Answer {
        let now = host.now();
        self.each_run(f, host, object);
        let CastPhase::Conjure { from, until, loop_from } = self.phase else {
            return self.conjure_first_run(f, host, object, length_ms);
        };
        // Every run of the conjure asks the disabling flags again (0x007A66DA).
        if crate::game::combat::ability::conjure_disabled(f.game.world, f.game.tables, object, self.row.ability_type) {
            return self.end(host, object, crate::game::combat::ability::DISABLED);
        }
        if let Some((at, row)) = loop_from
            && now >= at
        {
            if host.clip(row).is_some() {
                host.play(row, true, Blend::Transition);
            }
            self.phase = CastPhase::Conjure {
                from,
                until,
                loop_from: None,
            };
        }
        // The conjure's step stores its progress (`CSSubActionHandler::Execute` 0x007A7300 -> `StoreProgress`): its time
        // over its length going on, full when it answers done.
        let length = ((until - from) * MS_PER_SECOND).round() as i32;
        // The elapsed ms, never past the length.
        let spent = (((now - from) * MS_PER_SECOND).round() as i32).min(length); // record +0xC, `SubAction::Read` 0x00744FC0
        let result = i32::from(now >= until);
        sub_action_end(f.game.world, object, SUBACTION_CONJURE, spent, length, result);
        if now < until {
            return Answer::GoingOn;
        }
        Answer::Done
    }

    /// The conjure's first run ([`Self::conjure_run`]).
    fn conjure_first_run(
        &mut self,
        f: &mut Functions<'_>,
        host: &mut dyn UseHost,
        object: u32,
        length_ms: &mut i32,
    ) -> Answer {
        let now = host.now();
        let ability = self.ability;
        let (ability_type, conjure_anim, effect) = (self.row.ability_type, self.row.conjure_anim, self.conjure_effect);
        let first = crate::game::combat::ability::conjure_first_run(
            f.game.world,
            f.game.tables,
            object,
            ability_type,
            conjure_anim,
            effect,
        );
        let conjures = match first {
            Err(status) => return self.end(host, object, status),
            Ok(conjures) => conjures,
        };
        let start = host.clip(self.row.conjure_anim);
        let looped = self.loop_anim.and_then(|r| host.clip(r));
        // A use with no ConjureAnim has no conjure, whatever its time (int 5 is 0: done at 0x007A6709).
        let seconds = if conjures { self.conjure } else { 0.0 };
        if conjures {
            host.drop_walk();
            // The ConjureAnim at the step's float 0, its speed, for a conjure of some time (int 4 above 0, 0x007A673B; the
            // float at 0x007A6742, the call at 0x007A676C).
            if seconds > 0.0 && start.is_some() {
                host.play_at_speed(self.row.conjure_anim, self.conjure_speed);
            }
            // Then the conjure's own draw or sheathe over its clip, also with no clip for a conjure time of 0
            // (`SetWeaponState(creature, int 6, 1)`, 0x007A6780).
            if let Some(drawn) = self.stance {
                host.overlay_stance(f.game.world, object, drawn);
            }
        }
        if seconds <= 0.0 {
            return Answer::Done;
        }
        let loop_from = self
            .loop_anim
            .and_then(|row| conjure_loop_from(now, seconds, start, looped.is_some()).map(|at| (at, row)));
        host.say(format!(
            "{now:.2} s: object {object} conjures ability {ability} for {seconds:.2} s"
        ));
        // The sub-action record's length is in ms (+0x14, field 0x4160, `SubAction::Read` 0x00744FC0).
        let length = (seconds * MS_PER_SECOND).round() as i32;
        *length_ms = length;
        sub_action_begin(f.game.world, object, SUBACTION_CONJURE, 0);
        sub_action_end(f.game.world, object, SUBACTION_CONJURE, 0, length, 0);
        self.phase = CastPhase::Conjure {
            from: now,
            until: now + seconds,
            loop_from,
        };
        Answer::GoingOn
    }

    /// One run of the use (sub-action 8, `CSSubActionHandler::UseAbility` 0x007A7440): its first, ABILITY_CAST_START and
    /// the cast clip ([`Self::cast`]); its later ones the stance's wait, the cast's impacts and end, or an aimed
    /// ability's shot. The projectile launched in the run, where one is.
    pub fn cast_run(
        &mut self,
        f: &mut Functions<'_>,
        host: &mut dyn UseHost,
        object: u32,
    ) -> (Answer, Option<Launched>) {
        self.each_run(f, host, object);
        match self.phase {
            CastPhase::Stance { .. } | CastPhase::Cast { .. } | CastPhase::Aimed { .. } | CastPhase::Done { .. } => {
                self.cast_phase(f, host, object)
            }
            CastPhase::Approach | CastPhase::Conjure { .. } => self.cast(f, host, object),
        }
    }

    /// A later run of the use's cast, by its phase.
    fn cast_phase(&mut self, f: &mut Functions<'_>, host: &mut dyn UseHost, object: u32) -> (Answer, Option<Launched>) {
        let now = host.now();
        match self.phase {
            // Its sub-actions done, the command finished: nothing runs it again.
            CastPhase::Done { .. } | CastPhase::Approach | CastPhase::Conjure { .. } => (Answer::Done, None),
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
                    let ray = crate::game::combat::attack::line_of_sight::attack_sight_ray(f, object, self.target);
                    // One run of the aim's wait, sub-action 6 (`CSSubActionHandler::AimWait` 0x007A2410), its line of sight
                    // the level's ray (the call at 0x007A24CD; a point's, the call at 0x007A252D).
                    let failure = crate::game::swing::aim_wait_failure(
                        f.game.world,
                        object,
                        self.target,
                        Some(self.point),
                        host.orientation(),
                        || host.shot_sight(ray, self.target),
                        |r| host.point_sight(r),
                    );
                    if let Some(status) = failure {
                        return (self.end(host, object, status), None);
                    }
                }
                for (at, row, repeat, blend) in [
                    (&mut loop_at, AIM_LOOP, true, Blend::Transition),
                    (&mut fire_at, FIRE, false, Blend::Usual),
                    (&mut withdraw_at, WITHDRAW, false, Blend::Transition),
                ] {
                    if at.is_some_and(|t| now >= t) {
                        *at = None;
                        if host.clip(row).is_some() {
                            host.play(row, repeat, blend);
                        }
                    }
                }
                let mut launched = None;
                if !impacted && now >= impact_at {
                    impacted = true;
                    launched = self.impact(f, host, object);
                }
                self.phase = CastPhase::Aimed {
                    wait,
                    loop_at,
                    fire_at,
                    withdraw_at,
                    impact_at,
                    impacted,
                    until,
                };
                if now >= until {
                    self.finish(f.game.world, host, object, None);
                    return (Answer::Done, launched);
                }
                (Answer::GoingOn, launched)
            }
            CastPhase::Stance { until } => {
                if now < until {
                    return (Answer::GoingOn, None);
                }
                self.cast_clip(f, host, object, 0.0)
            }
            CastPhase::Cast {
                mut impacts,
                until,
                then,
            } => {
                let mut launched = None;
                let mut then = then;
                for _ in 0..impacts.due(now) {
                    launched = self.impact(f, host, object).or(launched);
                }
                self.phase = CastPhase::Cast { impacts, until, then };
                // The cast clip done, the clip that follows it plays: the animation set's Done (0x00696C50), asked of the
                // clip set when the cast clip began (`cast_clip`); here only that it has begun is noted.
                if let Some((at, row, length, false)) = then
                    && now >= at
                {
                    then = Some((at, row, length, true));
                    self.phase = CastPhase::Cast { impacts, until, then };
                }
                if now >= until {
                    // The command is done a fifth of the cast and its end early; the end plays on and hands back to the
                    // pause when it is over (Done, 0x00696C50). It ends at the next step (`CastPhase::Done`).
                    let keep = match then {
                        Some((at, row, length, true)) => host.clip(row).map(|_| (at + length, row)),
                        _ => None,
                    };
                    self.finish(f.game.world, host, object, keep);
                    return (Answer::Done, launched);
                }
                (Answer::GoingOn, launched)
            }
        }
    }

    /// Sub-action 8's first run: ABILITY_CAST_START, then the cast clip played (or none, the impact at once).
    pub fn cast(&mut self, f: &mut Functions<'_>, host: &mut dyn UseHost, object: u32) -> (Answer, Option<Launched>) {
        let now = host.now();
        let (ability, target) = (self.ability, self.target);
        let mana = current_of(f.game.world, object, PROPERTY_MANA_STAMINA);
        sub_action_begin(f.game.world, object, SUBACTION_CAST, 0);
        // Sub-action 8's checks before CAST_START (0x007A7440; DAOLib 5996ac5 dev/ABILITIES.md, "The instant impact with
        // CastAnim 0 and the other answers of sub-action 8"), `cast_start`'s: −8 for a disabling effect, then
        // −1 for a `Range` 0 ability at another creature out of striking reach (the ring is not asked again).
        if let Err(status) = crate::game::combat::ability::cast_start(f, object, ability, target, self.item) {
            host.say(format!(
                "{now:.2} s: object {object}'s ability {ability} fails before ABILITY_CAST_START ({status})"
            ));
            return (self.end(host, object, status), None);
        }
        let after = current_of(f.game.world, object, PROPERTY_MANA_STAMINA);
        host.say(format!(
            "{now:.2} s: object {object}: ABILITY_CAST_START {ability} on ability_core (mana {mana:?} -> {after:?})"
        ));
        // After CAST_START, the use's own stance (0x007A763B): its clip goes before the cast clip, sub-action 37; with no
        // cast clip the impact does not wait for it (0x007A7440 queues it there and then), the command does.
        let stance = self
            .stance
            .and_then(|drawn| host.full_stance(f.game.world, object, drawn));
        if let Some(seconds) = stance {
            if self.row.cast_anim > 0 {
                self.phase = CastPhase::Stance { until: now + seconds };
                return (Answer::GoingOn, None);
            }
            return self.cast_clip(f, host, object, seconds);
        }
        self.cast_clip(f, host, object, 0.0)
    }

    /// The use past CAST_START and its stance: the cast clip played (or none, the impact at once), the command lasting at
    /// least `hold`, a stance clip's time.
    fn cast_clip(
        &mut self,
        f: &mut Functions<'_>,
        host: &mut dyn UseHost,
        object: u32,
        hold: f32,
    ) -> (Answer, Option<Launched>) {
        let now = host.now();
        let ability = self.ability;
        // The stance's and the cast clip's sub-actions (37) begin here, as do the aim's.
        sub_action_begin(f.game.world, object, SUBACTION_ANIMATION, 0);
        if self.aim_fire
            && let Some(aim_length) = host.clip(AIM)
        {
            return self.aimed(f, host, object, aim_length);
        }
        // With CastAnim 0 the impact is raised at once only when the step's flag 1 is set, that is `Flags` & 1 clear
        // (0x007A7440, data flag 1 clear at 0x007A76AB: DAOLib 5996ac5 dev/ABILITIES.md). An aimed ability (`Flags` & 1) raises
        // none there in the exe, its shot's clips do (`0x007A4DD0`); a caster with no Aim clip (the hero, timed without clips)
        // comes here and gets the instant impact: Paragon's timing for it, with no shot clips to raise the shot's own.
        let cast_anim = self.row.cast_anim;
        let clip = (cast_anim > 0).then(|| host.clip(cast_anim));
        // The impact comes from the cast animation's own event (0x007A7440, DAOLib dev/ABILITIES.md): a body whose
        // animation set has no such clip plays nothing, so the use ends at once with the cost paid and no impact,
        // no projectile and no cooldown (Eluvian: Arcane Bolt as a mouse or a stone golem). Only the rows a creature
        // is given clips for (`CASTS`): any other row's clip is not loaded, and its cast is timed from the files.
        if matches!(clip, Some(None)) && host.plays_clips() && CASTS.contains(&cast_anim) {
            host.say(format!(
                "{now:.2} s: object {object} has no cast clip (row {cast_anim}) for ability {ability}: no impact"
            ));
            // Sub-action 8 has returned 1: the use ends at the next step (`CastPhase::Done`).
            self.finish(f.game.world, host, object, None);
            return (Answer::Done, None);
        }
        // A cast row the creature has no clip loaded for (a monster's own: the bear's Rage and Slam, 2023 and 2017) is
        // timed from the files, not by the hero's Arcane Bolt time: `own_cast_timing`.
        // Loaded on demand too (#304): the clip is then played, and still timed and struck from the files,
        // its command four fifths of its length and each of its event 7s an impact.
        let own = (clip.is_some() && !CASTS.contains(&cast_anim))
            .then(|| host.own_cast_timing(f.game.world, object, cast_anim))
            .flatten();
        let seconds = match clip {
            Some(Some(length)) => {
                host.play(cast_anim, false, Blend::Usual);
                own.as_ref().map_or(length, |own| own.command)
            }
            Some(None) => own.as_ref().map_or(CAST_SECONDS, |own| own.command),
            None => 0.0,
        };
        host.say(format!(
            "{now:.2} s: object {object} casts ability {ability} for {seconds:.2} s"
        ));
        // The cast clip and what follows it (cast-end 290 and 291 after the direct and the area cast:
        // the clip's TransitionTo); the impact at the
        // clip's event: the projectile's launch (10), else its making (9), else the area's (7).
        let end_row = cast_end_row(cast_anim);
        let end = (end_row > 0).then(|| host.clip(end_row)).flatten();
        let events = own
            .as_ref()
            .map_or_else(|| host.cast_events(cast_anim), |own| own.events);
        // The projectile of a use that flies one is made at the clip's event 9 (`CCCreature::OnAnimEventProjectileLoad` 0x006B6F60).
        // A clip with no event 9 makes it at its launch (Paragon's own shape for a clip the exe would give no projectile).
        let [_, load_event, launch_event] = events;
        self.load = self.flight.and(load_event.or(launch_event)).map(|load| now + load);
        // A clip of the creature's own trees with no projectile raises each of its event 7s (#304: Assault's four).
        // With no cast row the step's flag 1 decides (`GetFlag(1)` at 0x007A76A4, `JZ 0x007A781F` at 0x007A76AB): clear, for an
        // aimed ability (`Flags` & 1) whose target was not seen, so no aim steps were queued, sub-action 8 answers 1 with no
        // impact. A use with `aim_fire` set but no Aim clip comes here too and keeps the impact, as the comment above says.
        let impacts = if cast_anim == 0 && self.row.flags & 1 != 0 && !self.aim_fire {
            Impacts::at(std::iter::empty())
        } else {
            cast_impacts(
                own.as_ref().map(|own| own.impacts.as_slice()),
                self.flight.is_some(),
                events,
                now,
                seconds,
            )
        };
        // The command lasts sub-action 37's time, four fifths of the cast's step length over the
        // creature's own trees, a missing node counting -1 s (`cast_command_seconds`); the arcane horror's Cast Area has
        // no Cast Area end, so its area casts end at 1.01 s, not at its 2.27 s clip's end (#213; DAOLib 26f1d38). A time
        // of 0 or less leaves no time (0x007A1AE0, signed), so sub-action 37 reaches its phase switch in the run that
        // played the clip: `SubAction::RemainingMs` (0x007A1AE0, called at 0x007A464E) answers 0 for a duration of 0 or less, and
        // with its phase 0 and no TransitionTo asked the step answers 1 (0x007A4390). The cast then ends at its next step, and
        // the end resets the cast record (`Commands::EndShared` 0x00746900, `CastRecord::Reset` at 0x00746ABF), so an impact
        // not yet due finds the record's ability 0 and raises nothing (`RaiseAbilityImpact` 0x006AF488).
        // Whatever the creature has loaded: the use adds sub-action 37 with flag 3 for any cast row but 0 (0x007A781A), and
        // its time is the row's step length's. A use with no cast row plays nothing and has no time.
        let command = if cast_anim > 0 {
            host.cast_command_seconds(f.game.world, object, cast_anim)
        } else {
            0.0
        };
        let then = match (clip, end) {
            (Some(Some(length)), Some(end_length)) => Some((now + length, end_row, end_length, false)),
            _ => None,
        };
        // The cast clip's TransitionTo, played when it is done (Done, 0x00696C50, at 3.0).
        if then.is_some() && end.is_some() {
            host.then_once(end_row);
        }
        self.phase = CastPhase::Cast {
            impacts,
            until: now + command.max(hold),
            then,
        };
        // With no cast clip, the impact and the last sub-action's answer come in this same frame, the end at the next step.
        self.cast_phase(f, host, object)
    }

    /// An aimed ability's shot ([`CastPhase::Aimed`]), its steps as a ranged attack's (`QueueAimFireIfSeen` 0x007A4DD0): Aim
    /// for the scripts' attack time where they set one, else at its own length ([`crate::game::swing::aim_step`]; the command's
    /// end zeroes that time, so a talent's plays at speed 1.0 unless its own scripts set one), the aim's loop for
    /// SetAimLoopDuration's seconds where the talent's scripts set one, Fire, its impact at Fire's ProjectileFire event
    /// (else half of it), then Withdraw.
    fn aimed(
        &mut self,
        f: &mut Functions<'_>,
        host: &mut dyn UseHost,
        object: u32,
        aim_length: f32,
    ) -> (Answer, Option<Launched>) {
        let now = host.now();
        let combat = f.game.world.get(object).map(|o| &o.creature.combat);
        let wait = crate::ai::movement::ms_seconds(combat.map_or(0, |c| c.aim_loop_ms()).max(0));
        // The Aim step's float 3 (0x007A4E7C..0x007A4EA6) from the combat data's attack time, +0x64.
        let (aim_seconds, aim_speed) =
            crate::game::swing::aim_step(aim_length, combat.map_or(0, |c| c.attack_duration_ms()));
        let fire = host.clip(FIRE);
        let fire_length = fire.unwrap_or(0.0);
        let withdraw = host.clip(WITHDRAW).filter(|_| fire.is_some());
        let [_, fire_load, fire_launch] = host.cast_events(FIRE);
        let plan = plan_aimed(
            now,
            aim_seconds,
            wait,
            fire,
            withdraw,
            host.clip(AIM_LOOP).is_some(),
            fire_launch,
        );
        // The shot's projectile is made at Aim's ProjectileLoad (event 9), played at the Aim's speed, else at Fire's
        // (`swing::plan_shot`'s arrow, 0x006B6F60).
        let [_, aim_load, _] = host.cast_events(AIM);
        self.load = aim_load
            .map(|at| now + at / aim_speed)
            .or_else(|| fire_load.zip(plan.fire_at).map(|(at, fire)| fire + at))
            .or(Some(plan.impact_at));
        host.play_at_speed(AIM, aim_speed);
        host.say(format!(
            "{now:.2} s: object {object} aims ability {}: aim {aim_seconds:.2} s, wait {wait:.2} s, fire {:.2} s",
            self.ability,
            fire_length + withdraw.unwrap_or(0.0)
        ));
        self.phase = CastPhase::Aimed {
            wait: plan.wait,
            loop_at: plan.loop_at,
            fire_at: plan.fire_at,
            withdraw_at: plan.withdraw_at,
            impact_at: plan.impact_at,
            impacted: false,
            until: plan.until,
        };
        self.cast_phase(f, host, object)
    }
    /// The cast's impact: a projectile launched, or CAST_IMPACT queued now.
    fn impact(&self, f: &mut Functions<'_>, host: &mut dyn UseHost, object: u32) -> Option<Launched> {
        let now = host.now();
        let (ability, target) = (self.ability, self.target);
        // The point kept: a ground target's, else the object target's place when last seen.
        let kept = if target == crate::scripting::value::OBJECT_INVALID {
            self.point
        } else {
            self.seen
        };
        if let Some(flight) = self.flight {
            // Where the projectile flies to (`CProjectile::GetDestination` 0x007E7120), its hook the 0 it was made with
            // (0x007E8522): `StartProjectile` (0x00679B10) is not run for a cast's projectile here.
            let mut hook = 0;
            let to = super::get_destination(f.game.world, target, &mut hook, kept);
            if self.row.flags & 1 != 0 {
                // A weapon-path projectile (an archer's talent): its arrow is spent as an attack's is.
                crate::game::items::shot_fired(f, object);
            }
            // The record was handed on at the load (0x006B6F60, `Casting::load`, always due by the launch); the launch's
            // event reads it (0x006AFA97), not the use.
            crate::game::combat::ability::projectile_launched(f, object, self.loaded.as_ref()); // slot 55's call, 0x00694F3A
            let record = self.loaded.unwrap_or(crate::game::combat::CastRecord::RESET);
            let from = host.here();
            let distance = from.xy().distance(to.xy());
            let seconds = flight.seconds_to(distance);
            host.say(format!(
                "{now:.2} s: object {object} launches projectile {} of ability {ability} at {target}: {distance:.1} m, {seconds:.2} s",
                self.row.projectile
            ));
            let start = from + Vec3::Z * PROJECTILE_HEIGHT;
            return Some(Launched {
                caster: object,
                ability,
                item: self.item,
                record,
                row: self.row.projectile,
                crust: self.row.crust,
                start,
                target,
                hook,
                from,
                to,
                flight,
                launched: now,
                arrives: now + seconds,
            });
        }
        let health = current_of(f.game.world, target, PROPERTY_HEALTH);
        if self.row.cast_anim > 0 {
            // A cast clip's impact is its animation's (its event 7, or event 9 with no projectile: 0x006B6F60 goes to
            // 0x006AF430(0)), raised from the cast record SetAbilityResult filled, `nHit` from 1; none when the record
            // is empty (ABILITIES.md, ANIMATION.md "Impact timing"). The impact has no int 3 here: int 3 is set only when the
            // record's event string is not empty (0x006AF53D), which only an event 7 assigns (`OnAnimationEvent` 0x006C0C63)
            // and `CastRecord::Reset` (0x00695420) empties; no event 7 has run on this path, as 0x006AF430(0)'s.
            let raised = crate::game::combat::ability::animation_impact(f.game.world, f.game.tables, object, "");
            host.say(format!(
                "{now:.2} s: object {object}: ABILITY_CAST_IMPACT {ability} of its cast clip (raised {raised}) at {target} (health {health:?})"
            ));
            return None;
        }
        // No cast clip: the use raises its impact itself (sub-action 8, 0x007A7440), from the cast record CAST_START's
        // SetAbilityResult filled, not from the use. No projectile flies, so no hook node is read.
        crate::game::combat::ability::cast_impact(f, object);
        host.say(format!(
            "{now:.2} s: object {object}: ABILITY_CAST_IMPACT {ability} at {target} (health {health:?})"
        ));
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::carrier::recorded::Recorded;
    use crate::world::state::object::ObjectType;

    impl UseHost for Recorded {
        fn plays_clips(&self) -> bool {
            false
        }
        fn play_at_speed(&mut self, row: i32, speed: f32) {
            self.asked.push("play");
            self.played.push(row);
            self.speeds.push((row, speed));
        }
        fn then_once(&mut self, _row: i32) {
            self.asked.push("then_once");
        }
        fn stand(&mut self) {
            self.asked.push("stand");
        }
        fn drop_walk(&mut self) {
            self.asked.push("drop_walk");
        }
        fn hand_back(&mut self, finished: bool, until: Option<(f32, i32)>) {
            self.asked.push("hand_back");
            self.handed_back = Some((finished, until));
        }
        fn own_cast_timing(&self, _world: &World, _object: u32, _row: i32) -> Option<OwnCast> {
            None
        }
        fn cast_command_seconds(&self, _world: &World, _object: u32, _row: i32) -> f32 {
            crate::game::cast::cast_command_seconds(self.step_ms)
        }
        fn animation_length(&self, _world: &World, _object: u32, row: i32) -> f32 {
            self.clip(row).unwrap_or(0.0)
        }
    }

    /// The use's steps run for one of its owner's steps, from where `state`'s phase and flags say it is, in the order the
    /// start and the pending step add them (`UseAbility::started`, `UseAbility::queued_by_pending`): the approach unless
    /// the use moves not or its turn has begun, the turn, the pending step, the conjure, the use; each done hands on to
    /// the next in the same step. A failure ends the command, as the runner does. The state while the use goes on (its
    /// last step done too: finished, the command waiting for its next step's head), and the projectile launched.
    fn run(
        mut state: Casting,
        f: &mut Functions<'_>,
        host: &mut Recorded,
        caster: u32,
    ) -> (Option<Casting>, Option<Launched>) {
        let mut length_ms = 0;
        let mut launched = None;
        let answer = (|| {
            match state.phase {
                CastPhase::Approach => {
                    if state.moves.approach && !state.turning && !state.turn_begun {
                        let answer = state.approach_run(f, host, caster);
                        if answer != Answer::Done {
                            return answer;
                        }
                    }
                    if state.moves.turn {
                        let answer = state.turn_run(f, host, caster);
                        if answer != Answer::Done {
                            return answer;
                        }
                    }
                    if state.row.conjure_unread {
                        return Answer::Done;
                    }
                    let answer = state.pending_run(f, host, caster);
                    if answer != Answer::Done {
                        return answer;
                    }
                    let answer = state.conjure_run(f, host, caster, &mut length_ms);
                    if answer != Answer::Done {
                        return answer;
                    }
                }
                CastPhase::Conjure { .. } => {
                    let answer = state.conjure_run(f, host, caster, &mut length_ms);
                    if answer != Answer::Done {
                        return answer;
                    }
                }
                _ => {}
            }
            let (answer, projectile) = state.cast_run(f, host, caster);
            launched = projectile;
            answer
        })();
        match answer {
            Answer::Failed(status) => {
                f.game.world.complete(caster, status);
                (None, launched)
            }
            Answer::Done if state.row.conjure_unread && matches!(state.phase, CastPhase::Approach) => {
                f.game.world.complete(caster, SUCCESSFUL);
                (None, launched)
            }
            _ => (Some(state), launched),
        }
    }

    /// A caster with a use of `ability` at a target a metre off under way, and the use's state in `phase`.
    fn casting(world: &mut World, phase: CastPhase) -> (u32, u32, Casting) {
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let caster = world.add(ObjectType::Creature, "caster", "", area, Vec3::ZERO);
        let target = world.add(ObjectType::Creature, "target", "", area, Vec3::X);
        world.add_command(
            caster,
            CommandData {
                kind: USE_ABILITY,
                ints: vec![1],
                objects: vec![target],
                ..CommandData::default()
            },
        );
        world.start_next(caster, None);
        let command = world.get(caster).unwrap().current.as_ref().unwrap().id;
        let state = Casting {
            command,
            ability: 1,
            target,
            point: Vec3::ZERO,
            seen: Vec3::ZERO,
            vector: Vec3::ZERO,
            item: crate::scripting::value::OBJECT_INVALID,
            row: crate::game::combat::ability::AbilityRow::default(),
            reach: Some(1.0),
            melee: false,
            loop_anim: None,
            flight: None,
            stance: None,
            moves: crate::game::combat::ability::UseMoves {
                approach: false,
                turn: false,
            },
            conjure: 0.0,
            conjure_effect: 0,
            conjure_speed: 1.0,
            walked_off: false,
            turning: false,
            approach_begun: false,
            turn_begun: false,
            aim_fire: false,
            approach: Approach::default(),
            phase,
            load: None,
            loaded: None,
            away: 0.0,
        };
        (caster, target, state)
    }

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

    /// The cast command lasts what the creature's step length gives (sub-action 37 with flag 3, 0x007A44AE: `L - L * 20 /
    /// 100` of `CCCreature::AnimationStepLength` 0x006957A0), whatever its loaded clips' own lengths; a creature with no
    /// model has a step of 0 (0x006957A6) and so no time.
    #[test]
    fn a_cast_lasts_its_step_lengths_time_not_its_clips() {
        /// Fixture: the direct cast's row, whose TransitionTo is its end row.
        const CAST_ROW: i32 = 246;
        /// Fixture: a clip far longer than any step asked for, so a length taken from the clips would show.
        const CLIP_SECONDS: f32 = 5.0;
        /// Fixture: the arcane horror's Cast Area step, 2267 ms less the missing end node's second.
        const STEP_MS: i32 = 1267;
        /// Fixture: a cast row a creature is given no clip for (the bear's Slam).
        const UNLOADED_ROW: i32 = 2017;
        let cast = |row: i32, clip_seconds: Option<f32>, step_ms: i32| {
            let mut world = World::default();
            let (caster, _, mut state) = casting(&mut world, CastPhase::Approach);
            state.row.cast_anim = row;
            let mut host = Recorded {
                clips: clip_seconds.map(|seconds| (row, seconds)).into_iter().collect(),
                step_ms,
                ..Recorded::default()
            };
            let mut f = crate::scripting::delivery::functions(&mut world);
            let (answer, _) = state.cast_clip(&mut f, &mut host, caster, 0.0);
            assert!(!matches!(answer, Answer::Failed(_)), "the use goes on");
            state.phase
        };
        let wanted = crate::game::cast::cast_command_seconds(STEP_MS);
        let CastPhase::Cast { until, .. } = cast(CAST_ROW, Some(CLIP_SECONDS), STEP_MS) else {
            panic!("the use is not in its cast");
        };
        assert_eq!(until, wanted);
        assert!(until < CLIP_SECONDS, "not the clip's length, nor a share of the clips'");
        // No time at all: the last sub-action answers in the run that played the clip, and the use waits for its end.
        assert!(
            matches!(cast(CAST_ROW, Some(CLIP_SECONDS), 0), CastPhase::Done { .. }),
            "a step of 0 leaves the cast no time"
        );
        // A row with nothing loaded for it is timed the same way: the exe adds sub-action 37 for any row but 0
        // (0x007A781A) and has no other time for a cast.
        let CastPhase::Cast { until, .. } = cast(UNLOADED_ROW, None, STEP_MS) else {
            panic!("the use with no clip loaded is not in its cast");
        };
        assert_eq!(
            until, wanted,
            "not a fixed time of its own for a clip that is not loaded"
        );
    }

    /// 0x0073D320 and 0x007A7440: a use whose last sub-action has answered 1 is finished, not ended: the command stays
    /// current for the frame and its end comes at the creature's next step.
    #[test]
    fn a_use_whose_cast_is_over_stays_current_and_waits_for_its_next_step() {
        let mut world = World::default();
        let phase = CastPhase::Cast {
            impacts: Impacts::at(std::iter::empty()),
            until: 0.0,
            then: None,
        };
        let (caster, _, state) = casting(&mut world, phase);
        let mut host = Recorded::default();
        let mut f = crate::scripting::delivery::functions(&mut world);
        let (left, launched) = run(state, &mut f, &mut host, caster);
        let left = left.expect("the use waits for the step's head");
        assert!(matches!(left.phase, CastPhase::Done { keep: None }));
        assert!(launched.is_none());
        assert_eq!(
            f.game.world.get(caster).unwrap().current.as_ref().map(|c| c.kind),
            Some(USE_ABILITY)
        );
        assert_eq!(
            host.handed_back,
            Some((true, None)),
            "the body is handed back as the last sub-action is done"
        );
    }

    /// A use of a ranged ability approaching its target, out of its reach of half a metre (`dead` sets the target's
    /// health to 0), run one frame: whether it goes on, and what it asked of its host.
    fn ranged_approach(
        row: crate::game::combat::ability::AbilityRow,
        reach: f32,
        dead: bool,
        blind: bool,
    ) -> (bool, Vec<&'static str>) {
        let mut world = World::default();
        let (caster, target, mut state) = casting(&mut world, CastPhase::Approach);
        crate::test_support::set_health(&mut world, caster, 10.0);
        crate::test_support::set_health(&mut world, target, if dead { 0.0 } else { 10.0 });
        state.row = row;
        state.reach = Some(reach);
        state.moves.approach = true;
        let mut host = Recorded {
            blind,
            ..Recorded::default()
        };
        let mut f = crate::scripting::delivery::functions(&mut world);
        let (left, _) = run(state, &mut f, &mut host, caster);
        (left.is_some(), host.asked)
    }

    /// `Commands::UseAbilityStart` (0x00743F50) sets the ranged approach's flag 13 from TargetType's bit 6 (`SHR EAX, 6; AND
    /// EAX, 1`, 0x00744437..0x00744440), `ApproachTargetValid`'s (0x007A59C0) allow-dead: the approach to a body goes on
    /// walking, where any other ranged ability's ends at a dead target.
    #[test]
    fn use_ability_start_0x00743f50_a_body_abilitys_ranged_approach_goes_on_to_a_dead_target() {
        let row = |target_type: i32| crate::game::combat::ability::AbilityRow {
            range: 1,
            target_type,
            ..Default::default()
        };
        let (goes_on, asked) = ranged_approach(row(crate::game::combat::ability::TARGET_BODY), 0.5, true, false);
        assert!(goes_on, "the approach to a body is valid");
        assert!(asked.contains(&"walk"));
        let (goes_on, asked) = ranged_approach(row(crate::game::combat::ability::TARGET_HOSTILE), 0.5, true, false);
        assert!(!goes_on, "no flag 13: a dead target ends the approach");
        assert!(!asked.contains(&"walk"));
        let (goes_on, _) = ranged_approach(row(crate::game::combat::ability::TARGET_HOSTILE), 0.5, false, false);
        assert!(goes_on, "a living target is approached");
    }

    /// The ranged approach's flag 7 is the row's own Projectile not being 0 (0x00744387..0x00744406): within its reach
    /// with no line of sight, an ability with one walks on for a sight, and one without is arrived, whatever projectile
    /// the use then flies (an archer's shot flies its weapon's).
    #[test]
    fn use_ability_start_0x00743f50_the_ranged_approach_asks_a_sight_by_the_rows_own_projectile() {
        let row = |approach_sight: bool, projectile: i32| crate::game::combat::ability::AbilityRow {
            range: 1,
            approach_sight,
            projectile,
            ..Default::default()
        };
        let (goes_on, asked) = ranged_approach(row(true, 0), 5.0, false, true);
        assert!(goes_on && asked.contains(&"walk"), "no sight: it walks on");
        let (_, asked) = ranged_approach(row(false, 9), 5.0, false, true);
        assert!(!asked.contains(&"walk"), "flag 7 clear: arrived without a sight");
        let (_, asked) = ranged_approach(row(true, 0), 5.0, false, false);
        assert!(!asked.contains(&"walk"), "seen within its reach: arrived");
    }

    /// `Commands::UseAbilityEnd` (0x00746BA0), a use that did not end in success: the ability's `ConjureVFX` where it names
    /// one (0x00746C29) is taken off the creature with `RemoveMatchingEffects` (0x00746C84) by two matchers, the ability
    /// (`AbilityIs` 0x006517F0) and the row (`VfxIs` 0x00742D10): a visual of another row or of another ability stays. An
    /// ability whose `ConjureVFX` is 0 removes nothing.
    #[test]
    fn use_ability_end_0x00746ba0_removes_the_failed_uses_conjure_by_ability_and_row() {
        /// Fixture: an ability whose ConjureVFX is `ROW`, one with none, and another visual's row.
        const WITH: i32 = 7;
        const WITHOUT: i32 = 8;
        const ROW: i32 = 12;
        const OTHER_ROW: i32 = 13;
        const ROWS: crate::test_support::Tables = crate::test_support::Tables {
            ints: &[
                (crate::TABLE_ABILITIES, "AbilityType", crate::test_support::ANY, 1),
                (crate::TABLE_ABILITIES, "TargetType", crate::test_support::ANY, 1),
                (crate::TABLE_ABILITIES, "Range", crate::test_support::ANY, 0),
                (crate::TABLE_ABILITIES, "ConjureVFX", WITH, ROW),
                (crate::TABLE_ABILITIES, "ConjureVFX", crate::test_support::ANY, 0),
            ],
            ..crate::test_support::Tables::NONE
        };
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
        // Three held visuals: the ability's conjure, the same ability's of another row, another ability's of the same row.
        let mut ids = Vec::new();
        for (row, ability) in [(ROW, WITH), (OTHER_ROW, WITH), (ROW, WITHOUT)] {
            let mut f = crate::scripting::delivery::functions(&mut world);
            f.game.tables = Some(&ROWS);
            let id = crate::game::effects::engine_adds::add_conjure_effect(&mut f, c, row, ability, 1500);
            assert_ne!(id, 0);
            // The engine int 2 is what VfxIs reads (0x00742D14): the visual's start writes the row there.
            for e in world.get_mut(c).unwrap().effects.iter_mut().filter(|e| e.id == id) {
                if e.engine.ints.len() < 3 {
                    e.engine.ints.resize(3, 0);
                }
                e.engine.ints[2] = row;
            }
            ids.push(id);
        }
        let listed = |w: &World| -> Vec<bool> {
            ids.iter()
                .map(|id| w.get(c).unwrap().effects.iter().any(|e| e.id == *id && !e.invalid))
                .collect()
        };
        let ends = |w: &mut World, ability: i32| {
            w.failed_uses.push((c, ability));
            let mut f = crate::scripting::delivery::functions(w);
            f.game.tables = Some(&ROWS);
            take_failed_uses(&mut f);
        };
        ends(&mut world, WITHOUT);
        assert_eq!(listed(&world), [true, true, true], "no ConjureVFX: nothing removed");
        assert!(world.failed_uses.is_empty());
        ends(&mut world, WITH);
        assert_eq!(listed(&world), [false, true, true]);
        assert!(world.failed_uses.is_empty());
    }

    /// The use's end on the body (0x00746BA0) for a use that did not succeed, a clear's: the body handed back to the host,
    /// as not finished and with no end clip, its melee place let go.
    #[test]
    fn a_use_no_longer_current_hands_its_body_back() {
        let mut world = World::default();
        let (caster, _, _) = casting(&mut world, CastPhase::Approach);
        world.clear_all_commands(caster);
        let mut host = Recorded::default();
        Casting::end_on_body(&mut host, None);
        assert_eq!(host.handed_back, Some((false, None)));
    }

    /// An attack that has taken the use's place plays its own clips: the use lets its path go and plays nothing over it.
    #[test]
    fn a_use_an_attack_took_over_only_drops_its_path() {
        let mut world = World::default();
        let (caster, target, state) = casting(&mut world, CastPhase::Approach);
        world.clear_all_commands(caster);
        world.add_command(
            caster,
            CommandData {
                kind: ATTACK,
                objects: vec![target],
                ..CommandData::default()
            },
        );
        world.start_next(caster, None);
        let _ = state;
        let mut host = Recorded::default();
        Casting::end_on_body(&mut host, Some(ATTACK));
        assert_eq!(host.asked, ["drop_path"]);
    }

    /// An aimed use whose Fire step falls due at 1 s, its aim's loop at 5 s and its Withdraw at 6 s, its impact at 10 s.
    fn aimed_use(world: &mut World) -> (u32, Casting) {
        let phase = CastPhase::Aimed {
            wait: (0.0, 0.0),
            loop_at: Some(5.0),
            fire_at: Some(1.0),
            withdraw_at: Some(6.0),
            impact_at: 10.0,
            impacted: false,
            until: 20.0,
        };
        let (caster, _, state) = casting(world, phase);
        (caster, state)
    }

    /// A host with clips for the aim's loop, Fire and Withdraw, at `now`.
    fn aim_host(now: f32) -> Recorded {
        Recorded {
            now,
            clips: [(AIM_LOOP, 1.0), (FIRE, 1.0), (WITHDRAW, 1.0)].into_iter().collect(),
            ..Recorded::default()
        }
    }

    /// `SubActionPool::Release` (0x0073C810, called by `RunCurrentCommand` 0x0073CB60 after a handler's answer other than 0)
    /// frees a finished sub-action's data and clears the caller's handle (0x0073C883, 0x0073C8F9): Fire's step, once it has
    /// played, is gone from the use and does not run again.
    #[test]
    fn a_finished_sub_action_is_let_go_and_not_run_again() {
        let mut world = World::default();
        let (caster, state) = aimed_use(&mut world);
        let mut host = aim_host(1.5);
        let mut f = crate::scripting::delivery::functions(&mut world);
        let (left, _) = run(state, &mut f, &mut host, caster);
        let left = left.expect("the use goes on");
        assert_eq!(host.played, [FIRE]);
        let CastPhase::Aimed { fire_at, .. } = left.phase else {
            panic!("the use left its aim");
        };
        assert_eq!(fire_at, None, "the finished step is no longer held");
    }

    /// The release lowers the live count by one and moves the last live record into the freed slot (0x0073C888,
    /// 0x0073C8CB): the use's other steps stay, each still due at its own time.
    #[test]
    fn letting_one_sub_action_go_keeps_the_others() {
        let mut world = World::default();
        let (caster, state) = aimed_use(&mut world);
        let mut host = aim_host(1.5);
        let mut f = crate::scripting::delivery::functions(&mut world);
        let (left, _) = run(state, &mut f, &mut host, caster);
        let CastPhase::Aimed {
            loop_at,
            withdraw_at,
            impact_at,
            impacted,
            until,
            ..
        } = left.expect("the use goes on").phase
        else {
            panic!("the use left its aim");
        };
        assert_eq!((loop_at, withdraw_at), (Some(5.0), Some(6.0)));
        assert_eq!((impact_at, impacted, until), (10.0, false, 20.0));
    }

    /// A record not in the pool or already past its live count is left alone (0x0073C871, 0x0073C87F): a step let go is
    /// not let go, nor played, a second time, and the steps still live are not touched by it.
    #[test]
    fn a_sub_action_already_let_go_is_not_let_go_again() {
        let mut world = World::default();
        let (caster, state) = aimed_use(&mut world);
        let mut host = aim_host(1.5);
        let mut f = crate::scripting::delivery::functions(&mut world);
        let (left, _) = run(state, &mut f, &mut host, caster);
        host.now = 2.0;
        let (left, _) = run(left.expect("the use goes on"), &mut f, &mut host, caster);
        assert_eq!(host.played, [FIRE], "Fire is played once");
        let CastPhase::Aimed {
            fire_at,
            loop_at,
            withdraw_at,
            ..
        } = left.expect("the use goes on").phase
        else {
            panic!("the use left its aim");
        };
        assert_eq!((fire_at, loop_at, withdraw_at), (None, Some(5.0), Some(6.0)));
    }

    /// `RunCurrentCommand` (0x0073CB60) walks the list again from its head after a 1 (0x0073CC84): the stance's end, a cast
    /// with no clip and no time, and its impact all run in one call, and the use is left done and still current.
    #[test]
    fn sub_actions_finishing_together_all_run_in_one_frame() {
        let mut world = World::default();
        let (caster, _, state) = casting(&mut world, CastPhase::Stance { until: 0.0 });
        let mut host = Recorded::default();
        let mut f = crate::scripting::delivery::functions(&mut world);
        let (left, _) = run(state, &mut f, &mut host, caster);
        let left = left.expect("the use waits for its end");
        assert!(matches!(left.phase, CastPhase::Done { keep: None }));
        assert_eq!(
            f.game.world.get(caster).unwrap().current.as_ref().map(|c| c.kind),
            Some(USE_ABILITY)
        );
    }

    /// A handler's 0 spends the rest of the frame (0x0073CC9D): a stance not yet over keeps the use in it, and nothing after
    /// it (the cast clip) begins this frame.
    #[test]
    fn a_sub_action_going_on_holds_the_ones_after_it() {
        let mut world = World::default();
        let (caster, _, state) = casting(&mut world, CastPhase::Stance { until: 5.0 });
        let mut host = Recorded {
            now: 1.0,
            ..Recorded::default()
        };
        let mut f = crate::scripting::delivery::functions(&mut world);
        let (left, launched) = run(state, &mut f, &mut host, caster);
        let left = left.expect("the stance goes on");
        assert!(matches!(left.phase, CastPhase::Stance { until } if until == 5.0));
        assert!(launched.is_none());
        assert!(host.played.is_empty() && host.lines.is_empty());
    }

    /// `UseAbility` (0x007A7440) links the draw or sheathe (48) in front of the list (`CCObject::LinkSubAction` 0x0073CF20 with
    /// front set, 0x0073CCD0) and the cast clip (37) at its back: the stance runs first and the cast clip only after it.
    #[test]
    fn a_sub_action_linked_in_front_runs_before_the_ones_queued() {
        /// Fixture: the direct cast's row.
        const CAST_ROW: i32 = 246;
        let mut world = World::default();
        let (caster, _, mut state) = casting(&mut world, CastPhase::Stance { until: 2.0 });
        state.row.cast_anim = CAST_ROW;
        let mut host = Recorded {
            now: 1.0,
            clips: [(CAST_ROW, 1.0)].into_iter().collect(),
            step_ms: 1000,
            ..Recorded::default()
        };
        let mut f = crate::scripting::delivery::functions(&mut world);
        let (left, _) = run(state, &mut f, &mut host, caster);
        let left = left.expect("the stance goes on");
        assert!(host.played.is_empty(), "the cast clip waits for the stance");
        host.now = 2.0;
        let (left, _) = run(left, &mut f, &mut host, caster);
        assert_eq!(host.played, [CAST_ROW]);
        assert!(matches!(left.expect("the cast goes on").phase, CastPhase::Cast { .. }));
    }

    /// Sub-actions linked at the back (`LinkSubAction` 0x0073CF20 with front clear, `push_back` at 0x0073CF42) run in the
    /// order they were added: the aim's loop, Fire and Withdraw (0x007A4DD0), all due in one frame, play in that order.
    #[test]
    fn sub_actions_linked_at_the_back_run_in_the_order_added() {
        let phase = CastPhase::Aimed {
            wait: (0.0, 0.0),
            loop_at: Some(1.0),
            fire_at: Some(2.0),
            withdraw_at: Some(3.0),
            impact_at: 10.0,
            impacted: false,
            until: 20.0,
        };
        let mut world = World::default();
        let (caster, _, state) = casting(&mut world, phase);
        let mut host = aim_host(5.0);
        let mut f = crate::scripting::delivery::functions(&mut world);
        let (left, _) = run(state, &mut f, &mut host, caster);
        assert!(left.is_some());
        assert_eq!(host.played, [AIM_LOOP, FIRE, WITHDRAW]);
    }

    /// Fixture: the moment the aimed use's stance is over and its steps are queued.
    const AIM_BEGINS: f32 = 3.0;
    /// Fixture: the caster's Aim clip's length.
    const AIM_SECONDS: f32 = 1.0;
    /// Fixture: its Fire clip's length.
    const FIRE_SECONDS: f32 = 0.8;

    /// An aimed use that saw its target (`aim_fire`) past its stance at [`AIM_BEGINS`], the caster's attack time `duration`
    /// and aim loop `aim_loop` as its scripts set them: the use's phase and the host that played it.
    fn aim(duration: Option<f32>, aim_loop: Option<f32>, aim_fire: bool) -> (CastPhase, Recorded) {
        /// Fixture: the direct cast's row, the use's cast clip where it does not aim.
        const CAST_ROW: i32 = 246;
        let mut world = World::default();
        let (caster, _, mut state) = casting(&mut world, CastPhase::Stance { until: 0.0 });
        state.aim_fire = aim_fire;
        state.row.cast_anim = CAST_ROW;
        let combat = &mut world.get_mut(caster).unwrap().creature.combat;
        if let Some(seconds) = duration {
            combat.set_attack_duration(seconds);
        }
        if let Some(seconds) = aim_loop {
            combat.set_aim_loop_duration(seconds);
        }
        let mut host = Recorded {
            now: AIM_BEGINS,
            clips: [
                (AIM, AIM_SECONDS),
                (AIM_LOOP, 1.0),
                (FIRE, FIRE_SECONDS),
                (WITHDRAW, 0.4),
                (CAST_ROW, 1.0),
            ]
            .into_iter()
            .collect(),
            step_ms: 1000,
            ..Recorded::default()
        };
        let mut f = crate::scripting::delivery::functions(&mut world);
        let (left, _) = run(state, &mut f, &mut host, caster);
        (left.expect("the use goes on").phase, host)
    }

    /// `QueueAimFireIfSeen` (0x007A4DD0): the Aim step's float 3 is the Aim clip's length over the attack time (`FIDIV` at
    /// 0x007A4E95), so with one of 2 s the 1 s Aim plays at half speed and its step lasts the 2 s.
    #[test]
    fn an_aimed_use_aims_for_the_scripts_attack_time() {
        let (phase, host) = aim(Some(2.0), None, true);
        assert_eq!(host.speeds, [(AIM, 0.5)]);
        let CastPhase::Aimed { wait, .. } = phase else {
            panic!("the use does not aim");
        };
        assert_eq!(wait.0, AIM_BEGINS + 2.0);
    }

    /// With no attack time (`JLE` at 0x007A4E7C: none, or 0 as the command's end leaves it) float 3 is not set and the Aim
    /// plays at speed 1 for its own length.
    #[test]
    fn with_no_attack_time_the_aim_plays_at_its_own_length() {
        for duration in [None, Some(0.0)] {
            let (phase, host) = aim(duration, None, true);
            assert_eq!(host.speeds, [(AIM, 1.0)], "{duration:?}");
            let CastPhase::Aimed { wait, .. } = phase else {
                panic!("the use does not aim");
            };
            assert_eq!(wait.0, AIM_BEGINS + AIM_SECONDS, "{duration:?}");
        }
    }

    /// The three steps linked at the back in order (0x007A4EB2, 0x007A4F21, 0x007A4F6E): Aim, then the aim's wait (sub-action
    /// 6, its loop playing), then Fire, which runs on into its Withdraw.
    #[test]
    fn an_aimed_use_aims_then_waits_then_fires() {
        let (phase, host) = aim(None, Some(0.5), true);
        assert_eq!(host.played, [AIM]);
        let CastPhase::Aimed {
            wait,
            loop_at,
            fire_at,
            withdraw_at,
            ..
        } = phase
        else {
            panic!("the use does not aim");
        };
        assert_eq!(wait, (AIM_BEGINS + AIM_SECONDS, AIM_BEGINS + AIM_SECONDS + 0.5));
        assert_eq!(loop_at, Some(wait.0));
        assert_eq!(fire_at, Some(wait.1));
        assert_eq!(withdraw_at, Some(wait.1 + FIRE_SECONDS));
    }

    /// Not seen, nothing is queued (`JZ 0x007A4F77` at 0x007A4E32): the use plays its cast clip and no Aim.
    #[test]
    fn a_use_that_did_not_see_its_target_does_not_aim() {
        let (phase, host) = aim(Some(2.0), Some(0.5), false);
        assert!(
            !host.played.contains(&AIM) && host.speeds.is_empty(),
            "{:?}",
            host.played
        );
        assert!(matches!(phase, CastPhase::Cast { .. }));
    }

    /// `CurrentActionQueue::RemoveSubAction` (0x00745240, called at 0x0073CC65 after a handler's answer other than 0) takes
    /// the finished sub-action off the command's list at +0xC: the aim's loop and Fire, both done at 5.5 s, are not run
    /// again at a later step.
    #[test]
    fn remove_sub_action_0x00745240_a_removed_step_is_not_run_again() {
        let mut world = World::default();
        let (caster, state) = aimed_use(&mut world);
        let mut host = aim_host(5.5);
        let mut f = crate::scripting::delivery::functions(&mut world);
        let (left, _) = run(state, &mut f, &mut host, caster);
        assert_eq!(host.played, [AIM_LOOP, FIRE]);
        host.now = 5.8;
        let (left, _) = run(left.expect("the use goes on"), &mut f, &mut host, caster);
        assert_eq!(host.played, [AIM_LOOP, FIRE], "neither removed step runs again");
        let CastPhase::Aimed { loop_at, fire_at, .. } = left.expect("the use goes on").phase else {
            panic!("the use left its aim");
        };
        assert_eq!((loop_at, fire_at), (None, None));
    }

    /// 0x00745240 removes only the given record: Withdraw, still on the list, keeps its own time (6 s) and runs then, after
    /// the steps before it were taken off.
    #[test]
    fn remove_sub_action_0x00745240_keeps_the_other_steps_due_at_their_times() {
        let mut world = World::default();
        let (caster, state) = aimed_use(&mut world);
        let mut host = aim_host(5.5);
        let mut f = crate::scripting::delivery::functions(&mut world);
        let (left, _) = run(state, &mut f, &mut host, caster);
        let left = left.expect("the use goes on");
        let CastPhase::Aimed {
            withdraw_at,
            impact_at,
            impacted,
            until,
            ..
        } = left.phase
        else {
            panic!("the use left its aim");
        };
        assert_eq!(
            (withdraw_at, impact_at, impacted, until),
            (Some(6.0), 10.0, false, 20.0)
        );
        host.now = 6.5;
        let (left, _) = run(left, &mut f, &mut host, caster);
        assert!(left.is_some());
        assert_eq!(host.played, [AIM_LOOP, FIRE, WITHDRAW]);
    }

    /// `ListRemoveValue` skips an empty list (0x00745230): a use whose steps are all taken off goes on with nothing played
    /// and nothing changed.
    #[test]
    fn remove_sub_action_0x00745240_with_no_steps_left_changes_nothing() {
        let phase = CastPhase::Aimed {
            wait: (0.0, 0.0),
            loop_at: None,
            fire_at: None,
            withdraw_at: None,
            impact_at: 10.0,
            impacted: false,
            until: 20.0,
        };
        let mut world = World::default();
        let (caster, _, state) = casting(&mut world, phase);
        let mut host = aim_host(5.0);
        let mut f = crate::scripting::delivery::functions(&mut world);
        let (left, _) = run(state, &mut f, &mut host, caster);
        assert!(host.played.is_empty());
        let CastPhase::Aimed {
            loop_at,
            fire_at,
            withdraw_at,
            impact_at,
            impacted,
            until,
            ..
        } = left.expect("the use goes on").phase
        else {
            panic!("the use left its aim");
        };
        assert_eq!((loop_at, fire_at, withdraw_at), (None, None, None));
        assert_eq!((impact_at, impacted, until), (10.0, false, 20.0));
    }

    /// The trace reads a depletable's current value (PROPERTY_VALUE_CURRENT) and nothing where the scripts set none.
    #[test]
    fn the_current_value_is_the_scripts() {
        let mut world = World::default();
        let (caster, _, _) = casting(&mut world, CastPhase::Approach);
        assert_eq!(current_of(&world, caster, PROPERTY_HEALTH), None);
        world
            .get_mut(caster)
            .unwrap()
            .properties
            .store(PROPERTY_HEALTH, crate::world::properties::CURRENT, 42.0);
        assert_eq!(current_of(&world, caster, PROPERTY_HEALTH), Some(42.0));
    }

    /// The caster's own script: COMMAND_PENDING answered `SetCommandResult(OBJECT_SELF, COMMAND_RESULT_SUCCESS)` (716).
    struct Pending;

    /// Fixture: the name of the caster's script.
    const CASTER_SCRIPT: &str = "caster_core";

    impl crate::scripting::events::Scripts for Pending {
        fn load(&mut self, name: &str) -> Option<std::sync::Arc<crate::scripting::machine::Script>> {
            use crate::scripting::machine::{Op, Script};
            use crate::scripting::value::Value;
            (name == CASTER_SCRIPT).then(|| {
                std::sync::Arc::new(Script::assemble(
                    name,
                    vec![
                        Op::Const(Value::Int(crate::game::combat::ability::RESULT_SUCCESS)),
                        Op::SelfObject,
                        Op::Action {
                            command: crate::scripting::commands::names::SET_COMMAND_RESULT,
                            args: 2,
                        },
                        Op::Retn,
                    ],
                ))
            })
        }
    }

    /// Fixture: a ConjureAnim row, its start clip 1.2 s long.
    const CONJURE_ANIM: i32 = 40;
    const CONJURE_CLIP: f32 = 1.2;

    /// A use of a spell (AbilityType 2) whose approach and turn are done, its caster's script allowing it, its row's
    /// ConjureAnim `conjure_anim`, its conjure `seconds` long at `speed`: the first run of its conjure (sub-action 7,
    /// `CSSubActionHandler::Conjure` 0x007A66A0), after COMMAND_PENDING. What is left of the use, and its host.
    fn first_conjure(
        conjure_anim: i32,
        seconds: f32,
        speed: f32,
        prepare: impl FnOnce(&mut World, u32, &mut Casting),
    ) -> (Option<Casting>, Recorded, World, u32) {
        let mut world = World::default();
        let (caster, _, mut state) = casting(&mut world, CastPhase::Approach);
        world.get_mut(caster).unwrap().script = CASTER_SCRIPT.into();
        state.row.ability_type = 2;
        state.row.conjure_anim = conjure_anim;
        state.conjure = seconds;
        state.conjure_speed = speed;
        prepare(&mut world, caster, &mut state);
        let mut host = Recorded {
            now: 3.0,
            clips: [(CONJURE_ANIM, CONJURE_CLIP)].into_iter().collect(),
            ..Recorded::default()
        };
        let mut scripts = Pending;
        let left = {
            let mut f = crate::scripting::delivery::functions(&mut world);
            f.game.scripts = Some(&mut scripts);
            run(state, &mut f, &mut host, caster).0
        };
        (left, host, world, caster)
    }

    /// The caster's own script answering COMMAND_PENDING with `SetCommandResult(OBJECT_SELF, .0)`.
    struct Answers(i32);

    impl crate::scripting::events::Scripts for Answers {
        fn load(&mut self, name: &str) -> Option<std::sync::Arc<crate::scripting::machine::Script>> {
            use crate::scripting::machine::{Op, Script};
            use crate::scripting::value::Value;
            (name == CASTER_SCRIPT).then(|| {
                std::sync::Arc::new(Script::assemble(
                    name,
                    vec![
                        Op::Const(Value::Int(self.0)),
                        Op::SelfObject,
                        Op::Action {
                            command: crate::scripting::commands::names::SET_COMMAND_RESULT,
                            args: 2,
                        },
                        Op::Retn,
                    ],
                ))
            })
        }
    }

    /// A bar a cut-off conjure left partway and held.
    const LEFT_PARTWAY: crate::game::cast::SubActionProgress = crate::game::cast::SubActionProgress {
        kind: SUBACTION_CONJURE,
        value: 0.4,
        held: true,
    };

    /// `UseAbilityPending` (0x007A83F0) allowed: the progress record is cleared (kind 0, `SetValue(0.0)`, the byte at +0x14 0:
    /// 0x007A873E to 0x007A8749) before the conjure takes it, so the bar a cut-off conjure left partway and held is not held
    /// on: the conjure's `SetValue(0.0)` alone would have kept the byte.
    #[test]
    fn use_ability_pending_0x007a83f0_allowed_clears_the_progress_record() {
        let (_, _, world, caster) = first_conjure(CONJURE_ANIM, 0.5, 1.0, |w, c, _| {
            w.get_mut(c).unwrap().progress = LEFT_PARTWAY;
        });
        let progress = world.get(caster).unwrap().progress;
        assert_eq!(progress.value, 0.0);
        assert!(!progress.held, "cleared before the conjure");
    }

    /// `UseAbilityPending` (0x007A83F0) refused (any result but 1, the `JNZ` at 0x007A864E): -1, nothing queued, so no conjure
    /// plays and the use ends; the progress record is not cleared, the pending step's own begin holding the partway bar.
    #[test]
    fn use_ability_pending_0x007a83f0_refused_queues_nothing_and_clears_no_bar() {
        for result in [0, 2, -5] {
            let mut world = World::default();
            let (caster, _, mut state) = casting(&mut world, CastPhase::Approach);
            world.get_mut(caster).unwrap().script = CASTER_SCRIPT.into();
            world.get_mut(caster).unwrap().progress = LEFT_PARTWAY;
            state.row.ability_type = 2;
            state.row.conjure_anim = CONJURE_ANIM;
            state.conjure = 0.5;
            let mut host = Recorded {
                now: 3.0,
                clips: [(CONJURE_ANIM, CONJURE_CLIP)].into_iter().collect(),
                ..Recorded::default()
            };
            let mut scripts = Answers(result);
            let left = {
                let mut f = crate::scripting::delivery::functions(&mut world);
                f.game.scripts = Some(&mut scripts);
                run(state, &mut f, &mut host, caster).0
            };
            assert!(left.is_none(), "result {result}: the use ends");
            assert!(
                ended_with(&host, crate::game::combat::attack::FAILED),
                "result {result}: {:?}",
                host.lines
            );
            assert!(host.played.is_empty(), "result {result}: no conjure");
            assert_eq!(world.get(caster).unwrap().progress, LEFT_PARTWAY, "result {result}");
        }
    }

    /// `UseAbilityPending` (0x007A83F0) allowed queues the conjure (7, 0x007A86BD) and then the use (8, 0x007A871E), and answers
    /// 1 (0x007A8781): the conjure's step runs next, the use's after its time.
    #[test]
    fn use_ability_pending_0x007a83f0_allowed_queues_the_conjure_then_the_use() {
        let (left, host, _, _) = first_conjure(CONJURE_ANIM, 0.5, 1.0, |_, _, _| {});
        let left = left.expect("the use goes on");
        let CastPhase::Conjure { from, until, .. } = left.phase else {
            panic!("the conjure is not the step under way");
        };
        assert_eq!((from, until), (3.0, 3.5));
        assert!(!ended_with(&host, crate::game::combat::attack::FAILED));
    }

    /// `UseAbilityPending` (0x007A83F0): the ability's `Flags` (rules column 0xD97C90C5) bit 0 asks for the aim (`TEST byte ptr
    /// [ESP+0x20], 0x1` at 0x007A874D, `QueueAimFireIfSeen` at 0x007A876F), a target seen here with no level to block it; with the
    /// bit clear none is asked, and the use's step 8 keeps its instant impact (flag 1 = !(Flags & 1), 0x007A8700).
    #[test]
    fn use_ability_pending_0x007a83f0_flags_bit_0_asks_the_aim() {
        for (flags, aims) in [(1, true), (0, false), (2, false), (3, true)] {
            let (left, ..) = first_conjure(CONJURE_ANIM, 0.5, 1.0, |_, _, s| s.row.flags = flags);
            assert_eq!(left.expect("the use goes on").aim_fire, aims, "flags {flags}");
        }
    }

    /// Fixture: ability 1's row, a spell (AbilityType 2) of Range 1, so its use asks no striking reach.
    const SPELL_ROW: crate::test_support::Tables = crate::test_support::Tables {
        ints: &[
            (crate::TABLE_ABILITIES, "AbilityType", 1, 2),
            (crate::TABLE_ABILITIES, "TargetType", 1, 4),
            (crate::TABLE_ABILITIES, "Range", 1, 1),
        ],
        ..crate::test_support::Tables::NONE
    };

    /// Fixture: the direct cast's row.
    const CAST_ROW: i32 = 246;
    /// Fixture: the result and the vector CAST_START's SetAbilityResult left in the caster's record.
    const RESULT: i32 = 3;
    const RECORD_POINT: Vec3 = Vec3::new(2.0, 0.0, 0.0);

    /// Sub-action 8 (`CSSubActionHandler::UseAbility` 0x007A7440) run once on a use of ability 1 whose row's CastAnim is
    /// `cast_anim` and Flags `flags`, `aim_fire` as its pending step left it, the caster's cast record as CAST_START's
    /// SetAbilityResult fills it; `prepare` sets up the use and its host. What is left of the use, the ABILITY_CAST_IMPACTs
    /// queued to the caster, the caster and the target.
    fn use_step(
        cast_anim: i32,
        flags: i32,
        aim_fire: bool,
        host: &mut Recorded,
        prepare: impl FnOnce(&mut Casting),
    ) -> (Option<Casting>, Vec<crate::scripting::events::EventData>, u32, u32) {
        let mut world = World::default();
        let (caster, target, mut state) = casting(&mut world, CastPhase::Approach);
        state.row.cast_anim = cast_anim;
        state.row.flags = flags;
        state.aim_fire = aim_fire;
        prepare(&mut state);
        world.get_mut(caster).unwrap().creature.cast = crate::game::combat::CastRecord {
            ability: 1,
            target,
            resistance: RESULT,
            point: RECORD_POINT,
            ..crate::game::combat::CastRecord::RESET
        };
        let left = {
            let mut f = crate::scripting::delivery::functions(&mut world);
            f.game.tables = Some(&SPELL_ROW);
            let (answer, _) = state.cast(&mut f, host, caster);
            (!matches!(answer, Answer::Failed(_))).then_some(state)
        };
        let mut impacts = Vec::new();
        while let Some((to, q)) = world.next_due_to() {
            if q.event.kind == crate::game::combat::ability::ABILITY_CAST_IMPACT {
                assert_eq!(to, caster, "an impact is the caster's");
                impacts.push(q.event);
            }
        }
        (left, impacts, caster, target)
    }

    /// With no cast row and the step's flag 1 set (Flags & 1 clear, 0x007A76AB), the use raises ABILITY_CAST_IMPACT itself,
    /// from the caster's cast record (0x007A761E): objects the caster, -1 for a spell's item (0x006A0DA0) and the record's
    /// target (+4); ints only the record's ability and result (+0, +8); location 0 the record's vector (+0x10); the target
    /// field left at -1 (0x0069BAC0). Queued with no delay (0x007A781A), and the use answers 1 (0x007A781F): it goes on.
    #[test]
    fn use_ability_0x007a7440_with_no_cast_row_raises_the_records_impact() {
        let mut host = Recorded::default();
        let (left, impacts, caster, target) = use_step(0, 0, false, &mut host, |_| {});
        assert!(left.is_some(), "the use answers 1 and goes on");
        assert!(!ended_with(&host, crate::game::combat::attack::FAILED));
        let [e] = impacts.as_slice() else {
            panic!("one impact: {impacts:?}");
        };
        assert_eq!(e.creator, caster);
        assert_eq!(e.target, crate::scripting::value::OBJECT_INVALID);
        assert_eq!(e.objects, [caster, crate::scripting::value::OBJECT_INVALID, target]);
        assert_eq!(e.ints, [1, RESULT]);
        assert_eq!(e.locations[0].position, RECORD_POINT);
    }

    /// With no cast row and the step's flag 1 clear (an aimed ability, Flags & 1, whose target was not seen so no aim was
    /// queued: 0x007A76AB jumps to 0x007A781F), the use raises no impact and still answers 1.
    #[test]
    fn use_ability_0x007a7440_an_aimed_ability_with_no_cast_row_and_no_aim_raises_no_impact() {
        let mut host = Recorded::default();
        let (left, impacts, ..) = use_step(0, 1, false, &mut host, |_| {});
        assert!(impacts.is_empty(), "{impacts:?}");
        assert!(left.is_some(), "the use answers 1 and goes on");
        assert!(!ended_with(&host, crate::game::combat::attack::FAILED));
    }

    /// A cast row other than 0 adds sub-action 37 with the row (0x007A7693) and raises no impact itself (0x007A7642 jumps
    /// past the impact): the cast clip plays and its own event raises it later.
    #[test]
    fn use_ability_0x007a7440_a_cast_row_hands_the_impact_to_its_clip() {
        let mut host = Recorded {
            clips: [(CAST_ROW, 1.0)].into_iter().collect(),
            step_ms: 1000,
            ..Recorded::default()
        };
        let (left, impacts, ..) = use_step(CAST_ROW, 0, false, &mut host, |_| {});
        assert!(impacts.is_empty(), "{impacts:?}");
        assert_eq!(host.played, [CAST_ROW]);
        let left = left.expect("the use goes on");
        assert!(matches!(left.phase, CastPhase::Cast { .. }));
    }

    /// After CAST_START the creature's weapon state is set from the step's int 6, with no conjure (`SetWeaponState(creature,
    /// int 6, 0)`, 0x007A763B): weapons not as asked get their draw or sheathe in front of the cast clip, which waits for it.
    #[test]
    fn use_ability_0x007a7440_sets_the_weapon_state_before_the_cast_clip() {
        let mut host = Recorded {
            now: 3.0,
            clips: [(CAST_ROW, 1.0)].into_iter().collect(),
            stance: Some(0.5),
            step_ms: 1000,
            ..Recorded::default()
        };
        let (left, ..) = use_step(CAST_ROW, 0, false, &mut host, |s| s.stance = Some(true));
        let CastPhase::Stance { until } = left.expect("the use goes on").phase else {
            panic!("the draw does not come first");
        };
        assert_eq!(until, 3.5);
        assert!(host.played.is_empty(), "the cast clip waits: {:?}", host.played);
    }

    /// Whether the host was told the use ended with `status` (the use's `end`).
    fn ended_with(host: &Recorded, status: i32) -> bool {
        host.lines
            .iter()
            .any(|l| l.ends_with(&format!("ends ability 1: {status}")))
    }

    /// With a ConjureAnim and a conjure of some milliseconds, the clip is played at the step's float 0, its speed
    /// (`GetFloat(0)` at 0x007A6742, the creature's slot +0xB0 at 0x007A676C), and the conjure lasts its int 4
    /// (0x007A678C): it goes on until its time is out.
    #[test]
    fn conjure_0x007a66a0_plays_the_conjure_anim_at_the_steps_speed() {
        let (left, host, _, _) = first_conjure(CONJURE_ANIM, 0.5, 2.4, |_, _, _| {});
        assert_eq!(host.speeds, [(CONJURE_ANIM, 2.4)]);
        let left = left.expect("the conjure goes on");
        let CastPhase::Conjure { from, until, .. } = left.phase else {
            panic!("the use is not in its conjure");
        };
        assert_eq!((from, until), (3.0, 3.5));
    }

    /// The walk is dropped (`CCCreature::DropWalk`, 0x007A6728) before the conjure's clip is played (0x007A676C).
    #[test]
    fn conjure_0x007a66a0_drops_the_walk_before_its_clip() {
        let (_, host, _, _) = first_conjure(CONJURE_ANIM, 0.5, 1.0, |_, _, _| {});
        let at = |what: &str| host.asked.iter().position(|a| *a == what);
        let (dropped, played) = (at("drop_walk"), at("play"));
        assert!(dropped.is_some() && played.is_some());
        assert!(dropped < played);
    }

    /// A conjure of 0 ms plays no clip (int 4 not above 0, 0x007A6739), and is done on the same run (RemainingMs of a
    /// length 0 is 0, under 1: 0x007A67A2); its walk is still dropped and its weapons still set over the legs (0x007A6780).
    #[test]
    fn conjure_0x007a66a0_of_no_time_plays_no_clip_and_is_done_at_once() {
        let (left, host, _, _) = first_conjure(CONJURE_ANIM, 0.0, 1.0, |_, _, s| s.stance = Some(true));
        assert!(host.speeds.is_empty(), "no clip for a conjure of 0 ms");
        assert!(host.asked.contains(&"drop_walk"));
        assert!(host.asked.contains(&"overlay_stance"));
        assert!(
            left.is_none_or(|s| !matches!(s.phase, CastPhase::Conjure { .. })),
            "the conjure is over in the run that began it"
        );
    }

    /// With a ConjureAnim, the use's weapon state is set over the legs (`SetWeaponState(creature, int 6, 1)`, 0x007A6780),
    /// after the conjure's clip is played (0x007A676C).
    #[test]
    fn conjure_0x007a66a0_sets_the_weapon_state_over_the_legs_after_its_clip() {
        let (_, host, _, _) = first_conjure(CONJURE_ANIM, 0.5, 1.0, |_, _, s| s.stance = Some(false));
        let at = |what: &str| host.asked.iter().position(|a| *a == what);
        let (played, set) = (at("play"), at("overlay_stance"));
        assert!(played.is_some() && set.is_some());
        assert!(played < set);
    }

    /// With no ConjureAnim (int 5 is 0, 0x007A6709) the conjure is done at once with nothing started: no held effect, no
    /// walk dropped, no clip, no weapon state, whatever the conjure's time.
    #[test]
    fn conjure_0x007a66a0_with_no_conjure_anim_starts_nothing() {
        let mut id = 0;
        let (left, host, world, caster) = first_conjure(0, 0.5, 1.0, |w, caster, s| {
            s.stance = Some(true);
            let mut f = crate::scripting::delivery::functions(w);
            id = crate::game::effects::engine_adds::add_conjure_effect(&mut f, caster, 12, 1, 1500);
            s.conjure_effect = id;
        });
        assert!(!host.asked.contains(&"drop_walk"));
        assert!(!host.asked.contains(&"overlay_stance"));
        assert!(host.speeds.is_empty());
        assert!(left.is_none_or(|s| !matches!(s.phase, CastPhase::Conjure { .. })));
        let e = world.get(caster).unwrap().effects.iter().find(|e| e.id == id);
        assert!(e.is_none_or(|e| e.held()), "its held effect is not started");
    }

    /// The use's held visual effect (int 3) is started on the first run with a ConjureAnim
    /// (`SEffectsHolder::StartHeldVisualEffect`, 0x007A6721).
    #[test]
    fn conjure_0x007a66a0_starts_its_held_visual_effect() {
        let mut id = 0;
        let (_, _, world, caster) = first_conjure(CONJURE_ANIM, 0.5, 1.0, |w, caster, s| {
            let mut f = crate::scripting::delivery::functions(w);
            id = crate::game::effects::engine_adds::add_conjure_effect(&mut f, caster, 12, 1, 1500);
            s.conjure_effect = id;
        });
        assert_ne!(id, 0);
        let e = world.get(caster).unwrap().effects.iter().find(|e| e.id == id).cloned();
        assert!(e.is_some_and(|e| !e.held()), "started: no longer held");
    }

    /// A caster whose effects' flags meet `4 << AbilityType` fails −8 on the conjure's first run (0x007A66DA), before
    /// the walk is dropped or anything is played.
    #[test]
    fn conjure_0x007a66a0_a_disabled_caster_fails_before_anything() {
        let (left, host, _, _) = first_conjure(CONJURE_ANIM, 0.5, 1.0, |w, caster, _| {
            w.get_mut(caster)
                .unwrap()
                .effects
                .push(crate::game::effects::EffectData {
                    kind: 1000,
                    flags: crate::game::effects::FLAG_DISABLE_SPELLS,
                    ..Default::default()
                });
        });
        assert!(left.is_none());
        assert!(ended_with(&host, crate::game::combat::ability::DISABLED));
        assert!(!host.asked.contains(&"drop_walk"));
        assert!(host.speeds.is_empty());
    }

    /// A spell's conjure under way from 0 to 2 s, its caster's flags `flags`, run at `now`.
    fn later_conjure(flags: i32, now: f32) -> (Option<Casting>, Recorded) {
        let mut world = World::default();
        let phase = CastPhase::Conjure {
            from: 0.0,
            until: 2.0,
            loop_from: None,
        };
        let (caster, _, mut state) = casting(&mut world, phase);
        state.row.ability_type = 2;
        state.row.conjure_anim = CONJURE_ANIM;
        world
            .get_mut(caster)
            .unwrap()
            .effects
            .push(crate::game::effects::EffectData {
                kind: 1000,
                flags,
                ..Default::default()
            });
        let mut host = Recorded {
            now,
            clips: [(CONJURE_ANIM, CONJURE_CLIP)].into_iter().collect(),
            ..Recorded::default()
        };
        let mut f = crate::scripting::delivery::functions(&mut world);
        let left = run(state, &mut f, &mut host, caster).0;
        (left, host)
    }

    /// Every run of the conjure asks the disabling flags again (0x007A66DA, before the flag 0 test at 0x007A66F5): an
    /// effect that disables the caster after its conjure began ends it −8; another type's bit does not.
    #[test]
    fn conjure_0x007a66a0_a_caster_disabled_mid_conjure_fails_minus_8() {
        let (left, host) = later_conjure(crate::game::effects::FLAG_DISABLE_SPELLS, 1.0);
        assert!(left.is_none());
        assert!(ended_with(&host, crate::game::combat::ability::DISABLED));
        let (left, host) = later_conjure(crate::game::effects::FLAG_DISABLE_TALENTS, 1.0);
        assert!(left.is_some_and(|s| matches!(s.phase, CastPhase::Conjure { .. })));
        assert!(!ended_with(&host, crate::game::combat::ability::DISABLED));
    }

    /// The conjure goes on (0) while time is left, and is done (1) once fewer than 1 ms are (`RemainingMs < 1`,
    /// 0x007A67A2): at its end the use leaves its conjure.
    #[test]
    fn conjure_0x007a66a0_is_done_when_its_time_is_out() {
        let (left, _) = later_conjure(0, 1.9);
        assert!(left.is_some_and(|s| matches!(s.phase, CastPhase::Conjure { .. })));
        let (left, _) = later_conjure(0, 2.0);
        assert!(left.is_none_or(|s| !matches!(s.phase, CastPhase::Conjure { .. })));
    }

    /// The first run's work is done once (flag 0 set at 0x007A678F, tested at 0x007A66F5): a later run drops no walk,
    /// plays no conjure clip and sets no weapon state again.
    #[test]
    fn conjure_0x007a66a0_a_later_run_starts_nothing_again() {
        let (left, host) = later_conjure(0, 1.0);
        assert!(left.is_some());
        assert!(!host.asked.contains(&"drop_walk"));
        assert!(!host.asked.contains(&"overlay_stance"));
        assert!(host.speeds.is_empty() && !host.played.contains(&CONJURE_ANIM));
    }
}
