//! An object's command queue: commands added by their behaviour, started, stepped, completed, cleared and restored.

use super::{
    ATTACK, CLEARED, COMMAND_COMPLETE, CommandData, DRIVE, FLAG_DEACTIVATE, MOVE_TO_LOCATION, MOVE_TO_OBJECT,
    MOVE_TO_POINTS, PATH_ACTION_REQUIRED, PLAY_ANIMATION, PLAYER_COMMAND_ADDED, SUCCESSFUL, Subaction, TURN,
    USE_ABILITY,
};
use crate::scripting::commands::Functions;
use crate::scripting::events::{EventData, Queued};
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// commands.gda's number among the m2da tables.
pub(crate) const TABLE_COMMANDS: i32 = 94;

/// Whether a move's own end handler calls `CCCreature::DropWalk` (0x006A2A20, the path cleared and state 0) before
/// `EndShared`: a move to a location, through places or to an object, or a drive (`Commands::MoveToLocationEnd`
/// 0x00746D60, `MoveToPointsEnd` 0x00746DC0, `MoveToObjectEnd` 0x00746DD0), that did not succeed (the command's +0x50, 1).
/// A turn's end (`TurnEnd` 0x00746E10) calls none but sets the state 0 itself ([`crate::game::end_shared::CommandEnd::turn_end`]).
/// The one place a command's end drops a walk: the host's end of the command reads it
/// ([`crate::game::end_shared::CommandEnd::drop_walk`]).
fn move_end_drops_walk(kind: i32, status: i32) -> bool {
    matches!(kind, MOVE_TO_LOCATION | MOVE_TO_POINTS | MOVE_TO_OBJECT | DRIVE) && status != SUCCESSFUL
}

/// The add behaviours `CCObject::QueueCommand` (0x0073CD10) switches on, by its chain of decrements from the value
/// (`0073ce64 MOV EAX,[ESP+0x30] / SUB EAX,0x1 / JZ 0x0073ce85` soft, `SUB EAX,0x1 / JZ 0x0073ce7f` hard, `SUB EAX,0x1 / JNZ
/// 0x0073ce90` the attack target's, any other nothing); script.ldf names the first three `COMMAND_ADDBEHAVIOR_*` (DONTCLEAR,
/// SOFTCLEAR, HARDCLEAR). No row of commands.gda has the fourth (`Functions::apply_add_behaviour`).
pub(crate) const ADD_APPEND: i32 = 0;
pub(crate) const ADD_SOFT_CLEAR: i32 = 1;
pub(crate) const ADD_HARD_CLEAR: i32 = ADD_SOFT_CLEAR + 1;
// 0x0073CD10: `0073ce38 CMP dword ptr [ESP+0x30],0x3`, the creature's test of the fourth.
const ADD_BY_TARGET: i32 = 3;

/// A PlayAnimation's flag 7: the sub-action's byte +4 is (flag 7 == 0), so a command with it set gives way to a soft clear.
pub const PLAY_INTERRUPTIBLE_FLAG: usize = 7;

/// A queue index as the exe reads it: its low 16 bits, unsigned (`movzx ... word`, commands.md:
/// RemoveCommandByIndex, GetCommandByIndex), so -1 is 65535 and 65536 is 0.
pub(crate) fn queue_index(index: i32) -> usize {
    usize::from(index as u16)
}

/// commands.gda's `RespectHoldPosition` (column hash 0x60BA01ED, u8): `Command::RespectsHoldPosition` (0x007420F0) is
/// `CRules::GetBool(0x5E, type, 0x60BA01ED)`, false with no row.
fn respects_hold_position(data: Option<&dyn crate::world::game::Data>, kind: i32) -> bool {
    data.and_then(|d| d.m2da_int(TABLE_COMMANDS, "RespectHoldPosition", kind, ""))
        .is_some_and(|v| v != 0)
}

/// `CSSubActionHandler::MoveBlockedByHoldPosition` (0x007A2AE0): a creature whose effects disable movement
/// (`GetEffectsFlags` & 1), or one in the party (+0x4F8) with a party (`GetParty` 0x006A2CC0 non-zero, the JZ at
/// 0x007A2B2A) whose HoldPositions is set (+0xA4), whose current command is not the player's (+0x10 clear) and whose type
/// respects hold position (commands.gda). The drive (0x007A8C20) and the move update's answer ([`filter_move_result`])
/// ask it.
pub fn move_blocked_by_hold_position(world: &World, data: Option<&dyn crate::world::game::Data>, object: u32) -> bool {
    if crate::game::effects::queries::effects_flags(world, data, object)
        & crate::game::combat::attack::swing::FLAG_MOVEMENT_DISABLED
        != 0
    {
        return true;
    }
    let Some(command) = world.get(object).and_then(|o| o.current.as_ref()) else {
        return false;
    };
    !command.player_issued
        && crate::game::party::membership::is_active_party_member(world, object)
        && world.party_state.hold
        && respects_hold_position(data, command.kind)
}

/// `CSSubActionHandler::FilterMoveResult` (0x007A3190), at the move update's every answer (0x007A9190, 0x007A96B5,
/// 0x007A9894): 0 (going on) and 2 become -8 (`COMMAND_FAILED_DISABLED`) where the creature is blocked by hold position;
/// the others (1 done, the failures) stand.
pub fn filter_move_result(world: &World, data: Option<&dyn crate::world::game::Data>, object: u32, result: i32) -> i32 {
    if matches!(result, 0 | 2) && move_blocked_by_hold_position(world, data, object) {
        crate::game::combat::ability::DISABLED
    } else {
        result
    }
}

impl World {
    /// `CCObject::ForScript_RemoveCommand` (0x0073C9E0): the command whose sequence number (its word +0, compared at
    /// 0x0073CA00 and 0x0073CA36) is `id`. The command under way with it is ended as cleared by
    /// `ClearCurrentCommand(-2, 0, 1, 0)` (0x0073CA0D, [`World::clear_current_command`]: not a static one) and the queue
    /// is not looked at; else the first queued with it (+0x2CC) is taken out silently (0x0073CA65).
    pub fn for_script_remove_command(&mut self, object: u32, id: u64) {
        let Some(o) = self.get_mut(object) else { return };
        if o.current.as_ref().is_some_and(|c| c.id == id) {
            self.clear_current_command(object, true, false);
            return;
        }
        if let Some(i) = o.commands.iter().position(|q| q.id == id) {
            o.commands.remove(i);
        }
    }

    /// `CCCreatureStats::RemoveQueuedAbilityCommands` (0x0071E0D0), which `RemoveAbility` (0x0071EF00, at 0x0071F12C) runs
    /// whenever the creature held the ability: the queue (+0x2CC, not the command under way) is walked from its last command back,
    /// the ids of each USE_ABILITY command whose int 0 is the ability are kept, then each is removed as `RemoveCommand` removes a
    /// queued one (`ForScript_RemoveCommand`, 0x0073C9E0), silently. Returns the ids, in the order removed.
    pub(crate) fn remove_queued_ability_commands(&mut self, creature: u32, ability: i32) -> Vec<u64> {
        let Some(o) = self.get_mut(creature) else {
            return Vec::new();
        };
        let ids: Vec<u64> = o
            .commands
            .iter()
            .rev()
            .filter(|c| c.kind == USE_ABILITY && c.ints.first() == Some(&ability))
            .map(|c| c.id)
            .collect();
        for id in &ids {
            if let Some(i) = o.commands.iter().position(|q| q.id == *id) {
                o.commands.remove(i);
            }
        }
        ids
    }

