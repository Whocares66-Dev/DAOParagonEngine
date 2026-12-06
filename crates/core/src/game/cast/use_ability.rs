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

use super::{
    CAST_SECONDS, Impacts, PROJECTILE_HEIGHT, cast_end_row, cast_impacts, conjure_loop_from, plan_aimed,
    sub_action_begin, sub_action_end, sub_action_pending_done,
};
use crate::ai::ai_slice::MS_PER_SECOND;
use crate::ai::movement;
use crate::game::Game;
use crate::game::approach::{Approach, Ranged, approach_timeout};
use crate::game::carrier::{Blend, CarrierHost, turn_to_face};
use crate::game::carry_out::sub_actions::{Answer, Entry, SubAction};
use crate::game::combat::attack::line_of_sight;
use crate::game::combat::attack::turn_toward;
use crate::game::combat::melee_ring;
use crate::game::commands::{
    ATTACK, CommandData, SUBACTION_ANIMATION, SUBACTION_CAST, SUBACTION_CONJURE, SUBACTION_PENDING, SUCCESSFUL,
    USE_ABILITY,
};
use crate::game::effects::animation;
use crate::game::effects::engine_adds;
use crate::game::items;
use crate::game::performing::CASTS;
use crate::game::swing;
use crate::game::swing::{AIM, AIM_LOOP, FIRE, NO_SPACE, WITHDRAW};
use crate::math::Vec3;
use crate::scripting::delivery::through_functions;
use crate::world::World;
use crate::world::game::Data;
use crate::world::objects::scene;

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
    /// The row's clip played once now at `speed`, faded in as a step's own play ([`Blend::Usual`]): a sub-action 37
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
    /// The walk into range, the same as an attack's; its timeout is the command's float 5 ([`approach_timeout`]).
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

/// What the load (`CCCreature::OnAnimEventProjectileLoad` 0x006B6F60, type 0x19) makes an ability's projectile with:
/// its target and point ([`crate::game::effects::projectiles::load_target`]: the command's object 0, none where that
/// object is not active, the point then where it stands), and the hook of its target its start picks
/// ([`crate::game::combat::projectile_manager::start_hook`], 0x00679B10): the projectile's attack record is the
/// constructor's, result 0, so a projectile with a target draws one of the ten hooks by `rand() % 10`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoadedShot {
    pub target: u32,
    pub point: Vec3,
    pub hook: u32,
}

/// The result an ability's projectile's attack record has (the constructor's {0, -1, -1}, 0x00697254: the load moves
/// only the cast record into it, 0x006B724E), which its start picks the hook by.
const ABILITY_PROJECTILE_RESULT: i32 = 0;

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
        let mut steps = Vec::new();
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

/// A projectile a use launched (the engine's object made by the creature's slot 61, `0x006B6F60`): what its making
/// needs ([`launch_ability_projectile`](crate::game::effects::projectiles::launch_ability_projectile)) and its launch's
/// sound.
#[derive(Clone, Debug)]
pub struct Launched {
    pub caster: u32,
    pub ability: i32,
    /// The item of an item ability (a grenade): carried to the impact.
    pub item: u32,
    /// The caster's cast record as the launch took it ([`crate::game::combat::ability::launch_record`], 0x006B6F60; the
    /// projectile's +0x488), the reset record where none was handed on: its arrival's impact reads it
    /// ([`crate::game::combat::ability::queue_ability_cast_impact`]).
    pub record: crate::game::combat::CastRecord,
    /// Its prj_base row.
    pub row: i32,
    /// The caster's hook it is held at (abi_base's Crust_ID; 0 the node Prop01).
    pub crust: i32,
    /// Where it flies from: where the caster held it.
    pub start: Vec3,
    pub target: u32,
    /// The target's crust hook it aims at (+0x4A8): the one its start picked ([`LoadedShot`]), 1 once a read of its
    /// destination found the target's model without it ([`super::get_destination`], 0x007E6F4A).
    pub hook: u32,
    pub from: Vec3,
    pub to: Vec3,
    pub flight: crate::game::combat::ability::Flight,
    pub launched: f32,
    /// The arrival as predicted at the launch (`Flight::seconds_to`, a 60 Hz prediction): for the launch sound's
    /// length; the arrival itself is the projectile's flight's.
    pub arrives: f32,
}

/// A depletable's current value as the scripts left it, for the trace: none for a creature whose properties nothing has
/// written.
pub fn current_of(world: &World, object: u32, property: i32) -> Option<f32> {
    let properties = world.properties(object)?;
    (!properties.is_empty()).then(|| properties.current(property))
}

/// A use that ended other than in success (`Commands::UseAbilityEnd` 0x00746BA0, past its status test at 0x00746BE6):
/// the creature and the ability (the command's int 0), told ([`World::tell`]) for [`take_failed_uses`], which takes the
/// ability's conjure visual off the creature (`RemoveMatchingEffects` by the ability and its `ConjureVFX`, 0x00746C29):
/// the world cannot name the visual without the ability's row. A use that ends in success keeps it to the end of its
/// own time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::message::Message)]
pub struct FailedUse {
    pub creature: u32,
    pub ability: i32,
}

