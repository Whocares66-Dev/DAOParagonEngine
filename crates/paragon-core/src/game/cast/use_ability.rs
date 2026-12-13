//! One CommandUseAbility carried out (DAOLib dev/ABILITIES.md, read in the exe by lib-agent-2; dev/TURN_BASED.md, "A
//! command's timed phases"), for the hero and the placed creatures alike. Its phases: the checks
//! ([`crate::can_use`](crate::game::items::can_use), the queuing step 0x00743F50); the approach, into melee reach for a
//! Range 0 ability, else to ranges.gda's PrimaryRange; the turn; COMMAND_PENDING on the caster's script
//! ([`crate::game::combat::ability::ability_pending`]); the conjure, ConjureAnim and loops of its loop clip
//! ([`crate::game::combat::ability::conjure_seconds`]); ABILITY_CAST_START on ability_core
//! ([`crate::game::combat::ability::cast_start`]: the scripts take the cost); the cast, CastAnim, whose impact comes at
//! the clip's event; at the impact, for an ability with a projectile, PROJECTILE_LAUNCHED
//! ([`crate::game::combat::ability::projectile_launched`]: the scripts set the cooldown) and a projectile flying to the
//! target's place ([`Launched`]), whose arrival queues ABILITY_CAST_IMPACT; without one, CAST_IMPACT at once. The
//! command completes at the step after the cast ends ([`CastPhase::Done`]), the projectile flying on. An aimed ability
//! (abi_base Flags & 1, a bow talent) is shot as a ranged attack is: Aim, its loop, Fire and Withdraw
//! ([`CastPhase::Aimed`]).
//!
//! The command is its steps on its owner's list ([`crate::game::carry_out::sub_actions`]), each a [`UseAbility`]: the
//! approach, the turn and COMMAND_PENDING the start adds ([`UseAbility::started`], byte 0), then the conjure and the
//! use the pending step adds ([`UseAbility::queued_by_pending`], byte 1). A step's failure is its answer, with which
//! the runner ends the command; a use that did not succeed hands its body back at the command's end
//! ([`Casting::end_on_body`]), one that did as its cast is done.
//!
//! The rule is [`Casting`]'s; what it asks of the caster's body (its clips, its walk, its turn) and of the scene (the
//! level's rays, the walk grid, the clips' files) it asks of its [`UseHost`], which the app answers with Bevy's players
//! and the install; the questions an attack's carrier asks too are [`CarrierHost`]'s.

mod approach;
mod cast_step;
mod conjure;
mod impact;

use super::Impacts;
use crate::game::approach::Approach;
use crate::game::carrier::CarrierHost;
use crate::game::carry_out::sub_actions::{Answer, Entry, SubAction};
use crate::game::commands::{ATTACK, SUBACTION_CAST, SUBACTION_CONJURE, SUBACTION_PENDING};
use crate::math::Vec3;
use crate::world::World;
use crate::world::objects::scene;
pub use conjure::{FailedUse, take_failed_uses};
pub use impact::{Launched, LoadedShot};

/// The depletable a use's cost is taken from, for the trace: property 8, mana or stamina.
const PROPERTY_MANA_STAMINA: i32 = 8;

/// A cast row a creature has no clip loaded for, timed from its own trees' clip: the command's seconds, the clip's
/// events 7, 9 and 10, and each event 7's time and text in clip order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OwnCast {
    pub command: f32,
    pub events: [Option<f32>; 3],
    pub impacts: Vec<(f32, String)>,
}