    /// The object's current command, its queue's first taken as current if it had none: what
    /// the host is to carry out. None while the current command's sub-actions are done
    /// (`finished`): it waits for the object's next step to end it, and nothing is begun behind it
    /// before then (only `CCObject::StepCommands` 0x0073D320 starts a command, through
    /// `StartNextCommand` 0x0073C7D0, after its head has ended the finished one).
    /// The command made current is `CSCommandHandler::Start`'s (0x00742DA0): it files the command as the object's first, tells the
    /// object its type, and runs the type's start handler, which puts the command's steps on the object's list
    /// ([`crate::game::carry_out::sub_actions::started`], `data` the game's tables a talk's and an interaction's start
    /// read). A command whose start adds no step for the object is current with an empty list, so it ends with
    /// COMMAND_SUCCESSFUL at the next step, and None is answered; an attack or a use of an ability by a creature is
    /// answered, its steps added by its start in the creature's step ([`crate::game::carry_out::step_commands`]), which
    /// reads the scripts' functions and the body.
    pub fn start_next(&mut self, object: u32, data: Option<&dyn crate::world::game::Data>) -> Option<&CommandData> {
        if self.finished(object) {
            return None;
        }
        let o = self.get_mut(object)?;
        if o.current.is_none() {
            let mut next = o.commands.pop_front()?;
            // `CSCommandHandler::Start` (0x00742DA0) tells the creature the command's type (`CCCreature::OnCommandStarted` 0x006A00B0,
            // the vtable +0xEC call at 0x00742DD5), whose answer for any but ExecuteEffect is a sync rate of 0.
            if self
                .get(object)
                .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature)
            {
                crate::animation::sync_align::on_command_started(self, object, next.kind);
            }
            let steps = crate::game::carry_out::sub_actions::started(self, data, object, &next);
            let started_in_step = matches!(next.kind, ATTACK | crate::game::commands::USE_ABILITY)
                && !crate::game::carry_out::sub_actions::adds_nothing(self, object, &next);
            if steps.is_empty() && !started_in_step {
                let o = self.get_mut(object)?;
                o.sub_actions = crate::game::carry_out::SubActionList::default();
                o.current = Some(next);
                return None;
            }
            // A creature's move to a location with bDeactivateAtEnd: the deactivation pending from its
            // start (0x00745770, its byte +0x421 set after the sub-actions are added), so it answers
            // inactive while it walks (Object::is_active).
            let pending = next.kind == MOVE_TO_LOCATION && next.flag(FLAG_DEACTIVATE);
            // An attack's start (0x00742FD0) writes its target at the creature's combat data +4 (GetAttackTarget)
            // before anything is queued; only for a creature, and a target that names an object.
            let target = (next.kind == ATTACK).then(|| next.objects.first().copied()).flatten();
            let target = target.filter(|&t| self.get(t).is_some());
            let o = self.get_mut(object)?;
            if let Some(t) = target.filter(|_| o.kind == crate::world::state::object::ObjectType::Creature) {
                o.creature.combat.set_attack_target(Some(t));
            }
            o.deactivating |= pending;
            let execute_effect = next.kind == crate::game::commands::EXECUTE_EFFECT;
            if next.kind == DRIVE {
                crate::ai::drive::drive_start(self, object, &mut next);
            }
            let o = self.get_mut(object)?;
            o.sub_actions = crate::game::carry_out::SubActionList::of(steps);
            o.current = Some(next);
            if execute_effect {
                crate::game::effects::death::death_command_started(self, object);
            }
        }
        self.get(object)?.current.as_ref()
    }

    /// The next step outside the frame's pass (a test, a host with no pass of its own): `World::step` moved on and the
    /// finished commands ended (`events::end_finished_command`), each COMMAND_COMPLETE run inside its end.
    pub fn advance_step(&mut self) {
        self.step += 1;
        for id in self.update_order() {
            crate::scripting::events::end_finished_command(self, id);
        }
    }

    /// Whether the object's current command has all its sub-actions done (its list empty: the last answered done, its
    /// carrier called `complete` with COMMAND_SUCCESSFUL, or its start added none) and waits for its next step to end it.
    pub fn finished(&self, object: u32) -> bool {
        self.get(object)
            .is_some_and(|o| o.current.is_some() && o.sub_actions.is_empty())
    }

    /// The object's current command while it still has sub-actions to run: none for a finished one (`finished`), which
    /// the host is not to carry out again.
    pub fn under_way(&self, object: u32) -> Option<&CommandData> {
        if self.finished(object) {
            return None;
        }
        self.get(object)?.current.as_ref()
    }

    /// The head of the object's step (`CCObject::StepCommands` 0x0073D320, 0x0073D360-0x0073D377): a current command with
    /// no sub-action left (its list's count, `CurrentActionQueue`+0x14, 0) is taken off for its end with success. The step runs only for an active object (its byte +0x2C5, tested at the function's head) whose update
    /// runs (`update_held`: CCCreature::Update, 0x006BE958 its last call, returns early for a conversation's frozen and
    /// in a held world; every object kind's update, slot 87, calls it: CCPlaceable 0x0074DA40, CCItem 0x00752B40,
    /// CCTrigger 0x00798DB0, CCAreaOfEffectObject 0x007E4AF0), so a finished command of an inactive or held object stays current until its update runs again.
    pub(crate) fn take_finished(&mut self, object: u32) -> Option<CommandData> {
        let held = self.update_skipped(object);
        if held || !self.finished(object) {
            return None;
        }
        let o = self.get_mut(object)?;
        if !o.active {
            return None;
        }
        o.current.take()
    }

    /// `CCObject::QueueCommand`'s PLAYER_COMMAND_ADDED (0x0073CD10: `RunEventScript` 0x00698960 at 0x0073CDD1) for an
    /// add made with no script machine in hand ([`World::add_command`]): [`player_command_event`] run on the object's
    /// script inside this call ([`World::deliver_now`]).
    pub(crate) fn player_command_added(&mut self, object: u32, kind: i32) {
        self.deliver_now(object, player_command_event(object, kind), None);
    }

    /// Gives an object a command at the back of its queue, as `AddCommand` does; false for no
    /// such object.
    pub fn add_command(&mut self, object: u32, mut command: CommandData) -> bool {
        command.id = self.next_command_id();
        // CCObject::QueueCommand (0x0073CD10, 0x0073CD57..0x0073CDD1) raises EVENT_TYPE_PLAYER_COMMAND_ADDED (94) when the
        // command is the player's (its +0x10, which QueuePlayerCommand 0x0073D060 sets: `player_issued`): to the ordered
        // creature, int 0 the command's type, before the add behaviour is applied (DAOLib dev/PARTY.md under
        // ON_ORDER_RECEIVED). player_core:879-883 plays the ORDER_RECEIVED soundset line for it.
        if command.player_issued && self.get(object).is_some() {
            self.player_command_added(object, command.kind);
        }
        let Some(o) = self.get_mut(object) else {
            return false;
        };
        let ability = (command.kind == USE_ABILITY && o.kind == crate::world::state::object::ObjectType::Creature)
            .then(|| command.ints.first().copied().unwrap_or(0));
        o.commands.push_back(command);
        if let Some(ability) = ability {
            // CCCreatureStats::CheckModalAbilities(0, ability, 0), CALL 0x0073CEF3: inside the queueing, paused or not.
            self.with_script_host(|f| f.check_modal_abilities(object, false, ability, false));
        }
        true
    }

    /// A saved game's load puts an object's saved commands back (the common object read, 0x00698ED0, only on a saved
    /// game's load: DAOLib dev/SAVES.md :92). The queue is appended in order, each command with a new id (the saved id
    /// is never read: 0x00744DF0), none started. The command that was under way (the action queue's, never in the
    /// queue: :98) goes back as `current` with its sub-actions where they were (0x00747100: raw, the start handler not
    /// called), read as the command's steps ([`crate::game::carry_out::sub_actions::loaded`]). The two are read apart (0x00747199: the 0x415A list
    /// is read whether or not a current command was): a current command with no list stays current with an empty list,
    /// which the object's first step ends (0x0073D360), and a list with no current command is kept on the object, where
    /// nothing takes it up. Paragon's own save writer never writes a current command without its list (it queues one it
    /// cannot say at the front instead, `savecommand::commands_of`). The object's own commands are replaced; false for no
    /// such object.
    pub fn restore_commands(
        &mut self,
        object: u32,
        current: Option<CommandData>,
        queue: Vec<CommandData>,
        resumed: Option<Vec<Subaction>>,
    ) -> bool {
        // 0x00747199: a current command read with no list has the empty list the object starts with.
        let resume = if current.is_some() {
            Some(resumed.unwrap_or_default())
        } else {
            resumed
        };
        let mut ids: Vec<u64> = queue.iter().chain(&current).map(|_| self.next_command_id()).collect();
        let Some(o) = self.get_mut(object) else { return false };
        let mut give = |mut c: CommandData| {
            c.id = ids.remove(0);
            c
        };
        o.current = current.map(&mut give);
        o.commands = queue.into_iter().map(&mut give).collect();
        // The list read as the command's steps ([`crate::game::carry_out::sub_actions::loaded`]); a command saved with no
        // sub-action left (its own finished one, or one whose last answered 1 before the save) has an empty list and is
        // ended by the object's first step, as StepCommands' head ends it (0x0073D360).
        // A list read with no command (0x00747199 reads it apart) is kept by the exe where nothing runs it; here it is
        // dropped with nothing to read it.
        let list = match (o.current.as_ref(), resume) {
            (Some(c), Some(saved)) => crate::game::carry_out::sub_actions::loaded(c, saved),
            _ => Vec::new(),
        };
        o.sub_actions = crate::game::carry_out::SubActionList::of(list);
        // An attack's start writes its target (0x00742FD0), which the resumed command does not run.
        let target = o
            .current
            .as_ref()
            .filter(|c| c.kind == ATTACK)
            .and_then(|c| c.objects.first().copied());
        if let Some(t) = target.filter(|&t| self.get(t).is_some())
            && let Some(o) = self.get_mut(object)
            && o.kind == crate::world::state::object::ObjectType::Creature
        {
            o.creature.combat.set_attack_target(Some(t));
        }
        true
    }

    /// Whether an object is doing nothing and has nothing queued.
    pub fn idle(&self, object: u32) -> bool {
        self.get(object)
            .is_some_and(|o| o.current.is_none() && o.commands.is_empty())
    }

    /// The answer of the current command's last sub-action, as `CCObject::RunCurrentCommand` (0x0073CB60) returns it to
    /// `CCObject::StepCommands` (0x0073D320; DAOLib dev/script_commands/commands.md, "Running a command", checked by
    /// lib-agent-2):
    /// - COMMAND_SUCCESSFUL (1), the last sub-action done and off the list: nothing ends now. The command stays current
    ///   (`finished`) until the head of the object's next step ends it with `ClearCurrentCommand(1, 1, 1, 0)`
    ///   (`events::end_finished_command`), after that frame's events (World_Update 0x0064B010 runs AIMaster::Update
    ///   0x0064AF00 before the objects' updates); a clear before then (ClearAllCommands, RemoveCommand, a command queued
    ///   in front with a clear) ends it with COMMAND_FAILED_COMMAND_CLEARED instead. RunCurrentCommand has one caller
    ///   (0x0073D3AC) and never clears the command itself.
    /// - Any other status, a failure: the command ends at once, in the same step (0x0073D3C3-0x0073D436:
    ///   `ClearCurrentCommand(result, 1, 1, 0)`), and its COMMAND_COMPLETE is sent.
    ///
    /// The success is a carrier's word that the command's steps are all done: the list is let go
    /// ([`crate::game::carry_out::SubActionList::release`]), as the exe's runner lets each go that answers 1.
    pub fn complete(&mut self, object: u32, status: i32) {
        if status == SUCCESSFUL {
            if let Some(o) = self.get_mut(object)
                && o.current.is_some()
            {
                o.sub_actions.release();
            }
            return;
        }
        let Some(o) = self.get_mut(object) else { return };
        let Some(done) = o.current.take() else { return };
        self.command_ended(object, &done, status, true);
    }

    /// The status a move that found no path ends with: `PATH_ACTION_REQUIRED` where the search answered 6 and noted
    /// a blocker (`path_blockers`), else `COMMAND_FAILED_INVALID_PATH` (-4).
    pub fn no_path_status(&self, object: u32) -> i32 {
        if self.path_blockers.contains_key(&object) {
            PATH_ACTION_REQUIRED
        } else {
            -4
        }
    }

    /// Whether a command's end has left the creature's walk dropped, for its host to apply: a move's that did not
    /// succeed (`CommandEnd::drop_walk`) or a turn's, whose own state 0 asks no stop clip either (`CommandEnd::turn_end`).
    #[cfg(test)]
    pub(crate) fn walk_dropped(&self, object: u32) -> bool {
        self.command_ends
            .iter()
            .any(|e| e.object == object && (e.drop_walk || e.turn_end))
    }

    /// Ends the command under way for want of a path: [`World::no_path_status`].
    pub fn complete_no_path(&mut self, object: u32) {
        let status = self.no_path_status(object);
        self.complete(object, status);
    }

    /// Clears an object's queue and the command under way, which completes as cleared, as the
    /// scripts' ClearAllCommands does (for the host's own orders, a player's click or the remote
    /// control).
    pub fn clear_all_commands(&mut self, object: u32) {
        let Some(o) = self.get_mut(object) else { return };
        o.commands.clear();
        if let Some(c) = o.current.take() {
            self.command_ended(object, &c, CLEARED, false);
        }
    }

    /// `ClearAllCommands(1, 0)`, the hard clear, as the engine runs it on a creature taken out of its area
    /// (`CCCreature::RemoveFromArea` 0x006B6E60, slot 0xFC): the queued commands not static freed, the command under way
    /// ended as cleared (COMMAND_COMPLETE with -2) unless static. Whether there was anything to clear.
    pub fn clear_all_commands_hard(&mut self, object: u32) -> bool {
        self.clear_all_commands_with(object, true, false)
    }

    /// `CCObject::ForScript_ClearAllCommands(hard, and_static)` (0x0073C930): every queued command not static (+0xC == 0,
    /// 0x0073C985) freed with no COMMAND_COMPLETE, a static one kept, then `ClearCurrentCommand(-2, 0, hard, and_static)`
    /// ([`World::clear_current_command`]). Whether anything was freed or cleared.
    pub fn clear_all_commands_with(&mut self, object: u32, hard: bool, and_static: bool) -> bool {
        let Some(o) = self.get_mut(object) else { return false };
        let queued = o.commands.len();
        o.commands.retain(|c| c.is_static);
        let freed = o.commands.len() < queued;
        self.clear_current_command(object, hard, and_static) || freed
    }

    /// `CCObject::ClearCurrentCommand(-2, 0, a4, a5)` (0x0073C730), the clear's half that ends the command under way as
    /// cleared (`Commands::End` 0x0064A510, COMMAND_COMPLETE with -2, queued): nothing with none under way (0x0073C73D). A
    /// static one (+0xC == 1) is a candidate only with `a5` (0x0073C74B-0x0073C759, 0x0073C752 the immediate test: the immediate argument, 0 here, is the
    /// other way in; its one caller passing 1 is StepCommands' own end, 0x0073D377 and 0x0073D436, which the step's ends
    /// run themselves). A candidate is cleared when its sub-action list is empty (0x0073C76D, a finished command), with
    /// `a4` 1 (0x0073C776), or when its front sub-action's byte +4 is 0 (0x0073C77F,
    /// [`crate::game::carry_out::SubActionList::front_gives_way`]). The callers:
    /// `ClearAllCommands(x, y)` passes (x, y) (0x0073C9C6), `ClearCurrentCommand`'s script handler (1, 0) (0x0065BF8A), and
    /// `RemoveCommand` (1, 0) (0x0073CA0D). Whether it was cleared.
    pub fn clear_current_command(&mut self, object: u32, a4: bool, a5: bool) -> bool {
        let Some(o) = self.get_mut(object) else { return false };
        let Some(c) = o.current.as_ref() else { return false };
        let candidate = !c.is_static || a5;
        let gives_way = a4 || o.sub_actions.front_gives_way();
        if !(candidate && gives_way) {
            return false;
        }
        let Some(c) = o.current.take() else { return false };
        self.command_ended(object, &c, CLEARED, false);
        true
    }

    /// A command taken off as under way ended: `command_completed`, then a pending deactivation
    /// carried out. Lib-agent-2's reading of the move's end (0x00746D60; MoveToMultiLocations' end
    /// 0x00746DC0 chains to it): the byte +0x421 is read first, whatever the result (arrival, a
    /// failure, or a clear's -2); the shared end sends COMMAND_COMPLETE; then, the byte set, the
    /// direct SetActive(false) (slot +0x140, no animation): the mark cleared, the object made
    /// inactive and ClearAllCommands(1, 1) run, the rest of its queue dropped; a creature in the
    /// active party only has its mark cleared (CCCreature 0x006B5D90, IsFollower). A failure also
    /// stops the creature first (0x006A2A20): the host's walk stops with the failure it reports.
    /// A stale mark, from an animated SetObjectActive(FALSE), would deactivate at such an end too;
    /// that animated path is not modelled here, so only a move with the flag sets one.
    ///
    /// The order against COMMAND_COMPLETE (`MoveToLocationEnd` 0x00746D60: the mark read, `EndShared`, then slot
    /// 0x140(0)): on arrival or failure (`immediate`) the event runs at once, inside the end and before the
    /// deactivation, so its handler sees the creature active with the mark, and the deactivation's clear then drops
    /// whatever the handler queued. On a clear the event is queued and the deactivation comes first.
    /// `CSCommandHandler::End` (0x00742190) keeps the result and the extra and runs the type's end handler.
    pub(crate) fn command_ended(&mut self, object: u32, done: &CommandData, status: i32, immediate: bool) {
        // Its steps let go (`CurrentActionQueue::ReleaseSubActions` 0x00745B10, before `Commands::End` in the clear,
        // 0x0073C78E, and in `EndShared` 0x00746900 for the step's own ends).
        if let Some(o) = self.get_mut(object) {
            o.sub_actions.release();
        }
        // The deactivation pending (+0x421) is carried out by the end of a move (MoveToLocationEnd) or of a
        // PlayAnimation (`PlayAnimationEnd` 0x00746E80, the animated SetObjectActive(FALSE)'s command): each reads the byte
        // before `EndShared` and calls slot 0x140(0) after it.
        let pending = matches!(done.kind, MOVE_TO_LOCATION | MOVE_TO_POINTS | PLAY_ANIMATION)
            && self.get(object).is_some_and(|o| o.deactivating);
        self.command_completed(object, done, status, immediate);
        // `EndShared` (0x00746900): `SendCommandComplete` (0x00746A07; an immediate end's event run inside it, a clear's
        // queued, a silent command's not sent, 0x007469EE), then the creature's records reset (0x00746A0C onward).
        self.end_shared_creature(object, done, status);
        if !pending {
            return;
        }
        let member = crate::game::party::membership::in_party(self, object);
        let Some(o) = self.get_mut(object) else { return };
        o.deactivating = false;
        if member {
            return;
        }
        crate::world::state::object::set_object_active(self, object, false); // CCObject::SetActive 0x00698CD0
        let Some(o) = self.get_mut(object) else { return };
        // ClearAllCommands(1, 1) (0x0073C930): nothing is under way now; what waits not static is dropped, silently
        // (0x0073C985), a static one kept.
        o.commands.retain(|c| c.is_static);
    }

    /// What the shared end does to a creature once COMMAND_COMPLETE is sent (`Commands::EndShared` 0x00746900,
    /// 0x00746A0C-0x00746AE8), at every command's end, whatever its kind and however it ended (DAOLib dev/TURN_BASED.md,
    /// "A soft ClearAllCommands mid-swing"; spells_combat.md, "Reset at every command's end"), `status` the command's
    /// result, which a move's own end reads before it (the walk dropped for any but success,
    /// [`crate::game::end_shared::CommandEnd::drop_walk`]):
    /// - the creature's place on the ring of the command's object 0 let go (`CCCreature::ReleaseMeleeRingClaim` 0x006A3610,
    ///   `MeleeRings::ReleaseClaim`), for the id the command's data gives at 0x00A5A2B0(0);
    /// - both hands' attack records put back, and the combat data's two times zeroed ([`AttackRecord::end_command`]);
    /// - the cast record's reset (`CastRecord::Reset` 0x00695420, at 0x00746AB8).
    ///
    /// The rest of it is the host's, each as the surrounding code models it: the look-at resumed
    /// ([`World::commands_ended`], `ResumeLookAt` 0x006A0040), the idle countdown restarted (`ResetTwitchCountdown`
    /// 0x006A59D0, 0), the movement controller stopped unless the keys drive it (`MovementController::RequestStop`
    /// 0x00A63AC0, and its walker data zeroed, 0x00746A0C-0x00746A47), the primary path selected again (0x00A632C0), the
    /// projectiles made and not yet fired let go (the queue at +0x158, 0x00745D70), the animation controller's three
    /// placement flags (+0xE8 to +0xEA) cleared. The look-at's byte +0x0E, which 0x00745D70 clears, is set by the animation event
    /// "Projectile Load" (`CCCreature::OnAnimEventProjectileLoad`, at 0x006B72EE, after it queues the made projectile and
    /// turns the part flags at +0x0B..+0x0D to 0, 0, 1) and cleared by the launch (`RaiseProjectileLaunched`, 0x006AFA6F): it
    /// picks which of the look-at's two sets of part flags `LookAt::Apply` (0x006CA150) uses, the loaded one with parts 0
    /// and 1 off and part 2 on; Paragon's look-at has no such set, so the clear has no counterpart yet.
    pub(crate) fn end_shared_creature(&mut self, object: u32, done: &CommandData, status: i32) {
        if self.get(object).is_none_or(|o| o.kind != ObjectType::Creature) {
            return;
        }
        if let Some(&target) = done.objects.first() {
            crate::game::combat::melee_ring::release_melee_ring_claim(self, object, target);
        }
        if let Some(o) = self.get_mut(object) {
            o.creature.attack.end_command();
            o.creature.combat.end_command();
            // `Commands::AttackEnd` (0x00746B30) runs `CCCreature::ClearRootMotionFlags` (0x006A3CD0, at 0x00746B7E) first,
            // zeroing the end time with the flags; every end's `EndShared` clears the ease and no-clip bytes (+0xE8..+0xEA,
            // 0x00746AD3-0x00746AE1): a swing's lunge is over, the clip held kept.
            if done.kind == crate::game::commands::ATTACK {
                o.creature.root_motion.clear_root_motion_flags();
            } else {
                o.creature.root_motion.clear_flags();
            }
        }
        crate::game::combat::ability::reset_cast_record(self, object);
        // The loaded shot let go (0x00745D70): the look-at's byte cleared and what was queued handed to the projectile
        // manager's `RemoveProjectile` (0x00679B90, at 0x00745DB0), which destroys each: no impact, no ammunition, no event.
        let released = self
            .get_mut(object)
            .map(|o| o.creature.loaded.release_look_at_and_projectiles())
            .unwrap_or_default();
        for projectile in released {
            self.destroy(projectile);
        }
        self.command_ends.push(crate::game::end_shared::CommandEnd {
            object,
            // `Commands::TurnEnd` (0x00746E10) for an object whose creature cast (slot +0x10, 0x00746E28) is not null: the
            // desired facing zeroed and state 0 before `EndShared` (0x00746E5E).
            turn_end: done.kind == TURN,
            // A move that did not succeed drops its walk in its own end, before this (`MoveToLocationEnd` 0x00746D60).
            drop_walk: move_end_drops_walk(done.kind, status),
            kind: done.kind,
            status,
        });
    }

    /// A command ended (the exe's shared end, 0x00746900, which every end handler chains to):
    /// kept as the object's previous command (`GetPreviousCommand`), whether it completed, failed
    /// or was cleared (commands.md); then COMMAND_COMPLETE (`Commands::SendCommandComplete`
    /// 0x00743DD0, DAOLib dev/COMBAT.md and dev/ABILITIES.md): object 0 the object itself, object 1
    /// the command's own object 0 (none for a command without objects), int 0 the command's type,
    /// 1 the status, 2 the ability for a use-ability command, else 0. Object 1 is what `rules_core`
    /// hands the AI as the last target of an attack or an ability (`GetEventObject(ev, 1)`), so the
    /// controlled creature's partial AI attacks it again after each swing (#294).
    ///
    /// How it is sent turns on the end's +0x4C (0x00743EED). `immediate` (1: the step's head, a failure), the exe runs it at
    /// once on the object's script (`CCObject::RunEventScript` 0x00698960 at 0x00743EFA): it goes on the queue as one
    /// delivered at once, which a held world still delivers, for the caller with the scripts to take straight back and run
    /// (`events::end_finished_command`). Any other end (a clear's) goes through
    /// `AIMaster::AddEventDeltaTime(0, 0, id, id, 10, ev)` (0x00743F2C): due now, and waiting while the world is held
    /// ([`World::queue_delayed`]).
    pub(crate) fn command_completed(&mut self, object: u32, done: &CommandData, status: i32, immediate: bool) {
        // The end handlers of the commands' table (0x00747480), run by every end, a clear's too (`Commands::End` from
        // ClearCurrentCommand 0x0073C730): UseAbility's (0x00746BA0, store 0x00746D32) clears a party member's target out
        // of combat; ExecuteEffect's (`Commands::ExecuteEffectEnd` 0x00747250, then `Commands::EndShared` 0x00746900)
        // resets the cast record (`CastRecord::Reset` 0x00695420, at 0x00746AB8). EndShared resets it at every command's
        // end for a creature, whatever the command ([`World::end_shared_creature`]).
        // DeathblowEnd's (0x00747360): the time scale, the camera's follow and the controller given back, the safe place asked.
        if done.kind == crate::game::commands::DEATHBLOW {
            self.deathblow_end(object, done);
        }
        // PlayAnimationEnd's (0x00746E80): a creature's sync rate still running is turned to a reverse (`SyncAlign::ReverseIfPositive`
        // 0x007C1A30 at 0x00746EC7). Left: its `SetControllerInteractionCount(1)` (0x00746EBC) for a command whose flag 5 is
        // 1, which no PlayAnimation command carries: COMMANDPLAYANIMATION (0x0066FC20) sets flag 4 alone, the idle twitch
        // (0x006AB6E0) 3, 4 and 7, `QueuePlayAnimation` (0x0073D150) none, and the flag 5 the sub-action 37 clears (0x007A4689)
        // is its own data's (+0x1C), not the command's.
        if done.kind == PLAY_ANIMATION
            && self
                .get(object)
                .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature)
        {
            crate::animation::sync_align::reverse_if_positive(self, object);
        }
        // ExecuteEffectEnd's (0x00747250), whatever the status, for an object that is a creature (its slot 0x10 at 0x0074726B):
        // its controller counted in again (`SetControllerInteractionCount(1)`, CALL 0x0069EBB0 at 0x0074727F), its manual
        // placement ended (slot +0x178 at 0x0074728E), a sync rate still running turned to a reverse (`ReverseIfPositive`
        // 0x007C1A30 at 0x00747298) and its partner's stopped (`StopPartnerRate` 0x007C1EA0 at 0x0074729F): what
        // `OnSyncEffectApplied` (0x006B9170) took for the effect's clip is given back as the 32 ends.
        if done.kind == crate::game::commands::EXECUTE_EFFECT
            && self
                .get(object)
                .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature)
        {
            crate::ai::movement::set_controller_interaction_count(self, object, 1);
            self.end_manual_placement(object);
            crate::animation::sync_align::reverse_if_positive(self, object);
            crate::animation::sync_align::stop_partner_rate(self, object);
        }
        // Then, with a top effect (+0x158 through `SafePointer::Get` 0x004621C0, 0x007472A5..0x007472B6) that is a paralysis
        // (`CMP [EAX + 0x24], 0x8` at 0x007472B8), the holder's slot 0x4C (0x007472C9), `SetAnimationPaused(0)`: the animation
        // the paralysis paused resumes as the 32 ends. Left: the exe makes the call for any object; for one that is no
        // creature the slot is `CCObject::SetAnimationPaused` (0x00695380), the animation object's pause alone, which is the
        // host's clips and has no state here, and nothing pauses it under a paralysis (the 32's sub-action 51, which
        // pauses, is added for a creature alone: 0x00742B70).
        if done.kind == crate::game::commands::EXECUTE_EFFECT
            && self.get(object).is_some_and(|o| {
                o.kind == crate::world::state::object::ObjectType::Creature
                    && crate::game::effects::animation::top_animation_effect(o)
                        .is_some_and(|top| top.kind == crate::game::effects::animation::TYPE_PARALYZE)
            })
        {
            crate::world::creature::setters::set_animation_paused(self, object, false);
        }
        // FlyEnd's (0x00747330), whatever the status, for an object that is a creature (its slot 0x10 at 0x0074733F):
        // `CCCreature::EnableControllerCollision` (CALL 0x006A0E10 at 0x00747347), its controller counted in again
        // (`SetControllerInteractionCount(1)`, CALL 0x0069EBB0 at 0x006A0E15) and its manual placement ended (slot +0x178,
        // `EndManualPlacement` 0x006BA870, at 0x006A0E25): what the flight's `DisableControllerCollision` took is given back.
        if done.kind == crate::game::commands::FLY {
            crate::ai::movement::enable_controller_collision(self, object);
        }
        // InteractEnd's (0x007472E0), whatever the status: a creature's controller counted in again and its manual placement
        // ended ([`crate::game::commands::interact::interact_end`]).
        if done.kind == crate::game::commands::INTERACT {
            crate::game::commands::interact::interact_end(self, object);
        }
        // A death's ExecuteEffect that ends before DEATH leaves the death waiting for the command again
        // (`crate::game::effects::death::death_command_ended`).
        if done.kind == crate::game::commands::EXECUTE_EFFECT && status != SUCCESSFUL {
            crate::game::effects::death::death_command_ended(self, object);
        }
        // UseAbilityEnd's whole body is for an object that is a creature (its slot 0x10, CALL at 0x00746BD8; else the jump at
        // 0x00746BE0 straight to EndShared).
        if done.kind == USE_ABILITY
            && self
                .get(object)
                .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature)
        {
            // The end's write of the attack target (0x00746D32), the record's.
            let in_party = crate::game::creature_update::party_byte(self, object);
            if let Some(o) = self.get_mut(object) {
                o.creature.combat.ability_ended(in_party);
            }
            // UseAbilityEnd (0x00746BA0) does nothing of the effects' and the item's part for a command that ended in success (its
            // status, +0x50, 1: 0x00746BE6; the impact let the place go already); else it lets go the place an item ability held
            // (0x00746CDE), by the cast record's item (ability type 4, 0x00746CB1). The type's test is not made here, the
            // world having no ability rows: the record's item is the use's object 1 (`SetAbilityResult`, -1 after every
            // end's reset), and only an item ability's use reserves a place, so letting go for any other type takes nothing.
            if status != SUCCESSFUL {
                // The conjure visual's removal by the ability's ConjureVFX (0x00746C29), the host's (`World::failed_uses`), past
                // the status test's jump (0x00746BEC).
                self.failed_uses.push((object, done.ints.first().copied().unwrap_or(0)));
                let item = self.get(object).map_or(OBJECT_INVALID, |o| o.creature.cast.item);
                crate::game::items::can_use::release_for_use(self, object, item);
            }
        }
        if let Some(o) = self.get_mut(object) {
            o.previous = Some(done.clone());
        }
        // EndShared (0x00746900) calls CCCreature::ResumeLookAt (0x006A0040) itself, at 0x00746A88, for a creature, after ReleaseLookAtAndProjectiles (the creature's virtual 0x006A53D0, `ClearByte_0x250`, which clears the byte +0x24C and does that resume, is another way to it).
        self.commands_ended.push(object);
        self.twitch_resets.push(object);
        // `EndShared` sends COMMAND_COMPLETE only for a command whose +8 is set (0x007469EA).
        if done.silent {
            return;
        }
        let mut event = EventData::new(COMMAND_COMPLETE);
        event.creator = object;
        event.target = object;
        let third = if done.kind == USE_ABILITY {
            done.ints.first().copied().unwrap_or(0)
        } else {
            0
        };
        event.ints = vec![done.kind, status, third];
        // SetObject(0, the owner) and SetObject(1, the command's object 0 when it has any, else -1).
        event.objects = vec![
            object,
            done.objects.first().copied().unwrap_or(OBJECT_INVALID),
            OBJECT_INVALID,
        ];
        if status == PATH_ACTION_REQUIRED {
            event.objects[2] = self.path_blockers.get(&object).copied().unwrap_or(OBJECT_INVALID);
        }
        let queued = Queued {
            at: self.now,
            event,
            script: None,
        };
        if immediate {
            self.deliver_now(object, queued.event, None); // run at once: RunEventScript, CALL 0x00698960 at 0x00743EFA
        } else {
            self.queue_delayed(queued); // CALL 0x0064ACE0 at 0x00743F2C
        }
    }
}