/// The conjure effects of the uses that ended other than in success ([`FailedUse`], taken in the order told): the
/// ability's `ConjureVFX` (`CRules::GetInt` with the column hash 0x2B6BDC9F) taken off the creature where it names one
/// (0x00746C29), each going to its cessation at once. A use that ends in success keeps its effect until the effect's
/// own time is out ([`crate::game::effects::engine_adds::add_conjure_effect`]'s duration).
pub fn take_failed_uses(game: &mut Game<'_>) {
    for FailedUse {
        creature: object,
        ability,
    } in game.world.take_told::<FailedUse>()
    {
        let row = crate::game::combat::ability::AbilityRow::read(game.tables(), ability).map_or(0, |r| r.conjure_vfx);
        if row != 0 {
            engine_adds::remove_visual_effects(game, object, row, ability);
        }
    }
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

    /// The use begun: the checks, then its state; or the command ended at once.
    pub fn begin(game: &mut Game<'_>, host: &mut dyn UseHost, object: u32, command: &CommandData) -> Option<Self> {
        let now = host.now();
        let ability = command.ints.first().copied().unwrap_or(0);
        // An object 0 no object answers is a use on the ground at the command's vector 0 (`use_target`).
        let target = crate::game::combat::ability::use_target(
            game.world,
            command
                .objects
                .first()
                .copied()
                .unwrap_or(crate::scripting::value::OBJECT_INVALID),
        );
        let point = command.location.map_or(Vec3::ZERO, |l| l.position);
        // The item an item ability is used from: the command's object 1, else found by its string 0's tag
        // (CommandUseAbility's sAbilitySourceItemTag; the UseAbility step, 0x00743F50).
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
            let (mut row, item) = crate::game::combat::ability::check_use_why(game, object, ability, &tag, given)?;
            // An archer's shot (Flags bit 0) flies the weapon's projectile, any other its own (0x006B71B8).
            row.projectile = crate::game::combat::attack::reach::ability_projectile(game, object, &row);
            // The engine's target test (0x00742E00), for every use (0x00744191-0x007441D4): a neutral target is no
            // hostile ability's, and no target only a ground ability's; the command ends at once with no mana spent.
            if !crate::game::combat::ability::target_valid(game.world, object, target, row.target_type) {
                return Err((-1, "the target is not valid for the ability's target type".to_owned()));
            }
            let reach = if target == object {
                None
            } else if row.range == 0 && game.world.get(target).is_some() {
                Some(crate::game::combat::attack::reach::reach(
                    game.world,
                    game.tables(),
                    object,
                    target,
                ))
            } else if row.range == 0 && target == crate::scripting::value::OBJECT_INVALID && command.location.is_some()
            {
                // A Range 0 use at a ground point: sub-action 14 with floats 0 and 1 left 0, so it walks to within 0.05
                // m of the point (0x00743F50, 0x007A99B0; DAOLib dev/ABILITIES.md, "The ground target" [C]).
                Some(0.0)
            } else {
                Some(
                    row.reach(game.tables())
                        .unwrap_or(crate::game::combat::ability::MAX_RANGE),
                )
            };
            let tables = game.tables();
            let (loops, loop_anim, flight, stance) = (
                row.conjure_loops(tables),
                row.conjure_loop_anim(tables),
                crate::game::combat::ability::Flight::read(tables, row.projectile),
                crate::game::combat::ability::ability_stance(game.world, tables, object, ability),
            );
            // The conjure's loop clip counts only where it loops on the caster (`IsAnimationLooping`, 0x0074462A).
            let looping = loop_anim.is_some_and(|r| animation::animation_loops(game.world, Some(tables), object, r));
            let moves = crate::game::combat::ability::use_moves(game.world, game.tables(), object, target);
            Ok((row, item, reach, loops, loop_anim, flight, stance, looping, moves))
        })();
        let (row, item, reach, loops, loop_anim, flight, stance, looping, moves) = match checked {
            Ok(c) => c,
            Err((status, why)) => {
                // A refusal queues no sub-action (`Commands::UseAbilityStart` 0x00743F50), and a command with none ends
                // in success at the next step (`CCObject::StepCommands` 0x0073D320). Eluvian: Deadly Strike ordered at
                // a neutral creature ended `success` one frame after it began.
                let tables = game.tables();
                game.world.complete(tables, object, SUCCESSFUL);
                // Why: the checks' own reason, else the target's validity for the ability's TargetType.
                host.say(format!(
                    "{now:.2} s: object {object} may not use ability {ability}: {status} ({why})"
                ));
                return None;
            }
        };
        // The step's checks passed: it writes the target at the creature's combat data +4 (0x00744204), before the
        // approach.
        let chosen = Some(target).filter(|&t| game.world.get(t).is_some());
        if let Some(o) = game.world.creature_mut(object) {
            o.combat.ability_target_chosen(object, chosen);
        }
        let melee = target != object && row.range == 0 && game.world.get(target).is_some();
        // The conjure's length, its clip's speed and its visual effect, all made by the builder before the approach
        // (`Commands::UseAbilityStart` 0x00743F50: 0x007445D6..0x0074479A): the start clip's length, the loop clip's
        // where it loops, `loops` of it, or the command's time. Each clip is measured by `CCCreature::AnimationLength`
        // (0x00694E50, called at 0x007445F8 and 0x0074460B).
        let start = host.animation_length(game.world, object, row.conjure_anim);
        let looped = loop_anim
            .filter(|_| looping)
            .map(|r| host.animation_length(game.world, object, r));
        let command_time = command.floats.first().copied().unwrap_or(-1.0);
        let (conjure, effect, conjure_speed) = if row.conjure_anim > 0 {
            let seconds = crate::game::combat::ability::conjure_seconds(start, looped, loops, command_time);
            let speed = crate::game::combat::ability::conjure_speed(start, looped, seconds);
            let ms = crate::game::combat::ability::conjure_effect_ms(seconds, speed);
            let effect = engine_adds::add_conjure_effect(game, object, row.conjure_vfx, ability, ms);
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
            vector: game
                .world
                .object(target)
                .and(game.world.place(target))
                .map_or(point, |o| o.position),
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
            shot: None,
            away: scene::away(game.world, object),
        })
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

    /// Every sub-action of the use done (the last, 8 or 37, has answered 1): the command stays current, finished, and
    /// ends in success at the creature's next step unless something clears it first (`World::complete`;
    /// [`CastPhase::Done`]); its body handed back now (its melee place is let go at the command's end), with `keep` the
    /// cast-end clip still to hand to the pause ([`UseHost::hand_back`]).
    fn finish(
        &mut self,
        world: &mut World,
        tables: &dyn Data,
        host: &mut dyn UseHost,
        object: u32,
        keep: Option<(f32, i32)>,
    ) {
        let current = world.orders(object).and_then(|o| o.current.as_ref()).map(|c| c.id);
        if current == Some(self.command) {
            world.complete(tables, object, SUCCESSFUL);
        }
        self.phase = CastPhase::Done { keep };
        host.hand_back(true, keep);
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

    /// Where the use is aimed: the target's place, else the ground point; none for a target gone or dead, unless the
    /// builder let its approach go to a dead one ([`crate::game::combat::ability::AbilityRow::approach_allows_dead`],
    /// the approach's flag 13: a use on a body, as a revival's).
    fn aim(&self, world: &World) -> Option<Vec3> {
        if self.target == crate::scripting::value::OBJECT_INVALID {
            return Some(self.point);
        }
        world
            .place(self.target)
            .filter(|_| self.row.approach_allows_dead() || !world.creature_dead(self.target))
            .map(|o| o.position)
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
        if self.load.is_some_and(|at| now >= at) {
            self.load = None;
            // The record copied to the projectile and the caster's reset (CALL 0x006B72A2, CALL 0x006B72B0).
            self.loaded = Some(crate::game::combat::ability::launch_record(world, object));
            // The projectile's target and point as the load reads the command (0x006B7140..0x006B7180), and its start's
            // hook (`AddProjectile` 0x00679EA0 at 0x006B7311, whose synchronous path runs `StartProjectile`
            // 0x00679B10).
            let (target, point) = crate::game::effects::projectiles::load_target(world, self.target, self.point);
            let hook = crate::game::combat::projectile_manager::start_hook(target, ABILITY_PROJECTILE_RESULT, || {
                world.random_mut().crt_rand()
            });
            self.shot = Some(LoadedShot { target, point, hook });
            // The look-at's loaded set from 0x006B72DD, until the launch clears it (`RaiseProjectileLaunched`
            // 0x006AFA40).
            if let Some(o) = world.loaded_shots_mut(object) {
                o.load_look_at(); // the stores at 0x006B72DD of 0x006B6F60
            }
        }
    }

    /// One run of the use's approach (sub-action 4 for a melee use, 15 for another object, 14 for a point:
    /// `UseAbilityStart` 0x00743F50): -7 for a target gone (or dead, unless the row lets its approach go to a dead
    /// one); a melee use walks to its place on the target's melee ring, as an attack does (-5 where the ring has no
    /// room); any other to within its reach. Done at the arrival, the caster stopped where it stands.
    pub fn approach_run(&mut self, game: &mut Game<'_>, host: &mut dyn UseHost, object: u32) -> Answer {
        let target = self.target;
        let Some(there) = self.aim(game.world) else {
            return self.end(host, object, crate::game::combat::attack::TARGET_DESTROYED);
        };
        // `ApproachTargetValid` (0x007A59C0), which the approaches to an object (sub-actions 4 and 15) open with on
        // every run: a target in another area than the caster's, or the caster itself, is -7 too. The approach to a
        // point (14) has no target to test.
        if target != crate::scripting::value::OBJECT_INVALID
            && crate::game::approach::elsewhere_or_itself(game.world, object, target)
        {
            return self.end(host, object, crate::game::combat::attack::TARGET_DESTROYED);
        }
        self.seen = there;
        // The approach's sub-action takes its first step (`CSSubActionHandler::Execute` 0x007A7300 begins every
        // sub-action's progress).
        if !self.approach_begun {
            self.approach_begun = true;
            let kind = crate::game::combat::ability::approach_kind(
                self.row.range,
                self.target == crate::scripting::value::OBJECT_INVALID,
            );
            sub_action_begin(game.world, object, kind, 0);
        }
        let here = host.here();
        let stop_left = host.stop_left(game.world, object);
        let (arrived, goal) = if self.melee {
            let Some(place) = melee_ring::melee_place(game.world, game.tables(), object, target) else {
                return self.end(host, object, NO_SPACE);
            };
            let arrived = melee_ring::on_place(here.xy(), place)
                || (!self.approach.begun
                    && melee_ring::in_melee_reach(game.world, game.tables(), object, target, place));
            (arrived, place)
        } else if let Some(reach) = self.reach {
            // The same sub-action 15 as an attack's (0x007AA200, flag 7 for a projectile: DAOLib dev/ABILITIES.md; the
            // band and its cut, dev/TURN_BASED.md:194): within the band of the target's place stored at the first run,
            // and with a line of sight too, else float 2 is cut a metre a run; given up (-6, no line of sight) where a
            // cut would reach both spaces.
            let ray = line_of_sight::attack_sight_ray(game, object, self.target);
            // The sight is asked by the approach's flag 7, the row's own Projectile (0x00744387), not by what the use
            // flies.
            let sees = !self.row.approach_sight
                || self.target == crate::scripting::value::OBJECT_INVALID
                || host.shot_sight(ray, self.target);
            let spaces =
                crate::game::combat::attack::reach::ranged_spaces(game.world, game.tables(), object, self.target);
            // The least distance of an ability's approach is 0, so float 2 starts as the range. An approach that gives
            // up for want of a sight is an arrival too (sub-action 15 with flags 7 into the move update; DAOLib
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
            let arrived = self.approach.ranged_over(run, || {
                through_functions(game, |f| host.ranged_goal(f, object, here.xy(), there, reach, 0.0))
            });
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
                host.overlay_stance(game.world, object, drawn);
            }
        }
        // The ability's approach (sub-action 4, 15 or 14: 0x00743F50) runs the move update 0x007A9130 as an attack's
        // does, with each approach's flag 1 set, so it runs on a long path (#277). A melee use's approach is
        // `ApproachMelee` (sub-action 4), its look-ahead only toward a creature.
        let look_ahead = self.melee
            && game
                .world
                .get(target)
                .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature);
        match host.walk(game, &mut self.approach, object, goal, look_ahead, stop_left, true) {
            Some(status) => self.end(host, object, status),
            None => Answer::GoingOn,
        }
    }

    /// One run of the use's turn (sub-action 39 for an object target, 40 for a point: `CSSubActionHandler::TurnToward`
    /// 0x007A51F0, [`turn_to_face`], as the attack's turn): within a degree nothing to do; else `SetDesiredFacing`
    /// gives the movement controller its state 4 (out of the first 30 degrees its turn clip, 59 or 61, at 120 degrees a
    /// second, 240 with the combat flag, else the fast turn), and the step goes on while the angle before the step is
    /// over a degree; -8 with the effects' bit 2 (0x007A5301). Vanilla's Heal on Wynne facing away takes 85 ms + 4.2 ms
    /// a degree longer than facing the target (Eluvian: 269 ms at 55 degrees, 473 at 117, 635 at 160, 703 at 180). The
    /// goal: a point's own (TurnToPoint, 0x007A6AF0); an object's (TurnToObject, 0x007A69E0, `turn_goal`) its position
    /// for an owner with a ranged weapon, else its strike point as seen from the owner, none failing -1.
    pub fn turn_run(&mut self, game: &mut Game<'_>, host: &mut dyn UseHost, object: u32) -> Answer {
        let Some(there) = self.aim(game.world) else {
            return self.end(host, object, crate::game::combat::attack::TARGET_DESTROYED);
        };
        let ground = self.target == crate::scripting::value::OBJECT_INVALID;
        if !self.turn_begun {
            self.turn_begun = true;
            sub_action_begin(game.world, object, crate::game::combat::ability::turn_kind(ground), 0);
        }
        let goal = if ground {
            there
        } else {
            match turn_toward::turn_goal(game, object, self.target) {
                Some(goal) => goal,
                None => return self.end(host, object, crate::game::combat::attack::FAILED),
            }
        };
        // TurnToObject makes its way unit (0x007A6AB5,
        // [`crate::game::combat::attack::turn_toward::turn_to_object_way`]), TurnToPoint its own (0x007A6B64,
        // [`crate::game::combat::attack::turn_toward::turn_to_point_way`]).
        let way = if ground {
            turn_toward::turn_to_point_way(goal, host.here())
        } else {
            turn_toward::turn_to_object_way(goal, host.here())
        };
        match through_functions(game, |f| turn_to_face(f, host, object, way, &mut self.turning)) {
            crate::game::combat::attack::turn_toward::TurnRun::Disabled => {
                self.end(host, object, crate::game::combat::attack::turn_toward::TURN_DISABLED)
            }
            crate::game::combat::attack::turn_toward::TurnRun::Turning => Answer::GoingOn,
            crate::game::combat::attack::turn_toward::TurnRun::Done => Answer::Done,
        }
    }

    /// The use's pending step (sub-action 50, `CSSubActionHandler::UseAbilityPending` 0x007A83F0), its one run:
    /// COMMAND_PENDING on the caster's script, a refusal failing with its answer; allowed, the progress record cleared
    /// and the aim steps asked where the row's rules column 0xD97C90C5 has bit 0 and the target is seen
    /// (`QueueAimFireIfSeen` 0x007A4DD0, called at 0x007A876F). Done: the start's caller puts the conjure and the use
    /// behind it ([`UseAbility::queued_by_pending`]).
    pub(crate) fn pending_run(&mut self, game: &mut Game<'_>, host: &mut dyn UseHost, object: u32) -> Answer {
        let now = host.now();
        let (ability, target) = (self.ability, self.target);
        if self.aim(game.world).is_none() {
            return self.end(host, object, crate::game::combat::attack::TARGET_DESTROYED);
        }
        let mana = current_of(game.world, object, PROPERTY_MANA_STAMINA);
        // Sub-action 50's first step begins its progress before the handler runs (`Execute` 0x007A7300), refused or
        // not.
        sub_action_begin(game.world, object, SUBACTION_PENDING, 0);
        let pending =
            crate::game::combat::ability::ability_pending(game, object, ability, target, self.item, self.vector);
        if let Err(status) = pending {
            host.say(format!(
                "{now:.2} s: object {object}: COMMAND_PENDING refuses ability {ability}"
            ));
            return self.end(host, object, status);
        }
        host.say(format!(
            "{now:.2} s: object {object}: COMMAND_PENDING allows ability {ability} (mana {mana:?})"
        ));
        // `UseAbilityPending` (0x007A83F0) clears the creature's progress record once it has queued the conjure and the
        // use.
        sub_action_pending_done(game.world, object);
        // The use's step 8 carries flag 1 = !(column & 1): no instant impact for an aimed ability. With the bit set and
        // the target seen the aim steps are queued (the column test at 0x007A8752, `QueueAimFireIfSeen` at 0x007A876F).
        self.aim_fire = self.row.flags & 1 != 0
            && crate::game::combat::ability::queue_aim_fire_if_seen(game, object, self.target, self.vector);
        Answer::Done
    }

    /// One run of the conjure (sub-action 7, `CSSubActionHandler::Conjure` 0x007A66A0). Its first
    /// (`conjure_first_run`): -8 for a disabling effect; with a ConjureAnim its held visual effect started, the
    /// caster's walk dropped, the ConjureAnim played at the step's speed for a conjure of some time and the conjure's
    /// own draw or sheathe over it; a conjure of no time is done at once (int 5 of 0, 0x007A6709). Its later ones ask
    /// the disabling flags again (0x007A66DA), hand the conjure's start clip to its loop clip at its time, store the
    /// step's progress and are done once its time is out. The step's length, milliseconds, is written for a save
    /// (`SubAction` +0x14).
    pub(crate) fn conjure_run(
        &mut self,
        world: &mut World,
        tables: &dyn Data,
        host: &mut dyn UseHost,
        object: u32,
        length_ms: &mut i32,
    ) -> Answer {
        let now = host.now();
        self.each_run(world, host, object);
        let CastPhase::Conjure { from, until, loop_from } = self.phase else {
            return self.conjure_first_run(world, tables, host, object, length_ms);
        };
        // Every run of the conjure asks the disabling flags again (0x007A66DA).
        if crate::game::combat::ability::conjure_disabled(world, tables, object, self.row.ability_type) {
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
        // The conjure's step stores its progress (`CSSubActionHandler::Execute` 0x007A7300 -> `StoreProgress`): its
        // time over its length going on, full when it answers done.
        let length = ((until - from) * MS_PER_SECOND).round() as i32;
        // The elapsed ms, never past the length: the record's +0xC (`SubAction::Read` 0x00744FC0).
        let spent = (((now - from) * MS_PER_SECOND).round() as i32).min(length);
        let result = i32::from(now >= until);
        sub_action_end(world, object, SUBACTION_CONJURE, spent, length, result);
        if now < until {
            return Answer::GoingOn;
        }
        Answer::Done
    }

    /// The conjure's first run ([`Self::conjure_run`]).
    fn conjure_first_run(
        &mut self,
        world: &mut World,
        tables: &dyn Data,
        host: &mut dyn UseHost,
        object: u32,
        length_ms: &mut i32,
    ) -> Answer {
        let now = host.now();
        let ability = self.ability;
        let (ability_type, conjure_anim, effect) = (self.row.ability_type, self.row.conjure_anim, self.conjure_effect);
        let first =
            crate::game::combat::ability::conjure_first_run(world, tables, object, ability_type, conjure_anim, effect);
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
            // The ConjureAnim at the step's float 0, its speed, for a conjure of some time (int 4 above 0, 0x007A673B;
            // the float at 0x007A6742, the call at 0x007A676C).
            if seconds > 0.0 && start.is_some() {
                host.play_at_speed(self.row.conjure_anim, self.conjure_speed);
            }
            // Then the conjure's own draw or sheathe over its clip, also with no clip for a conjure time of 0
            // (`SetWeaponState(creature, int 6, 1)`, 0x007A6780).
            if let Some(drawn) = self.stance {
                host.overlay_stance(world, object, drawn);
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
        sub_action_begin(world, object, SUBACTION_CONJURE, 0);
        sub_action_end(world, object, SUBACTION_CONJURE, 0, length, 0);
        self.phase = CastPhase::Conjure {
            from: now,
            until: now + seconds,
            loop_from,
        };
        Answer::GoingOn
    }

    /// One run of the use (sub-action 8, `CSSubActionHandler::UseAbility` 0x007A7440): its first, ABILITY_CAST_START
    /// and the cast clip ([`Self::cast`]); its later ones the stance's wait, the cast's impacts and end, or an aimed
    /// ability's shot. The projectile launched in the run, where one is.
    pub fn cast_run(&mut self, game: &mut Game<'_>, host: &mut dyn UseHost, object: u32) -> (Answer, Option<Launched>) {
        self.each_run(game.world, host, object);
        match self.phase {
            CastPhase::Stance { .. } | CastPhase::Cast { .. } | CastPhase::Aimed { .. } | CastPhase::Done { .. } => {
                self.cast_phase(game, host, object)
            }
            CastPhase::Approach | CastPhase::Conjure { .. } => self.cast(game, host, object),
        }
    }

    /// A later run of the use's cast, by its phase.
    fn cast_phase(&mut self, game: &mut Game<'_>, host: &mut dyn UseHost, object: u32) -> (Answer, Option<Launched>) {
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
                    let ray = line_of_sight::attack_sight_ray(game, object, self.target);
                    // One run of the aim's wait, sub-action 6 (`CSSubActionHandler::AimWait` 0x007A2410), its line of
                    // sight the level's ray (the call at 0x007A24CD; a point's, the call at 0x007A252D).
                    let failure = swing::aim_wait_failure(
                        game.world,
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
                    launched = self.impact(game, host, object);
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
                    let tables = game.tables();
                    self.finish(game.world, tables, host, object, None);
                    return (Answer::Done, launched);
                }
                (Answer::GoingOn, launched)
            }
            CastPhase::Stance { until } => {
                if now < until {
                    return (Answer::GoingOn, None);
                }
                self.cast_clip(game, host, object, 0.0)
            }
            CastPhase::Cast {
                mut impacts,
                until,
                then,
            } => {
                let mut launched = None;
                let mut then = then;
                for _ in 0..impacts.due(now) {
                    launched = self.impact(game, host, object).or(launched);
                }
                self.phase = CastPhase::Cast { impacts, until, then };
                // The cast clip done, the clip that follows it plays: the animation set's Done (0x00696C50), asked of
                // the clip set when the cast clip began (`cast_clip`); here only that it has begun is noted.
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
                    let tables = game.tables();
                    self.finish(game.world, tables, host, object, keep);
                    return (Answer::Done, launched);
                }
                (Answer::GoingOn, launched)
            }
        }
    }

    /// Sub-action 8's first run: ABILITY_CAST_START, then the cast clip played (or none, the impact at once).
    pub fn cast(&mut self, game: &mut Game<'_>, host: &mut dyn UseHost, object: u32) -> (Answer, Option<Launched>) {
        let now = host.now();
        let (ability, target) = (self.ability, self.target);
        let mana = current_of(game.world, object, PROPERTY_MANA_STAMINA);
        sub_action_begin(game.world, object, SUBACTION_CAST, 0);
        // Sub-action 8's checks before CAST_START (0x007A7440; DAOLib 5996ac5 dev/ABILITIES.md, "The instant impact
        // with CastAnim 0 and the other answers of sub-action 8"), `cast_start`'s: −8 for a disabling effect, then −1
        // for a `Range` 0 ability at another creature out of striking reach (the ring is not asked again).
        if let Err(status) = crate::game::combat::ability::cast_start(game, object, ability, target, self.item) {
            host.say(format!(
                "{now:.2} s: object {object}'s ability {ability} fails before ABILITY_CAST_START ({status})"
            ));
            return (self.end(host, object, status), None);
        }
        let after = current_of(game.world, object, PROPERTY_MANA_STAMINA);
        host.say(format!(
            "{now:.2} s: object {object}: ABILITY_CAST_START {ability} on ability_core (mana {mana:?} -> {after:?})"
        ));
        // After CAST_START, the use's own stance (0x007A763B): its clip goes before the cast clip, sub-action 37; with
        // no cast clip the impact does not wait for it (0x007A7440 queues it there and then), the command does.
        let stance = self
            .stance
            .and_then(|drawn| host.full_stance(game.world, object, drawn));
        if let Some(seconds) = stance {
            if self.row.cast_anim > 0 {
                self.phase = CastPhase::Stance { until: now + seconds };
                return (Answer::GoingOn, None);
            }
            return self.cast_clip(game, host, object, seconds);
        }
        self.cast_clip(game, host, object, 0.0)
    }

    /// The use past CAST_START and its stance: the cast clip played (or none, the impact at once), the command lasting
    /// at least `hold`, a stance clip's time.
    fn cast_clip(
        &mut self,
        game: &mut Game<'_>,
        host: &mut dyn UseHost,
        object: u32,
        hold: f32,
    ) -> (Answer, Option<Launched>) {
        let now = host.now();
        let ability = self.ability;
        // The stance's and the cast clip's sub-actions (37) begin here, as do the aim's.
        sub_action_begin(game.world, object, SUBACTION_ANIMATION, 0);
        if self.aim_fire
            && let Some(aim_length) = host.clip(AIM)
        {
            return self.aimed(game, host, object, aim_length);
        }
        // With CastAnim 0 the impact is raised at once only when the step's flag 1 is set, that is `Flags` & 1 clear
        // (0x007A7440, data flag 1 clear at 0x007A76AB: DAOLib 5996ac5 dev/ABILITIES.md). An aimed ability (`Flags` &
        // 1) raises none there in the exe, its shot's clips do (`0x007A4DD0`); a caster with no Aim clip (the hero,
        // timed without clips) comes here and gets the instant impact: Paragon's timing for it, with no shot clips to
        // raise the shot's own.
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
            let tables = game.tables();
            self.finish(game.world, tables, host, object, None);
            return (Answer::Done, None);
        }
        // A cast row the creature has no clip loaded for (a monster's own: the bear's Rage and Slam, 2023 and 2017) is
        // timed from the files, not by the hero's Arcane Bolt time: `own_cast_timing`.
        // Loaded on demand too (#304): the clip is then played, and still timed and struck from the files,
        // its command four fifths of its length and each of its event 7s an impact.
        let own = (clip.is_some() && !CASTS.contains(&cast_anim))
            .then(|| host.own_cast_timing(game.world, object, cast_anim))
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
        // The projectile of a use that flies one is made at the clip's event 9 (`CCCreature::OnAnimEventProjectileLoad`
        // 0x006B6F60). A clip with no event 9 makes it at its launch (Paragon's own shape for a clip the exe would give
        // no projectile).
        let [_, load_event, launch_event] = events;
        self.load = self.flight.and(load_event.or(launch_event)).map(|load| now + load);
        // A clip of the creature's own trees with no projectile raises each of its event 7s (#304: Assault's four).
        // With no cast row the step's flag 1 decides (`GetFlag(1)` at 0x007A76A4, `JZ 0x007A781F` at 0x007A76AB):
        // clear, for an aimed ability (`Flags` & 1) whose target was not seen, so no aim steps were queued, sub-action
        // 8 answers 1 with no impact. A use with `aim_fire` set but no Aim clip comes here too and keeps the impact, as
        // the comment above says.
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
        // The command lasts sub-action 37's time, four fifths of the cast's step length over the creature's own trees,
        // a missing node counting -1 s (`cast_command_seconds`); the arcane horror's Cast Area has no Cast Area end, so
        // its area casts end at 1.01 s, not at its 2.27 s clip's end (#213; DAOLib 26f1d38). A time of 0 or less leaves
        // no time (0x007A1AE0, signed), so sub-action 37 reaches its phase switch in the run that played the clip:
        // `SubAction::RemainingMs` (0x007A1AE0, called at 0x007A464E) answers 0 for a duration of 0 or less, and with
        // its phase 0 and no TransitionTo asked the step answers 1 (0x007A4390). The cast then ends at its next step,
        // and the end resets the cast record (`Commands::EndShared` 0x00746900, `CastRecord::Reset` at 0x00746ABF), so
        // an impact not yet due finds the record's ability 0 and raises nothing (`RaiseAbilityImpact` 0x006AF488).
        // Whatever the creature has loaded: the use adds sub-action 37 with flag 3 for any cast row but 0 (0x007A781A),
        // and its time is the row's step length's. A use with no cast row plays nothing and has no time.
        let command = if cast_anim > 0 {
            host.cast_command_seconds(game.world, object, cast_anim)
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
        // With no cast clip, the impact and the last sub-action's answer come in this same frame, the end at the next
        // step.
        self.cast_phase(game, host, object)
    }

    /// An aimed ability's shot ([`CastPhase::Aimed`]), its steps as a ranged attack's (`QueueAimFireIfSeen`
    /// 0x007A4DD0): Aim for the scripts' attack time where they set one, else at its own length
    /// ([`crate::game::swing::aim_step`]; the command's end zeroes that time, so a talent's plays at speed 1.0 unless
    /// its own scripts set one), the aim's loop for SetAimLoopDuration's seconds where the talent's scripts set one,
    /// Fire, its impact at Fire's ProjectileFire event (else half of it), then Withdraw.
    fn aimed(
        &mut self,
        game: &mut Game<'_>,
        host: &mut dyn UseHost,
        object: u32,
        aim_length: f32,
    ) -> (Answer, Option<Launched>) {
        let now = host.now();
        let combat = game.world.creature(object).map(|o| &o.combat);
        let wait = movement::ms_seconds(
            combat
                .map_or(0, crate::game::combat::combat_data::CombatData::aim_loop_ms)
                .max(0),
        );
        // The Aim step's float 3 (0x007A4E7C..0x007A4EA6) from the combat data's attack time, +0x64.
        let (aim_seconds, aim_speed) = swing::aim_step(
            aim_length,
            combat.map_or(0, crate::game::combat::combat_data::CombatData::attack_duration_ms),
        );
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
        self.cast_phase(game, host, object)
    }
    /// The cast's impact: a projectile launched, or CAST_IMPACT queued now.
    fn impact(&self, game: &mut Game<'_>, host: &mut dyn UseHost, object: u32) -> Option<Launched> {
        let now = host.now();
        let (ability, target) = (self.ability, self.target);
        // The point kept: a ground target's, else the object target's place when last seen.
        let kept = if target == crate::scripting::value::OBJECT_INVALID {
            self.point
        } else {
            self.seen
        };
        if let Some(flight) = self.flight {
            // The load's target, point and hook (always due by the launch); a target the load found inactive is none,
            // its point where it stood then.
            let shot = self.shot.unwrap_or(LoadedShot {
                target,
                point: kept,
                hook: 0,
            });
            let (target, kept) = if shot.target == target {
                (target, kept)
            } else {
                (shot.target, shot.point)
            };
            // Where the projectile flies to (`CProjectile::GetDestination` 0x007E7120), from the hook its start picked.
            let mut hook = shot.hook;
            let to = super::get_destination(game.world, target, &mut hook, kept);
            if self.row.flags & 1 != 0 {
                // A weapon-path projectile (an archer's talent): its arrow is spent as an attack's is.
                items::equipment::shot_fired(game, object);
            }
            // The record was handed on at the load (0x006B6F60, `Casting::load`, always due by the launch); the
            // launch's event reads it (0x006AFA97), not the use (slot 55's call, 0x00694F3A).
            crate::game::combat::ability::projectile_launched(game, object, self.loaded.as_ref());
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
        let health = current_of(game.world, target, PROPERTY_HEALTH);
        if self.row.cast_anim > 0 {
            // A cast clip's impact is its animation's (its event 7, or event 9 with no projectile: 0x006B6F60 goes to
            // 0x006AF430(0)), raised from the cast record SetAbilityResult filled, `nHit` from 1; none when the record
            // is empty (ABILITIES.md, ANIMATION.md "Impact timing"). The impact has no int 3 here: int 3 is set only
            // when the record's event string is not empty (0x006AF53D), which only an event 7 assigns
            // (`OnAnimationEvent` 0x006C0C63) and `CastRecord::Reset` (0x00695420) empties; no event 7 has run on this
            // path, as 0x006AF430(0)'s.
            let raised = crate::game::combat::ability::animation_impact(game.world, game.tables(), object, "");
            host.say(format!(
                "{now:.2} s: object {object}: ABILITY_CAST_IMPACT {ability} of its cast clip (raised {raised}) at {target} (health {health:?})"
            ));
            return None;
        }
        // No cast clip: the use raises its impact itself (sub-action 8, 0x007A7440), from the cast record CAST_START's
        // SetAbilityResult filled, not from the use. No projectile flies, so no hook node is read.
        crate::game::combat::ability::cast_impact(game, object);
        host.say(format!(
            "{now:.2} s: object {object}: ABILITY_CAST_IMPACT {ability} at {target} (health {health:?})"
        ));
        None
    }
}
