//! An object's live sub-action queue (`CurrentActionQueue` 0x00745AE0).

use super::{Entry, SubAction};
use crate::game::cast::use_ability::{CastPhase, Casting, UseStep};
use crate::game::commands::{CommandData, Subaction};
use crate::game::swing::carry_out::StrikeKind;

/// The owner's list of the steps of its command under way (the exe's `CurrentActionQueue`, 0x1C bytes at
/// `CCObject+0x2DC`: +0xC the list, +8 the step whose handler runs now, +4 "the list was released under it"). The
/// runner takes the front out while its handler runs; the list then remembers its byte and whether a clear released the
/// list meanwhile.
#[derive(Clone, Debug, Default)]
pub struct SubActionList {
    entries: Vec<Entry>,
    /// The step whose handler runs now (+8 set), none between runs: its uninterruptible byte and its type, which the
    /// exe reads off the list's front, where the running step stays while its handler runs.
    running: Option<Running>,
    /// The list was released while a step's handler ran (+4, `ReleaseSubActions` 0x00745B10): that step does not come
    /// back.
    released_under_run: bool,
}

/// What the list remembers of the step taken out to run.
#[derive(Clone, Copy, Debug)]
struct Running {
    /// The step's byte (+0x10 of the record): a soft clear does not end its command.
    uninterruptible: bool,
    /// The step's type (the record's +0).
    number: u32,
}

impl SubActionList {
    /// A list of these steps, none running (`CurrentActionQueue::Read` 0x00747100 appends a save's in order).
    pub fn of(entries: Vec<Entry>) -> Self {
        Self {
            entries,
            ..Self::default()
        }
    }