/// QueueCommand's override that reads commands.gda instead of being the behaviour itself (`CMP` -1 before the `JNZ` at
/// 0x0073CDF4): AddCommand's default nOverrideAddBehavior.
pub(crate) const OVERRIDE_FROM_TABLE: i32 = -1;

impl Functions<'_> {
    /// `ClearAllCommands(hard, 0)` (0x0073C930; DAOLib dev/TURN_BASED.md, "A soft
    /// ClearAllCommands mid-swing"): the queued commands not static freed, with no
    /// COMMAND_COMPLETE; the command under way cleared (`ClearCurrentCommand(-2, 0, hard, 0)`,
    /// 0x0073C730: COMMAND_COMPLETE with COMMAND_FAILED_COMMAND_CLEARED) unless static, and, a
    /// soft clear, only where its running step is interruptible (`interruptible`) or there is none, a finished command's
    /// list being empty (ClearCurrentCommand(result, immediate, a3, a4): cleared where the list is empty, or a3 is 1, or a3
    /// is 0 and the first sub-action's +4 is 0; ClearAllCommands(x, y) passes (-2, 0, x, y); DAOLib 7713a03 commands.md).
    /// Whether there was anything to clear ([`World::clear_all_commands_with`]).
    pub(crate) fn clear(&mut self, object: u32, hard: bool) -> bool {
        self.game.world.clear_all_commands_with(object, hard, false)
    }

    /// The add behaviour of a command of `kind` given to an object (QueueCommand, 0x0073CD10):
    /// AddCommand's nOverrideAddBehavior unless it is exactly -1 (WR_AddCommand passes -1, its
    /// default, so the table's; any other value, a negative one too, is the behaviour, and one
    /// other than 1, 2 or 3 clears nothing: `JNZ` at 0x0073CDF4); for -1, commands.gda's (table 94)
    /// row of the kind, its `AddBehaviorSelf` where the command under way is of the same kind, else
    /// `AddBehavior`; a table with no such row, 0 (`param_4 = 0` before the read, 0x0073CDF5).
    pub(super) fn add_behaviour(&self, object: u32, kind: i32, overridden: i32) -> i32 {
        if overridden != OVERRIDE_FROM_TABLE {
            return overridden; // 0x0073CDF4
        }
        let same = self
            .game
            .world
            .get(object)
            .and_then(|o| o.current.as_ref())
            .is_some_and(|c| c.kind == kind);
        let column = if same { "AddBehaviorSelf" } else { "AddBehavior" };
        self.game
            .tables
            .and_then(|d| d.m2da_int(TABLE_COMMANDS, column, kind, ""))
            .unwrap_or(ADD_APPEND)
    }

    /// `QueueCommand`'s PLAYER_COMMAND_ADDED (0x0073CD10, `0073cd57 MOV EAX,[EBP+0x10] / TEST EAX,EAX / JZ 0x0073cdd6`, the
    /// player-issued word): [`player_command_event`] run at once on the object's script (`RunEventScript` at 0x0073CDD1,
    /// [`Functions::run_event_script`]), before the add behaviour's clear.
    pub(crate) fn player_command_added(&mut self, object: u32, kind: i32) {
        self.run_event_script(object, player_command_event(object, kind));
    }

    /// `CCObject::QueueCommand`'s clear (0x0073CD10, read 2026-11-06), before the command is added: the add behaviour
    /// ([`Self::add_behaviour`]) 1 is `ClearAllCommands(0, 0)`, a soft clear; 2 `ClearAllCommands(1, 0)`, a hard one; 3 a hard
    /// clear for a creature whose new command's object 0 is not its attack target (the combat data's +4; decompiled:
    /// `if (creature != 0 && param_4 == 3) local_10 = GetObject(0) != *(*(creature + 0xc60) + 4)`, 0x0073CE39..0x0073CE56),
    /// else, and for anything not a creature, a soft one; any other value nothing.
    pub(crate) fn apply_add_behaviour(&mut self, object: u32, command: &CommandData, overridden: i32) {
        let hard = match self.add_behaviour(object, command.kind, overridden) {
            ADD_SOFT_CLEAR => false,
            ADD_HARD_CLEAR => true,
            ADD_BY_TARGET => self
                .game
                .world
                .get(object)
                .filter(|o| o.kind == crate::world::state::object::ObjectType::Creature)
                .is_some_and(|o| {
                    let target = o.creature.combat.attack_target().unwrap_or(OBJECT_INVALID);
                    command.objects.first().copied().unwrap_or(OBJECT_INVALID) != target
                }),
            _ => return,
        };
        self.clear(object, hard);
    }
}