/// What a use asks of its host beside what every carrier asks ([`CarrierHost`]): the caster's body as the sub-action
/// handler drives it (the creature's animation object and movement controller) and the clips' files.
pub trait UseHost: CarrierHost {
    /// Whether the creature has a body that plays clips (the hero's use is timed without them).
    fn plays_clips(&self) -> bool;
    /// The row's clip played once now at `speed`, faded in as a step's own play ([`crate::game::carrier::Blend::Usual`]): a sub-action 37
    /// whose float 3 is set (the Aim of `QueueAimFireIfSeen` 0x007A4DD0, applied by `PlayAnimation` 0x007A4390).
    fn play_at_speed(&mut self, row: i32, speed: f32);
    /// The row's clip played once when the main clip is done (the animation set's Done, 0x00696C50).
    fn then_once(&mut self, row: i32);
    /// Stopped where it is, its pause playing.
    fn stand(&mut self);
    /// The walk dropped where it stands (the conjure's first run with a ConjureAnim).
    fn drop_walk(&mut self);
    /// The body handed back at the use's end: with `until` (a time and a row) that end clip handing to the pause when
    /// it is done; else, for a use whose sub-actions are `finished`, its cast clip left to play out where one still
    /// plays; else the pause now.
    fn hand_back(&mut self, finished: bool, until: Option<(f32, i32)>);
    /// A cast row the creature has no clip loaded for, timed from the files of its own trees; none where its trees have
    /// no clip of their own for the row.
    fn own_cast_timing(&self, world: &World, object: u32, row: i32) -> Option<OwnCast>;
    /// How long a cast row's sub-action 37 lasts: [`super::cast_command_seconds`] of the row's step length over the
    /// creature's own trees. The exe always has that length (`CCCreature::AnimationStepLength` 0x006957A0, called from
    /// `PlayAnimation` 0x007A4390): 0 for a creature with no model (the test at 0x006957A6), so the host always
    /// answers.
    fn cast_command_seconds(&self, world: &World, object: u32, row: i32) -> f32;
    /// `CCCreature::AnimationLength` (0x00694E50) of a row on the creature, in seconds:
    /// [`crate::animation::animation_length`] over its own nodes. The exe always has that length, 0 for a creature with
    /// no model (the test at 0x00694E56), so the host always answers.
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
    /// The use's sub-actions' vector 0 (`UseAbilityStart` 0x00743F50, its `SetVector(0)` on sub-action 50's data): the
    /// target's position when the command began, else the command's point. COMMAND_PENDING's location and the aim's
    /// point when the target is gone (`UseAbilityPending` 0x007A83F0: `GetVector(0)` at 0x007A846E, pushed at
    /// 0x007A8768).
    pub vector: Vec3,
    /// The item an item ability is used from (the command's object 1, or found by its string's tag), else
    /// OBJECT_INVALID.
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
    /// Whether the use approaches and turns, as its start read the caster's own flags
    /// ([`crate::game::combat::ability::use_moves`]).
    pub moves: crate::game::combat::ability::UseMoves,
    /// The conjure's seconds as the start computed them ([`crate::game::combat::ability::conjure_seconds`]), and the id
    /// of its held visual effect, 0 for none (the use's int 3,
    /// [`crate::game::effects::engine_adds::add_conjure_effect`]).
    pub conjure: f32,
    pub conjure_effect: i32,
    /// The conjure clip's speed, the step's float 0 ([`crate::game::combat::ability::conjure_speed`]):
    /// `CSSubActionHandler::Conjure` 0x007A66A0 plays its ConjureAnim at it (the creature's slot +0xB0, 0x007A676C).
    pub conjure_speed: f32,
    /// The stance the use asks ([`crate::game::combat::ability::ability_stance`]), and whether its approach has yet had
    /// to move, the first run that must walk being the one that draws or sheathes over the legs
    /// (`CSSubActionHandler::ApproachRanged` 0x007AA200, past its within-band return).
    pub stance: Option<bool>,
    pub walked_off: bool,
    /// The turn to face the target (sub-action 39, 0x007A51F0) has begun: the arrival is not asked again.
    pub turning: bool,
    /// The approach's and the turn's sub-actions have had their first step (their `begin` on the progress record is
    /// once).
    pub approach_begun: bool,
    pub turn_begun: bool,
    /// The pending step saw its target and the ability's rules column 0xD97C90C5 has bit 0 (abi_base `Flags` & 1): it
    /// queued the aim steps (`QueueAimFireIfSeen`, 0x007A4DD0, called at 0x007A876F), which [`CastPhase::Aimed`] plays.
    pub aim_fire: bool,
    /// The walk into range, the same as an attack's; its timeout is the command's float 5 ([`crate::game::approach::approach_timeout`]).
    pub approach: Approach,
    pub phase: CastPhase,
    /// When the clip's "Projectile Load" (event 9) makes the projectile, for a use that flies one:
    /// `CCCreature::OnAnimEventProjectileLoad` (0x006B6F60, CALL 0x0069EBF0 at 0x006B729A) hands the caster's cast
    /// record to it and resets the caster's, at the load, not the launch.
    pub load: Option<f32>,
    /// The cast record the load handed to the projectile: the launch's event reads its ability and vector
    /// (`RaiseProjectileLaunched` 0x006AFA40), and the impact the launch makes carries its resistance.
    pub loaded: Option<crate::game::combat::CastRecord>,
    /// The target, point and hook the load made the projectile with ([`LoadedShot`]): none before the load.
    pub shot: Option<LoadedShot>,
    /// The creature's seconds out of the scene ([`crate::world::objects::scene::away`]) the phase's animation times
    /// have been put back for.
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
    /// The use's own draw or sheathe before its cast clip (`CSSubActionHandler::UseAbility` 0x007A7440 puts sub-action
    /// 48 at the front of the list and 37 at the back: `CCObject::LinkSubAction` 0x0073CF20), until when.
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
    /// playing Aim 249, the aim 6 and 37 playing Fire 243 before the use; DAOLib dev/ABILITIES.md): when the aim's
    /// loop, Fire and Withdraw begin (each none once begun, or where the creature has no clip), when it strikes, and
    /// when it ends.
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
    /// starting at 1: after a 1 it walks the list again from its head (0x0073CC84), so sub-actions finishing together
    /// all run in one call, and a 0 stops it with the frame's time spent (0x0073CC9D). Its 1 does not itself end
    /// anything: `CCObject::StepCommands` (0x0073D320) ends a current command with no sub-actions left (+0x14 == 0)
    /// through `ClearCurrentCommand(1, 1, 1, 0)` at the head of its next run. The events queued meanwhile run first:
    /// the world pass runs `AIMaster::Update` (0x0064AF00, `AIMaster::UpdateState` 0x0064AE30) before the objects'
    /// updates, and an impact queued with no delay (`AIMaster::AddEventDeltaTime` 0x0064ACE0 -> `AddEventNow`
    /// 0x0064A630, a list insert; DAOLib 5996ac5 dev/COMBAT.md:35) is delivered at that drain. So a CastAnim 0 use's
    /// impact (sub-action 8, 0x007A7440; dev/ABILITIES.md) runs while the use is still current, and an ExecuteEffect
    /// its script queues (Overwhelm's grab) clears it (-2) before it can end. The world holds the command as finished
    /// (`World::complete`, `World::finished`), and its step's head ends it
    /// ([`crate::scripting::events::end_finished_command`], at its turn in the world pass after the frame's drain), as
    /// every command's end is; the use waits here for that end, with the cast-end clip still to hand back to the pause
    /// (`keep`, a time and the clip's row). The creature's next step is its next turn in the world pass: the AIMaster's
    /// time slice (DAOLib dev/TURN_BASED.md:209, per-AI-level budgets; [`crate::ai::ai_slice`], `World_Update`
    /// 0x0064B010) can leave a creature un-updated for a frame, and the world pass runs each creature's step only at
    /// the turn the slice gives it. The finished sub-action is taken off the list by
    /// `CurrentActionQueue::RemoveSubAction` (0x00745240, the call at 0x0073CC65: every node of the command id off the
    /// list at +0xC) and its record let go by `SubActionPool::Release` (0x0073C810, the call at 0x0073CC7A), both in
    /// `RunCurrentCommand` (0x0073CB60) right after the handler's answer when that is not 0 (or the command was cleared
    /// meanwhile, -2); a 1 then goes on to the next sub-action.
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

/// A use's step on its owner's list: which one, and the use's state as the step before it left it (each step hands its
/// state on to the ones behind it when it runs: [`crate::game::carry_out::sub_actions::SubActionList::hand_on_use`]).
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