    /// Whether no step is left and none runs: a command under way with such a list is done, and its owner's next step
    /// ends it with success (`StepCommands` 0x0073D320 at 0x0073D360).
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty() && self.running.is_none()
    }

    /// The steps waiting, the front first (the running one is not among them).
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// `CCCreature::ForScript_IsConjuring` (0x0073C7B0): the type of the list's front step (the record's +0, read
    /// through the queue's list at +0xC), none for an empty list (the null test at 0x0073C7C7). IsConjuring
    /// (0x00659CC0) asks it for the conjure, 7. The step whose handler runs is the front while it runs
    /// (`RunCurrentCommand` 0x0073CB60 takes it off the list only after `Execute` returns), so a script that step runs
    /// is answered with that step's type, not the type of the one behind it.
    pub(crate) fn front_type(&self) -> Option<u32> {
        match self.running {
            Some(running) => Some(running.number),
            None => self.entries.first().map(|e| e.action.number()),
        }
    }

    /// Whether a soft clear ends the command (`ClearCurrentCommand` 0x0073C730 at 0x0073C76D..0x0073C77F): an empty
    /// list does, and a front step (the running one first) whose byte is clear.
    pub(crate) fn front_gives_way(&self) -> bool {
        match self.running {
            Some(running) => !running.uninterruptible,
            None => self.entries.first().is_none_or(|e| !e.uninterruptible),
        }
    }

    /// The steps let go at a command's end or clear (`CurrentActionQueue::ReleaseSubActions` 0x00745B10): every waiting
    /// one, and the running one marked so the runner does not put it back. The list is then empty, the running step
    /// counted out with it.
    ///
    /// Left: the exe's walk does not let go of the steps behind a running one. It moves on from an element only in
    /// the branch that releases it (`CMP ESI, [EBP+8]; JE` at 0x00745B5C sets the byte +4 and loops with ESI as it
    /// was), so once it meets the step whose handler runs, every later step is compared as that one and stays; the
    /// runner then drops the running step (`RunCurrentCommand` 0x0073CB60 answers -2, which `ClearCurrentCommand`
    /// 0x0073C730 finds no command for), and `StepCommands` (0x0073D320), whose start of the next command waits for an
    /// empty list, runs the steps left with no command current until they are done. That needs a command ended from
    /// inside a step's handler with steps behind it. The handlers run a script at once in four places
    /// (`RunEventScript` in 0x007A3440, 0x007A6490 and 0x007A83F0 for COMMAND_PENDING, 0x007A3700 for DIALOGUE,
    /// 0x007A9BD0 for REACHED_WAYPOINT, 0x007AAC10 for DEATH); the last three are the only step of their list or its
    /// last (0x007452A0, 0x007457C0, 0x00742B70), so only a COMMAND_PENDING script that clears its creature's commands
    /// leaves steps (a use's conjure and cast, added after the script by 0x007A83F0). Of the 2,766 scripts of the
    /// install and the 1,106 of the add-ins, no case of event 35 reaches ClearAllCommands, RemoveCommand or
    /// RemoveCommandByIndex, and the twelve that reach AddCommand or SetObjectActive are placeable and plot scripts,
    /// which no pending step runs (rules_core's and ability_core's cases reach none of the five), so no shipped script
    /// meets it. The steps here read their command, so they cannot run without one; a script that does this gets the
    /// whole list let go.
    pub fn release(&mut self) {
        self.entries.clear();
        if self.running.take().is_some() {
            self.released_under_run = true;
        }
    }

    /// Each timed start delay counts down by the whole update. The handler gets only the
    /// time after its original delay or the preceding handler, whichever ended later.
    pub(crate) fn take_ready(&mut self, used: &mut i32, step_ms: i32) -> Option<(usize, Entry)> {
        let index = self.entries.iter_mut().position(|entry| {
            *used = (*used).max(entry.spend_delay(step_ms));
            *used < step_ms && entry.record.delay_ms == 0
        })?;
        let entry = self.entries.remove(index);
        self.running = Some(Running {
            uninterruptible: entry.uninterruptible,
            number: entry.action.number(),
        });
        self.released_under_run = false;
        Some((index, entry))
    }

    /// The run of the step taken out is over (+8 cleared): whether the list was released under it.
    pub(crate) fn end_run(&mut self) -> bool {
        self.running = None;
        std::mem::take(&mut self.released_under_run)
    }

    /// A list of one step of that byte which goes on until something else ends it (a drive's): a command under way, for
    /// a test that makes the command current itself.
    #[cfg(test)]
    pub(crate) fn under_way(uninterruptible: bool) -> Self {
        Self::of(vec![Entry::new(SubAction::Drive, uninterruptible)])
    }

    /// The steps waiting, to be changed by a test that sets a step's state itself.
    #[cfg(test)]
    pub(crate) fn entries_mut(&mut self) -> &mut [Entry] {
        &mut self.entries
    }

    /// The ability a use on the list is conjuring or casting now: what `CanUseAbility`'s last test asks (0x0071CE90,
    /// CCCreatureStats.cpp:1463-1483: the front sub-action, `ForScript_IsConjuring` 0x0073C7B0, is the conjure 7 or an
    /// animation 37 of a use of the ability; 395779, "Ability is being cast"). The use's conjure step set up is the 7;
    /// its cast step holds the 37s `UseAbility` (0x007A7440, CSSubActionHandler.cpp:2734-2740) and `QueueAimFireIfSeen`
    /// (0x007A4DD0) add: a cast clip (CastAnim not 0) or an aimed shot. Not the cast step before its first run (8), its
    /// stance (48, put at the front) nor a CastAnim 0 use (no 37). The aimed shot's wait (sub-action 6, between Aim's and
    /// Fire's 37) is answered as its 37s are: the step holds the shot whole and its run's time is not asked here.
    pub fn conjuring(&self) -> Option<i32> {
        let step = match &self.entries.first()?.action {
            SubAction::Use(step) => step,
            SubAction::PlayAnimation(play) => {
                return match play.added_by {
                    crate::game::carry_out::PlayAddedBy::Ability(ability) => Some(ability),
                    _ => None,
                };
            }
            _ => return None,
        };
        let casting = &step.casting;
        match (step.step, &casting.phase) {
            (UseStep::Conjure, _) => casting.conjuring(),
            (UseStep::Cast, CastPhase::Cast { .. }) if casting.row.cast_anim != 0 => Some(casting.ability),
            (UseStep::Cast, CastPhase::Aimed { .. }) => Some(casting.ability),
            _ => None,
        }
    }

    /// The target and the hands' records of the melee swing the front step plays (sub-action 1 set up, `IsConjuring` 1
    /// as `PlayMissEvadeReaction` 0x006AAE20 asks it at 0x006AAEE4), none in any other step.
    pub fn swinging(&self) -> Option<(u32, &crate::game::combat::attack::attack_record::Swing)> {
        match &self.entries.first()?.action {
            SubAction::Strike(strike) if strike.kind == StrikeKind::Swing => {
                strike.swing.as_ref().map(|s| (strike.order.target, &s.swing))
            }
            _ => None,
        }
    }

    /// A restored cast takes over the untouched Aim, AimWait, Fire sequence
    /// queued by its pending step. The live cast handles their projectile events.
    pub(crate) fn take_queued_aim(&mut self) -> bool {
        let [aim, wait, fire, ..] = self.entries.as_slice() else {
            return false;
        };
        let plays = |entry: &Entry, row| {
            entry.record.kind == crate::game::commands::SUBACTION_ANIMATION
                && entry.record.data.ints().first() == Some(&row)
        };
        if !plays(aim, crate::game::swing::AIM)
            || !matches!(wait.action, SubAction::AimWait)
            || !plays(fire, crate::game::swing::FIRE)
            || [aim, wait, fire]
                .iter()
                .any(|entry| entry.record.data.is_flag_set(0) || entry.record.delay_ms != 0)
        {
            return false;
        }
        self.entries.drain(..3);
        true
    }

    /// Hand runtime state on to the next live use. Restored entries keep their own
    /// independent copies of the command data until the runner reaches them.
    pub(crate) fn hand_on_use(&mut self, casting: &Casting) {
        for entry in &mut self.entries {
            if let SubAction::Use(step) = &mut entry.action {
                step.casting = casting.clone();
            }
        }
    }

    /// A handler that continues consumes the update. Later steps still age their delays.
    pub(super) fn resume_at(&mut self, index: usize, entry: Entry, step_ms: i32) {
        for later in self.entries.iter_mut().skip(index) {
            later.spend_delay(step_ms);
        }
        self.entries.insert(index.min(self.entries.len()), entry);
    }

    /// A step added at the back by a handler or a start that needs the body (`LinkSubAction` with its front flag clear:
    /// `AddSubAction(.., 0, ..)`), behind any step already waiting.
    pub fn push(&mut self, entry: Entry) {
        self.entries.push(entry);
    }

    /// The list as a save writes it for its command (`SubAction::Write` 0x00743C70 for each, in order).
    pub fn saved(&self, command: &CommandData) -> Vec<Subaction> {
        let mut out = Vec::with_capacity(self.entries.len());
        for entry in &self.entries {
            entry.saved(command, &mut out);
        }
        out
    }

    /// The record a load put back for an effect's pose under way (sub-action 51's), which a save writes again while the
    /// same effect shows (`crate::game::effects::animation::executing_effect_subactions`).
    pub fn kept_effect(&self) -> Option<&Subaction> {
        self.entries.iter().find_map(|e| match &e.action {
            SubAction::ExecuteEffect { kept, .. } => kept.as_deref(),
            _ => None,
        })
    }

    pub(crate) fn remember_effect(&mut self, record: Subaction) {
        for entry in &mut self.entries {
            if let SubAction::ExecuteEffect { kept, loaded } = &mut entry.action {
                *kept = Some(Box::new(record));
                *loaded = false;
                entry.write_payload = true;
                break;
            }
        }
    }

    pub(crate) fn resumed_effect(&self) -> bool {
        self.entries
            .iter()
            .any(|e| matches!(e.action, SubAction::ExecuteEffect { loaded: true, .. }))
    }

    /// Whether a play is set up on the list (sub-action 37 past its first run): its clips are the creature's already.
    pub fn plays_animation(&self) -> bool {
        self.entries
            .iter()
            .any(|e| matches!(&e.action, SubAction::PlayAnimation(step) if step.playing.phase().is_some()))
    }
}