/// EVENT_TYPE_PLAYER_COMMAND_ADDED (94, `0073cd94 MOV dword ptr [EAX+0x20],0x5e`) for a player's command of `kind`: creator the
/// object, object 0 the object, int 0 the command's type (0x0073CD9B..0x0073CDC5).
pub(crate) fn player_command_event(object: u32, kind: i32) -> crate::scripting::events::EventData {
    let mut event = crate::scripting::events::EventData::new(PLAYER_COMMAND_ADDED);
    event.creator = object;
    event.target = object;
    event.objects = vec![object];
    event.ints = vec![kind];
    event
}

/// A command queued at the front with an add behaviour given, as the engine's own `QueueNewCommand` does it (`0x0073D000`, then
/// `QueueCommand` `0x0073CD10`): the behaviour's clear first, by the same `ClearAllCommands` the scripts' commands go through
/// (`Functions::clear`: soft 1, hard 2; static commands stay), then the command in front. The evade's (`0x0073D150`: front, not
/// static, override 2) is one. With no game data an override of -1 reads no row (0, nothing cleared); a caller whose exe
/// passes -1 queues through [`queue_new_command`] with the data. False where there is no such object.
pub fn queue_command_front(world: &mut World, object: u32, command: CommandData, behaviour: i32) -> bool {
    world.with_installed_tables(|f| queue_new_command(f, object, command, behaviour, true))
}