    /// The steps `Commands::UseAbilityStart` (0x00743F50) adds for a use begun, each with byte 0: the approach where
    /// the use moves, the turn where it turns ([`crate::game::combat::ability::use_moves`]), and the pending step, none
    /// for a row with an unreadable conjure column (`AbilityRow::conjure_unread`, 0x00744576, 0x00744596, 0x007445B6):
    /// the approach and the turn are then all there is, and the command ends with success after them.
    pub fn started(casting: Casting) -> Vec<Entry> {
        let count = usize::from(casting.moves.approach)
            + usize::from(casting.moves.turn)
            + usize::from(!casting.row.conjure_unread);
        let mut steps = Vec::with_capacity(count);
        let entry = |step| Entry::giving_way(SubAction::Use(Box::new(Self { step, casting })));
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
    pub(crate) fn queued_by_pending(casting: Casting) -> [Entry; 2] {
        let entry = |step| Entry::new(SubAction::Use(Box::new(Self { step, casting })), true);
        [entry(UseStep::Conjure), entry(UseStep::Cast)]
    }
}

/// A depletable's current value as the scripts left it, for the trace: none for a creature whose properties nothing has
/// written.
pub fn current_of(world: &World, object: u32, property: i32) -> Option<f32> {
    let properties = world.properties(object)?;
    (!properties.is_empty()).then(|| properties.current(property))
}

impl CastPhase {
    /// The phase with its animation's event times `lost` seconds later (the aim's wait and the phases' ends are
    /// sub-actions').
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