/// A command queued at the back with an add behaviour given, as `QueueNewCommand` (`0x0073D000`) with front 0 does it: the
/// behaviour's clear first, then the command at the back (see [`queue_command_front`]). False where there is no such object.
pub fn queue_command_back(world: &mut World, object: u32, command: CommandData, behaviour: i32) -> bool {
    world.with_installed_tables(|f| queue_new_command(f, object, command, behaviour, false))
}

/// The player's order of `kind`, as `CCObject::QueuePlayerCommand` (0x0073D060) queues it: `QueueNewCommand(type, params,
/// front, static 0, player issued 1, override -1)` (`0073d068 PUSH 0x1 / PUSH -0x1 / PUSH 0x1 / PUSH 0x0 / PUSH EAX`) marks it
/// the player's (+0x10, `player_issued`) and hands it to `QueueCommand` (0x0073CD10) with the override -1, so commands.gda's
/// add behaviour of its type, read through `f.data`, is applied before it goes in the queue ([`queue_new_command`]). An ability
/// order (`Orders::UseAbility` 0x007F6690; row 25, Use Ability) so hard-clears what the creature was doing, the Wait the party's
/// AI gives an idle controlled creature among it (`AI_SetPartyAllowedToAttack`, ai_main_h_2.nss:3357-3378), and behind an
/// ability under way soft-clears the queue and waits for it (DAOLib 09f508f dev/PARTY.md, "The order clears what the creature is
/// doing"); `Orders::Attack` (0x007F6410) passes front 1, its row 1 soft-clearing. PLAYER_COMMAND_ADDED (94) is raised ahead of
/// the clear. False where there is no such object.
pub fn queue_player_command(f: &mut Functions<'_>, object: u32, mut command: CommandData, front: bool) -> bool {
    command.player_issued = true;
    queue_new_command(f, object, command, -1, front)
}

/// A test fixture of commands.gda's (table 94) add behaviour columns, the install's 43 rows as Ghilana reads them (core's
/// 2da.erf, commands.gda): AddBehavior and AddBehaviorSelf both 2 for rows 9, 10, 18, 20, 21, 22, 32, 33, 37, 38 and 40; 2 and
/// 1 for rows 25 and 31; 0 for row 0; 1 for every other.
#[cfg(test)]
pub(crate) struct CommandsGda;

#[cfg(test)]
impl crate::world::game::Data for CommandsGda {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        if table != TABLE_COMMANDS || !(0..=42).contains(&row) {
            return None;
        }
        let (add, own) = match row {
            0 => (0, 0),
            9 | 10 | 18 | 20 | 21 | 22 | 32 | 33 | 37 | 38 | 40 => (2, 2),
            25 | 31 => (2, 1),
            _ => (1, 1),
        };
        match column {
            "AddBehavior" => Some(add),
            "AddBehaviorSelf" => Some(own),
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

/// `CCObject::QueueNewCommand` (0x0073D000): the command made new, with a new id (`player_issued` its fifth argument), and
/// handed to [`queue_command`]. False where there is no such object.
pub fn queue_new_command(
    f: &mut Functions<'_>,
    object: u32,
    mut command: CommandData,
    behaviour: i32,
    front: bool,
) -> bool {
    if f.game.world.get(object).is_none() {
        return false;
    }
    command.id = f.game.world.next_command_id();
    queue_command(f, object, command, behaviour, front)
}

/// `CCObject::QueueCommand` (0x0073CD10): the command filed as it is, its id kept. A player's (`player_issued`, its +0x10)
/// raises PLAYER_COMMAND_ADDED first (0x0073CD57..0x0073CDD1, at once on the object's script:
/// [`Functions::player_command_added`]); then the add behaviour's clear (`behaviour` -1: commands.gda's row through `f.data`,
/// [`Functions::apply_add_behaviour`]); then the command in front (`0073ce90 CMP [ESP+0x2c],0x1 / JNZ`, the push front
/// 0x0073CCD0) or at the back. True once queued (`MOV EAX, 0x1` at 0x0073CEF8); false where there is no such object.
pub(crate) fn queue_command(
    f: &mut Functions<'_>,
    object: u32,
    command: CommandData,
    behaviour: i32,
    front: bool,
) -> bool {
    if f.game.world.get(object).is_none() {
        return false;
    }
    if command.player_issued {
        f.player_command_added(object, command.kind);
    }
    f.apply_add_behaviour(object, &command, behaviour);
    let Some(o) = f.game.world.get_mut(object) else {
        return false;
    };
    let ability = (command.kind == USE_ABILITY && o.kind == crate::world::state::object::ObjectType::Creature)
        .then(|| command.ints.first().copied().unwrap_or(0));
    if front {
        o.commands.push_front(command);
    } else {
        o.commands.push_back(command);
    }
    if let Some(ability) = ability {
        f.queued_ability_check(object, ability); // CALL 0x0073CEF3
    }
    true
}

/// The command-clearing contracts (`CCObject::ClearCurrentCommand` 0x0073C730, through its callers): which command under
/// way a script's or the engine's clear ends, and the COMMAND_COMPLETE (36) the object's script then receives.
#[cfg(test)]
mod commands_tests {
    use crate::math::Vec3;
    use crate::scripting::commands::names::{ENGINE_APPLY_EFFECT_ON_OBJECT, GET_REMAINING_COOLDOWN, SET_COOLDOWN};
    use crate::test_support::{call, creature, world};
    use crate::{
        game::commands::{ATTACK, CommandData},
        world::World,
    };

    /// `SetCooldown` (0x0066A150, command 194) with 3 arguments pops no tag (`0066a1e6 CMP argc,4 / JL`), and
    /// `GetRemainingCooldown` (0x0066A280, command 195) with 2 pops none (`0066a2fc CMP argc,3 / JL`): the empty tag.
    #[test]
    fn set_cooldown_0x0066a150_and_get_remaining_cooldown_0x0066a280_take_an_empty_tag_when_short() {
        use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
        let (mut w, _) = world();
        let hero = w.hero();
        // The creature's own ability: its entry is the one under the empty tag, which the short calls pass.
        w.get_mut(hero)
            .unwrap()
            .abilities
            .give(crate::game::abilities::held::AbilityType::Talent, 1);
        assert_eq!(call(&mut w, hero, SET_COOLDOWN, &[O(hero), I(1), F(5.0)]), []);
        assert_eq!(call(&mut w, hero, GET_REMAINING_COOLDOWN, &[O(hero), I(1)]), [F(5.0)]);
    }

    /// `SetCooldown` (0x0066A150, command 194) reaches `CooldownManager::SetCooldown` 0x0071D630 (CALL at 0x0066A247), which
    /// writes only an entry that exists: the ability's own (an empty tag) for a creature that has it, or an item ability's
    /// under the tag of the item it was given with; another item tag, or an ability the creature lacks, keeps no cooldown.
    #[test]
    fn set_cooldown_0x0066a150_writes_only_an_existing_entry() {
        use crate::scripting::value::Value::{Float as F, Int as I, Object as O, String as S};
        use crate::world::state::object::ObjectType;
        let (mut w, _) = world();
        let hero = w.hero();
        assert_eq!(w.get(hero).unwrap().kind, ObjectType::Creature);
        w.get_mut(hero)
            .unwrap()
            .abilities
            .give(crate::game::abilities::held::AbilityType::Talent, 10);
        let ring = w.add(
            ObjectType::Item,
            "ring",
            "ring",
            crate::scripting::value::OBJECT_INVALID,
            crate::math::Vec3::ZERO,
        );
        crate::scripting::delivery::functions(&mut w).add_ability(
            hero,
            20,
            Some(ring),
            crate::game::abilities::giving::Acquisition::Live,
        );
        let set = |w: &mut crate::world::World, ability: i32, tag: &str| {
            call(w, hero, SET_COOLDOWN, &[O(hero), I(ability), F(5.0), S(tag.into())]);
            call(w, hero, GET_REMAINING_COOLDOWN, &[O(hero), I(ability), S(tag.into())])
        };
        assert_eq!(set(&mut w, 10, ""), [F(5.0)], "the creature's own ability");
        assert_eq!(set(&mut w, 11, ""), [F(0.0)], "an ability it does not have");
        assert_eq!(set(&mut w, 20, "ring"), [F(5.0)], "an item ability's instance");
        assert_eq!(set(&mut w, 20, "belt"), [F(0.0)], "an item tag with no instance");
    }

    /// `SetCooldown` (0x0066A150) pops the object (0x0066A191), the ability (0x0066A1AD), the seconds (0x0066A1C7) and
    /// the tag (0x0066A1F3) in that order, and pushes nothing (`XOR EAX,EAX` at 0x0066A25D, no StackPush).
    #[test]
    fn set_cooldown_0x0066a150_pops_object_ability_seconds_tag_and_pushes_nothing() {
        use crate::scripting::value::Value::{Float as F, Int as I, Object as O, String as S};
        let (mut w, _) = world();
        let hero = w.hero();
        w.get_mut(hero)
            .unwrap()
            .abilities
            .give(crate::game::abilities::held::AbilityType::Talent, 3);
        assert_eq!(
            call(&mut w, hero, SET_COOLDOWN, &[O(hero), I(3), F(7.5), S("".into())]),
            []
        );
        assert_eq!(
            call(&mut w, hero, GET_REMAINING_COOLDOWN, &[O(hero), I(3), S("".into())]),
            [F(7.5)]
        );
    }

    /// `SetCooldown` (0x0066A150): an object that is no creature (`GetCreatureById` 0x005D58C0 answers 0, `JZ` at
    /// 0x0066A226) reaches no `CCCreatureStats::SetCooldown`, so it keeps no cooldown even with the ability on it.
    #[test]
    fn set_cooldown_0x0066a150_sets_nothing_on_an_object_that_is_no_creature() {
        use crate::scripting::value::Value::{Float as F, Int as I, Object as O, String as S};
        let (mut w, area) = world();
        let hero = w.hero();
        let p = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "p",
            "p",
            area,
            Vec3::ZERO,
        );
        w.get_mut(p)
            .unwrap()
            .abilities
            .give(crate::game::abilities::held::AbilityType::Talent, 1);
        assert_eq!(
            call(&mut w, hero, SET_COOLDOWN, &[O(p), I(1), F(5.0), S("".into())]),
            []
        );
        assert_eq!(w.get(p).unwrap().abilities.cooldowns().remaining(1, ""), 0.0);
    }

    /// `EffectsManager::ApplyEffectType2` (0x007A01A0, 0x007A01CD): the type 2 effect's visual starts only with the LootShimmer
    /// option on; its own int 0 is written the row 0x47B either way (`MOV ECX,ESI` at 0x007A01B3: the effect's arrays, not the
    /// engine's), whatever the script gave there, and the visual made copies it into engine int 2 (0x007A00EA..0x007A00F5)
    /// and is handed to the host.
    #[test]
    fn apply_effect_type_2_0x007a01a0_starts_its_visual_only_with_loot_shimmer_on() {
        use crate::scripting::value::Value::{Engine as E, Float, Int, Object};
        let (mut w, area) = world();
        let hero = w.hero();
        let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        let shown = |w: &mut World, on: bool| {
            w.interface.loot_shimmer = on;
            let id = w.keep(crate::world::state::engine_structures::EngineData::Effect(
                crate::game::effects::EffectData {
                    kind: 2,
                    script: crate::game::effects::Arguments {
                        ints: vec![77],
                        ..crate::game::effects::Arguments::default()
                    },
                    ..Default::default()
                },
            ));
            let effect = E(crate::scripting::value::Engine { kind: 0x13, id });
            call(
                w,
                hero,
                ENGINE_APPLY_EFFECT_ON_OBJECT,
                &[Int(1), effect, Object(c), Float(0.0), Object(hero), Int(0)],
            );
            let e = w
                .get(c)
                .unwrap()
                .effects
                .iter()
                .rev()
                .find(|e| e.kind == 2)
                .unwrap()
                .clone();
            assert_eq!(e.script.ints.first(), Some(&SHIMMER_ROW));
            let handed = {
                let shown = w.visuals.shown();
                w.visuals.forget_shown();
                shown
            };
            (
                e.engine.ints.get(2).copied().unwrap_or(0),
                handed == [(c, e.id, SHIMMER_ROW)],
            )
        };
        use crate::game::effects::shimmer::SHIMMER_ROW;
        assert_eq!(shown(&mut w, false), (0, false));
        assert_eq!(shown(&mut w, true), (SHIMMER_ROW, true));
    }

    /// `CooldownManager::SetCooldown` (0x0071D630): a time under 0 is stored as 0 (`0071D66E JP` keeps what is not under 0).
    #[test]
    fn set_cooldown_0x0071d630_stores_a_negative_time_as_0() {
        use crate::scripting::value::Value::{Float as F, Int as I, Object as O, String as S};
        let (mut w, _) = world();
        let hero = w.hero();
        w.get_mut(hero)
            .unwrap()
            .abilities
            .give(crate::game::abilities::held::AbilityType::Talent, 7);
        call(&mut w, hero, SET_COOLDOWN, &[O(hero), I(7), F(5.0), S("".into())]);
        assert_eq!(
            call(&mut w, hero, GET_REMAINING_COOLDOWN, &[O(hero), I(7), S("".into())]),
            [F(5.0)]
        );
        call(&mut w, hero, SET_COOLDOWN, &[O(hero), I(7), F(-3.0), S("".into())]);
        assert_eq!(
            call(&mut w, hero, GET_REMAINING_COOLDOWN, &[O(hero), I(7), S("".into())]),
            [F(0.0)]
        );
    }

    /// `CCCreature::PlayMissEvadeReaction` (0x006AAE20) counts the attacker's waiting commands (the list at +0x2CC, size +0x2D4,
    /// 0x006AAEC6): `StartNextCommand` (0x0073C7D0) pops the head into the command under way, so an attacker mid-attack with nothing
    /// queued after it counts 0 and the idle target may evade; one more queued behind it counts 1 and the target may not.
    #[test]
    fn play_miss_evade_reaction_0x006aae20_counts_only_the_waiting_commands() {
        use crate::game::performing::{evade_allowed, waiting_commands};
        let (mut w, area) = world();
        let attacker = creature(&mut w, area, 0, Vec3::ZERO);
        let attack = || CommandData {
            kind: ATTACK,
            ..CommandData::default()
        };
        w.add_command(attacker, attack());
        assert_eq!(waiting_commands(&w, attacker), 1);
        w.start_next(attacker, None);
        assert!(w.get(attacker).unwrap().current.is_some());
        assert_eq!(waiting_commands(&w, attacker), 0);
        assert!(evade_allowed(None, waiting_commands(&w, attacker), false));
        w.add_command(attacker, attack());
        assert!(!evade_allowed(None, waiting_commands(&w, attacker), false));
    }

    /// `CCCreature::PlayMissEvadeReaction` (0x006AAE20): 176 on an even rand() and 181 on an odd one, whatever the clips
    /// (0x006AAFBA to 0x006AAFD2); the facing test takes the 3-D way to the attacker normalised, then `Vector3::AngleBetween` on the
    /// ground against the orientation vector, so a height difference alone does not refuse, and an attacker on the target's own
    /// spot is at (1, 0, 0).
    #[test]
    fn play_miss_evade_reaction_0x006aae20_draws_the_row_by_parity_and_faces_on_the_ground() {
        use crate::game::performing::{evade_faces, evade_row};
        /// Fixture: rand() draws, one even and one odd.
        const EVEN: u32 = 4;
        /// Fixture: an odd rand() draw.
        const ODD: u32 = 7;
        /// Fixture: an attacker straight ahead of a target facing north, and well above it.
        const AHEAD_ABOVE: Vec3 = Vec3::new(0.0, 2.0, 3.0);
        /// Fixture: an attacker 45 degrees off to the side.
        const AT_45: Vec3 = Vec3::new(2.0, 2.0, 0.0);
        use crate::game::performing::{EVADE_V1, EVADE_V2};
        assert_eq!((evade_row(EVEN), evade_row(ODD)), (EVADE_V2, EVADE_V1));
        let north = Vec3::new(0.0, 1.0, 0.0);
        // Straight ahead and well above: the angle on the ground is 0.
        assert!(evade_faces(Vec3::ZERO, AHEAD_ABOVE, north));
        // 45 degrees off to the side refuses.
        assert!(!evade_faces(Vec3::ZERO, AT_45, north));
        // On the target's spot the way is (1, 0, 0): 90 degrees from north, so refused; from east, faced.
        assert!(!evade_faces(Vec3::ZERO, Vec3::ZERO, north));
        assert!(evade_faces(Vec3::ZERO, Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0)));
    }
}