    /// The use fails with a status (a sub-action's answer other than 0 or 1): the trace told; the runner ends the
    /// command with the answer (StepCommands 0x0073D3C3-0x0073D436), whose shared end lets go of its melee place
    /// ([`crate::game::combat::melee_ring::release_melee_ring_claim`]), and the use's end on the body is the command's
    /// end's ([`Casting::end_on_body`]). The end handler's clearing of a party member's target (0x00746D32) is the
    /// world's, at every end of a use (`World::command_completed`).
    fn end(&self, host: &mut dyn UseHost, object: u32, status: i32) -> Answer {
        let now = host.now();
        host.say(format!(
            "{now:.2} s: object {object} ends ability {}: {status}",
            self.ability
        ));
        Answer::Failed(status)
    }

    /// The end of a use that did not succeed on its body (`Commands::UseAbilityEnd` 0x00746BA0, run by the command's
    /// end whatever ended it): its body handed on: to `after`, a command that has taken over and plays its own clips
    /// (an attack's walk or swing, an ExecuteEffect's pose), with only its path dropped; else back to the host, its
    /// pause played ([`UseHost::hand_back`]).
    pub fn end_on_body(host: &mut dyn UseHost, after: Option<i32>) {
        if after.is_some_and(|k| k == ATTACK || k == crate::game::commands::EXECUTE_EFFECT) {
            host.drop_path();
            return;
        }
        host.hand_back(false, None);
    }

    /// What every run of the conjure and the cast does first: the clip's events (a cast's impact, its projectile's load
    /// and launch, the clips that follow it) are the animation's, which does not run while the creature is out of the
    /// scene; and the clip's "Projectile Load" (0x006B6F60) before the launch hands the cast record to the projectile,
    /// the caster's reset.
    fn each_run(&mut self, world: &mut World, host: &dyn UseHost, object: u32) {
        let now = host.now();
        // A CastAnim 0 use's impact is not one (sub-action 8 queues it itself, 0x007A7440) and is scheduled in the step
        // that raises it.
        self.wait_for_scene(scene::away(world, object));
        self.load_projectile(world, object, now);
    }
}
