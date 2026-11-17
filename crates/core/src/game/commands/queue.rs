//! An object's command queue: commands added by their behaviour, started, stepped, completed, cleared and restored.

use super::{
    ATTACK, CLEARED, COMMAND_COMPLETE, CommandData, DRIVE, EQUIP_ITEM, EXECUTE_EFFECT, FLAG_DEACTIVATE, FLY,
    MOVE_TO_LOCATION, MOVE_TO_OBJECT, MOVE_TO_POINTS, PATH_ACTION_REQUIRED, PLAY_ANIMATION, PLAYER_COMMAND_ADDED,
    SHEATHING, START_CONVERSATION, SUCCESSFUL, SWITCH_WEAPON_SETS, Subaction, TURN, UNEQUIP_ITEM, USE_ABILITY, WAIT,
};
use crate::scripting::commands::Functions;
use crate::scripting::events::{EventData, Queued};
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// commands.gda's number among the m2da tables.
pub(crate) const TABLE_COMMANDS: i32 = 94;

/// The commands whose start adds no sub-action for an object, so that the exe completes them with
/// COMMAND_RESULT_SUCCESS on the next step, having done nothing (commands.md, "Running a command":
/// `StartNextCommand` 0x0073C7D0 ignores the start's answer, and `StepCommands` 0x0073D320 ends a
/// command with no sub-actions as a success): CommandEquipItem and CommandUnequipItem always (their
/// start, 0x007421D0, is `mov eax,1`); a move to an object that is not there (0x00746F00); and a
/// move through places, a fly, a sheathing, a weapon switch, an ExecuteEffect or a conversation (0x007452A0) by anything
/// not a creature; a move to a
/// location by anything not a creature (its start 0x00745630 adds sub-actions only through the
/// object's creature cast, lib-agent-2's reading: its bDeactivateAtEnd never read).
/// Whether a command's end drops the creature's walk (`CCCreature::DropWalk` 0x006A2A20, the path cleared and state 0): the move
/// ends (`Commands::MoveToLocationEnd` 0x00746D60, `MoveToPointsEnd` 0x00746DC0, `MoveToObjectEnd` 0x00746DD0, also the
/// drive's) when the status is not success (the command's +0x50, 1). `TurnEnd` (0x00746E10) counts always: it calls no
/// `DropWalk`, but its own `SetState(0)` (0x00746E52, `MovementController::turn_end` through `World::command_ends`) leaves no
/// stop clip to ask, so the carrier letting a cleared turn go drops the walk and does not stop it.
fn drops_walk(kind: i32, status: i32) -> bool {
    match kind {
        MOVE_TO_LOCATION | MOVE_TO_POINTS | MOVE_TO_OBJECT | DRIVE => status != SUCCESSFUL,
        TURN => true,
        _ => false,
    }
}

fn starts_empty(world: &World, object: u32, c: &CommandData) -> bool {
    let creature = world
        .get(object)
        .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature);
    match c.kind {
        EQUIP_ITEM | UNEQUIP_ITEM => true,
        MOVE_TO_OBJECT => !creature || c.objects.first().is_none_or(|&t| world.get(t).is_none()),
        // ExecuteEffect's start (0x00742B70) adds sub-action 51 only through the object's creature cast (its slot 0x10).
        // The drive's start (`Commands::DriveStart` 0x00745870) adds sub-action 16 only through the object's creature cast.
        // A conversation's start (`Commands::StartConversationStart` 0x007452A0) casts the speaker (slot 0x10, 0x007452E6)
        // and, given none, jumps past every sub-action (0x00745309 `JZ 0x00745606`).
        // A move through places' start (`Commands::MoveToPointsStart` 0x007457C0) adds sub-action 52 only through the object's
        // creature cast (slot 0x10, `JZ` at 0x007457F7) and answers 1 either way.
        MOVE_TO_LOCATION
        | START_CONVERSATION
        | MOVE_TO_POINTS
        | FLY
        | SHEATHING
        | SWITCH_WEAPON_SETS
        | EXECUTE_EFFECT
        | crate::ai::drive::DRIVE => !creature,
        _ => false,
    }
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

/// Whether a command's running step gives way to a soft clear (its sub-action's byte +4 is 0).
/// A script's PlayAnimation's (sub-action 37, its byte +4 set where the command's flag 7 is not,
/// which no script sets: 0x00744870, lib-agent-2-playanim.md) does not. The start handlers 0x00742950 (wait), 0x00745630,
/// 0x00746F00, 0x007457C0 and 0x00742FD0 (the moves) each set the sub-action's byte +4 = 0 (DAOLib dev/script_commands/
/// commands.md), so a wait and a move give way. An ExecuteEffect gives way too: its start (`Commands::ExecuteEffectStart`
/// 0x00742B70) adds sub-action 51 with byte +4 0 (`PUSH 0x0` at 0x00742BEB, `AddSubAction` 0x0073D4D0 storing it at +4),
/// and its handler (`CSSubActionHandler::ExecuteEffect` 0x007AAC10) writes no byte +4; a 32 is queued static
/// (`CCObject::QueueExecuteEffect` 0x00695F20), which a soft clear does not reach (0x0073C759) whatever its byte. A Sheathing
/// gives way while its wait runs (`Object::sheathing_wait`, 0x007429F0), not once its draw or sheathe has begun (`PUSH 0x1` at
/// 0x00742A99). Left: the other starts each add their first sub-action with byte +4 0 too (`TurnStart` 0x00742254,
/// `AttackStart` 0x007431E3, `UseAbilityStart` 0x00744468), save `SwitchWeaponSetsStart`'s (`PUSH 0x1` at 0x007435ED); their
/// handlers' later sub-actions, which a soft clear reads at the front once added, are not modelled here, so those commands
/// are kept running as before.
fn interruptible(c: &CommandData) -> bool {
    matches!(c.kind, WAIT | MOVE_TO_LOCATION | MOVE_TO_OBJECT | MOVE_TO_POINTS | EXECUTE_EFFECT)
        // The idle twitch's PlayAnimation sets flag 7, which makes the sub-action's byte +4 0 (UpdateIdleTwitch 0x006AB6E0).
        || (c.kind == PLAY_ANIMATION && c.flag(PLAY_INTERRUPTIBLE_FLAG))
}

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
    if crate::game::effects::effects_flags(world, data, object)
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
    /// `StartNextCommand` 0x0073C7D0, after its head has ended the finished one). A command whose
    /// start adds no sub-action for the object (`starts_empty`) is made current with none, so it
    /// ends with COMMAND_SUCCESSFUL at the next step (DAOLib dev/script_commands/commands.md, "A start
    /// handler that adds no sub-actions"), and None is answered.
    /// The command made current is `CSCommandHandler::Start`'s (0x00742DA0): it files the command as the object's first, tells the
    /// object its type, and runs the type's start handler.
    pub fn start_next(&mut self, object: u32) -> Option<&CommandData> {
        // An end whose event was not delivered yet lets go its records before the next command writes its own.
        self.finish_ends(object);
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
            if starts_empty(self, object, &next) {
                let step = self.step;
                let o = self.get_mut(object)?;
                o.finished = Some((next.id, step));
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
                o.creature.attack_target = Some(t);
            }
            o.deactivating |= pending;
            let execute_effect = next.kind == crate::game::commands::EXECUTE_EFFECT;
            if next.kind == DRIVE {
                crate::ai::drive::drive_start(self, object, &mut next);
            }
            let o = self.get_mut(object)?;
            o.current = Some(next);
            if execute_effect {
                crate::game::effects::death::death_command_started(self, object);
            }
        }
        self.get(object)?.current.as_ref()
    }

    /// The next step with no scripts to run (a test, a host without them): `World::step` moved on and the finished
    /// commands ended (`events::end_finished_command`), their COMMAND_COMPLETEs left queued.
    pub fn advance_step(&mut self) {
        self.step += 1;
        let mut done = crate::scripting::events::Dispatched::default();
        for id in self.update_order() {
            crate::scripting::events::end_finished_command(self, None, None, id, &mut done);
        }
    }

    /// Whether the object's current command has all its sub-actions done (`complete` with COMMAND_SUCCESSFUL, or a start
    /// that added none) and waits for its next step to end it.
    pub fn finished(&self, object: u32) -> bool {
        self.get(object).is_some_and(|o| {
            o.current
                .as_ref()
                .is_some_and(|c| o.finished.is_some_and(|(id, _)| id == c.id))
        })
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
    /// no sub-action left (its record's +0x14 == 0), finished at an earlier step, is taken off for its end with
    /// success. The step runs only for an active object (its byte +0x2C5, tested at the function's head) whose update
    /// runs (`update_held`: CCCreature::Update, 0x006BE958 its last call, returns early for a conversation's frozen and
    /// in a held world; every object kind's update, slot 87, calls it: CCPlaceable 0x0074DA40, CCItem 0x00752B40,
    /// CCTrigger 0x00798DB0, CCAreaOfEffectObject 0x007E4AF0), so a finished command of an inactive or held object stays current until its update runs again.
    pub(crate) fn take_finished(&mut self, object: u32) -> Option<CommandData> {
        let step = self.step;
        let held = self.update_skipped(object);
        let o = self.get_mut(object)?;
        let (id, at) = o.finished?;
        if !o.active || held || at >= step || o.current.as_ref().map(|c| c.id) != Some(id) {
            return None;
        }
        o.finished = None;
        o.current.take()
    }

    /// A host's own add of a player's command with no script runner at hand ([`World::add_command`]): PLAYER_COMMAND_ADDED
    /// ([`player_command_event`]) delivered by the dispatcher, due now.
    pub(crate) fn player_command_added(&mut self, object: u32, kind: i32) {
        let at = self.now;
        self.queue(crate::scripting::events::Queued {
            at,
            event: player_command_event(object, kind),
            script: None,
        });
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
        match self.get_mut(object) {
            Some(o) => {
                let ability = (command.kind == USE_ABILITY
                    && o.kind == crate::world::state::object::ObjectType::Creature)
                    .then(|| command.ints.first().copied().unwrap_or(0));
                o.commands.push_back(command);
                if let Some(ability) = ability {
                    self.queued_abilities.push((object, ability));
                }
                true
            }
            None => false,
        }
    }

    /// A saved game's load puts an object's saved commands back (the common object read, 0x00698ED0, only on a saved
    /// game's load: DAOLib dev/SAVES.md :92). The queue is appended in order, each command with a new id (the saved id
    /// is never read: 0x00744DF0), none started. The command that was under way (the action queue's, never in the
    /// queue: :98) goes back as `current` with its sub-actions where they were (0x00747100: raw, the start handler not
    /// called), for the host to resume from them (`Object::resumed`). The two are read apart (0x00747199: the 0x415A list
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
        let step = self.step;
        let Some(o) = self.get_mut(object) else { return false };
        let mut give = |mut c: CommandData| {
            c.id = ids.remove(0);
            c
        };
        o.current = current.map(&mut give);
        o.commands = queue.into_iter().map(&mut give).collect();
        // A command saved with no sub-action left (its own finished one, or one whose last answered 1 before the save) is
        // ended by the object's first step, as StepCommands' head ends it (0x0073D360): finished before this step.
        o.finished = None;
        if let (Some(c), Some([])) = (o.current.as_ref(), resume.as_deref()) {
            o.finished = Some((c.id, step.saturating_sub(1)));
            o.resumed = None;
        } else {
            o.resumed = resume;
        }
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
            o.creature.attack_target = Some(t);
        }
        true
    }

    /// The other writers of a creature's combat data +4 (GetAttackTarget; DAOLib dev note on the attack target, read in the
    /// exe): the UseAbility step (0x00743F50, store 0x00744204) once its checks pass, the target object or none for a
    /// ground-target ability, and a self-cast keeps the old value.
    pub fn ability_target_written(&mut self, user: u32, target: u32) {
        if target == user {
            return;
        }
        let target = Some(target).filter(|&t| self.get(t).is_some());
        if let Some(o) = self
            .get_mut(user)
            .filter(|o| o.kind == crate::world::state::object::ObjectType::Creature)
        {
            o.creature.attack_target = target;
        }
    }

    /// The end of a UseAbility (0x00746BA0, store 0x00746D32): a creature of the party (byte +0xC95) that is not in the
    /// combat state is left with no target.
    pub fn ability_target_ended(&mut self, user: u32) {
        let out_of_combat = self
            .get(user)
            .is_some_and(|o| o.state.get("combat_state").copied().unwrap_or(0) != 1);
        if out_of_combat
            && crate::game::creature_update::party_byte(self, user)
            && let Some(o) = self.get_mut(user)
        {
            o.creature.attack_target = None;
        }
    }

    /// The combat record's method (`CCCombatData::ClearTargetIfGone` 0x007C3490, called from `CCCreature::Update` at
    /// 0x006BE7FF, in the statue block; it writes [this+4] = -1 at 0x007C34B2) for one creature at its turn: a target that
    /// is gone or dead (`ForScript_IsDead` == 1) is put back to none, called where the creature's turn runs its statue block
    /// (0x006BE805; `Turn::statue_block`: a statue, a non-combatant or a creature whose update does not run keeps its
    /// target). A target killed by an earlier creature's update this frame is cleared at this one's.
    pub fn clear_target_if_gone(&mut self, id: u32) {
        let gone = self
            .get(id)
            .and_then(|o| {
                o.creature
                    .attack_target
                    .filter(|_| o.kind == crate::world::state::object::ObjectType::Creature)
            })
            .is_some_and(|t| self.get(t).is_none() || self.is_dead(t));
        if gone && let Some(o) = self.get_mut(id) {
            o.creature.attack_target = None;
        }
    }

    /// [`World::clear_target_if_gone`] for every creature in the pass's order so far, then the rest by id: what a test runs in
    /// place of the whole loop ([`crate::world_update`]).
    #[cfg(test)]
    pub(crate) fn validate_attack_targets(&mut self) {
        for id in self.update_order() {
            if crate::frame::turn_of(self, id).is_some_and(|t| t.statue_block) {
                self.clear_target_if_gone(id);
            }
        }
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
    pub fn complete(&mut self, object: u32, status: i32) {
        if status == SUCCESSFUL {
            let step = self.step;
            // A command finished already keeps the step that finished it.
            if let Some(o) = self.get_mut(object)
                && let Some(id) = o.current.as_ref().map(|c| c.id)
                && o.finished.is_none_or(|(done, _)| done != id)
            {
                o.finished = Some((id, step));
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
    /// `a4` 1 (0x0073C776), or when its front sub-action's byte +4 is 0 (0x0073C77F, [`interruptible`]). The callers:
    /// `ClearAllCommands(x, y)` passes (x, y) (0x0073C9C6), `ClearCurrentCommand`'s script handler (1, 0) (0x0065BF8A), and
    /// `RemoveCommand` (1, 0) (0x0073CA0D). Whether it was cleared.
    pub fn clear_current_command(&mut self, object: u32, a4: bool, a5: bool) -> bool {
        let Some(o) = self.get_mut(object) else { return false };
        let Some(c) = o.current.as_ref() else { return false };
        let candidate = !c.is_static || a5;
        let gives_way =
            a4 || o.finished.is_some_and(|(id, _)| id == c.id) || interruptible(c) || o.sheathing_wait == Some(c.id);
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
    /// The order against COMMAND_COMPLETE, which Paragon always queues: on arrival or failure
    /// (`immediate`) the exe runs the event at once, inside the end and before the deactivation,
    /// and the deactivation's clear then drops whatever the handler queued. Here the deactivation
    /// comes first and the handler runs later in the dispatch, so it sees the creature inactive
    /// (where the exe's sees it active with the mark, which `GetObjectActive` answers FALSE all the
    /// same) and the commands it queues are dropped after it runs (`deactivated_at_end`,
    /// events::dispatch); commands other scripts give it in between are kept, as they would come
    /// after the exe's deactivation. On a clear the exe queues the event and deactivates first, as
    /// here; whether it delivers that event to the creature now inactive is not read (here it is).
    /// `CSCommandHandler::End` (0x00742190) keeps the result and the extra and runs the type's end handler.
    pub(crate) fn command_ended(&mut self, object: u32, done: &CommandData, status: i32, immediate: bool) {
        // The deactivation pending (+0x421) is carried out by the end of a move (MoveToLocationEnd) or of a
        // PlayAnimation (`PlayAnimationEnd` 0x00746E80, the animated SetObjectActive(FALSE)'s command): each reads the byte
        // before `EndShared` and calls slot 0x140(0) after it.
        let pending = matches!(done.kind, MOVE_TO_LOCATION | MOVE_TO_POINTS | PLAY_ANIMATION)
            && self.get(object).is_some_and(|o| o.deactivating);
        self.command_completed(object, done, status, immediate);
        // An immediate end (the step's head, a failure: 0x0073D377, 0x0073D436) has its COMMAND_COMPLETE run at once inside
        // `SendCommandComplete` (0x00743DD0, +0x4C = 1), before the creature's records are reset (0x00746A0C onward): the
        // reset waits for the event's delivery ([`World::finish_end`]). A clear's event is queued, run after the reset. A
        // silent command sends none (0x007469EE), so its reset follows at once.
        if immediate && !done.silent {
            self.held_ends.push((object, done.clone()));
        } else {
            self.end_shared_creature(object, done);
        }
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
        // The handler whose commands the deactivation drops is the end's own COMMAND_COMPLETE's: a silent end sent none
        // (0x007469EE), so no later event of the same type and status is taken for it.
        if immediate && !done.silent {
            self.deactivated_at_end.insert(object, (done.kind, status));
        }
    }

    /// The end of `object`'s command of `kind` has had its COMMAND_COMPLETE delivered (the first held, as they ended): the
    /// shared end's creature part follows ([`World::end_shared_creature`]).
    pub(crate) fn finish_end(&mut self, object: u32, kind: i32) {
        if let Some(at) = self.held_ends.iter().position(|(o, c)| *o == object && c.kind == kind) {
            let (_, done) = self.held_ends.remove(at);
            self.end_shared_creature(object, &done);
        }
    }

    /// Every end of `object` still held, finished ([`World::finish_end`]).
    pub(crate) fn finish_ends(&mut self, object: u32) {
        while let Some(at) = self.held_ends.iter().position(|(o, _)| *o == object) {
            let (_, done) = self.held_ends.remove(at);
            self.end_shared_creature(object, &done);
        }
    }

    /// What the shared end does to a creature once COMMAND_COMPLETE is sent (`Commands::EndShared` 0x00746900,
    /// 0x00746A0C-0x00746AE8), at every command's end, whatever its kind and however it ended (DAOLib dev/TURN_BASED.md,
    /// "A soft ClearAllCommands mid-swing"; spells_combat.md, "Reset at every command's end"):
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
    pub(crate) fn end_shared_creature(&mut self, object: u32, done: &CommandData) {
        if self.get(object).is_none_or(|o| o.kind != ObjectType::Creature) {
            return;
        }
        if let Some(&target) = done.objects.first() {
            self.melee.release(object, Some(target));
        }
        if let Some(o) = self.get_mut(object) {
            o.creature.attack.end_command();
            // The root motion's ease and no-clip bytes (+0xE8..+0xEA) cleared: a swing's lunge is over.
            o.creature.lunging = false;
        }
        crate::game::combat::ability::reset_cast_record(self, object);
        // The loaded shot let go (0x00745D70): the look-at's byte cleared and what was queued handed to the projectile
        // manager to destroy (0x00745DB0), which is the host's.
        let destroyed = self
            .get_mut(object)
            .map(|o| o.creature.loaded.release_look_at_and_projectiles())
            .unwrap_or_default();
        self.removed_projectiles
            .extend(destroyed.into_iter().map(|id| (object, id)));
        // `Commands::AttackEnd` (0x00746B30) runs `CCCreature::ClearRootMotionFlags` (0x006A3CD0, at 0x00746B7E) for a creature,
        // whatever the status, before its `EndShared`: the root motion's end time zeroed with the flags.
        self.command_ends.push(crate::game::end_shared::CommandEnd {
            object,
            clear_root_motion_flags: done.kind == crate::game::commands::ATTACK,
            // `Commands::TurnEnd` (0x00746E10) for an object whose creature cast (slot +0x10, 0x00746E28) is not null: the
            // desired facing zeroed and state 0 before `EndShared` (0x00746E5E).
            turn_end: done.kind == TURN,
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
    ///
    /// Left: a failure's end (`World::complete` with a status other than success, 0x0073D436) has no scripts where it
    /// is called, the host's sub-actions, so its event is run by the next dispatch and not inside the end; the creature's
    /// reset waits for it all the same ([`World::finish_end`]).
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
            self.ability_target_ended(object);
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
        if drops_walk(done.kind, status)
            && self
                .get(object)
                .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature)
        {
            self.walk_drops.push(object);
        }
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
            self.queue(queued); // run at once: RunEventScript, CALL 0x00698960 at 0x00743EFA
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
        self.world.clear_all_commands_with(object, hard, false)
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
            .world
            .get(object)
            .and_then(|o| o.current.as_ref())
            .is_some_and(|c| c.kind == kind);
        let column = if same { "AddBehaviorSelf" } else { "AddBehavior" };
        self.data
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
                .world
                .get(object)
                .filter(|o| o.kind == crate::world::state::object::ObjectType::Creature)
                .is_some_and(|o| {
                    let target = o.creature.attack_target.unwrap_or(OBJECT_INVALID);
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
    queue_new_command(&mut Functions::new(world), object, command, behaviour, true)
}

/// A command queued at the back with an add behaviour given, as `QueueNewCommand` (`0x0073D000`) with front 0 does it: the
/// behaviour's clear first, then the command at the back (see [`queue_command_front`]). False where there is no such object.
pub fn queue_command_back(world: &mut World, object: u32, command: CommandData, behaviour: i32) -> bool {
    queue_new_command(&mut Functions::new(world), object, command, behaviour, false)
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
    if f.world.get(object).is_none() {
        return false;
    }
    command.id = f.world.next_command_id();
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
    if f.world.get(object).is_none() {
        return false;
    }
    if command.player_issued {
        f.player_command_added(object, command.kind);
    }
    f.apply_add_behaviour(object, &command, behaviour);
    let world = &mut *f.world;
    match world.get_mut(object) {
        Some(o) => {
            let ability = (command.kind == USE_ABILITY && o.kind == crate::world::state::object::ObjectType::Creature)
                .then(|| command.ints.first().copied().unwrap_or(0));
            if front {
                o.commands.push_front(command);
            } else {
                o.commands.push_back(command);
            }
            if let Some(ability) = ability {
                world.queued_abilities.push((object, ability));
            }
            true
        }
        None => false,
    }
}

/// The command-clearing contracts (`CCObject::ClearCurrentCommand` 0x0073C730, through its callers): which command under
/// way a script's or the engine's clear ends, and the COMMAND_COMPLETE (36) the object's script then receives.
#[cfg(test)]
mod commands_tests {
    use crate::math::Vec3;
    use crate::scripting::commands::names::{
        ADD_COMMAND, CLEAR_ALL_COMMANDS, CLEAR_CURRENT_COMMAND, COMMAND_WAIT, ENGINE_APPLY_EFFECT_ON_OBJECT,
        GET_REMAINING_COOLDOWN, SET_COOLDOWN, SET_OBJECT_ACTIVE,
    };
    use crate::scripting::value::Value::{Int as I, Object as O};
    use crate::test_support::{call, creature, events, world};
    use crate::{
        game::{
            combat::attack::FAILED,
            commands::{
                ATTACK, CLEARED, COMMAND_COMPLETE, CommandData, EXECUTE_EFFECT, SUCCESSFUL, USE_ABILITY, WAIT,
                current_command_type,
            },
        },
        world::World,
    };

    /// `GetCurrentCommandType` (0x0073C600) reads the command under way alone (the first word of the object's
    /// `CurrentActionQueue`, +0x2DC, which `CSCommandHandler::Start` 0x00742DA0 writes): a creature with an attack queued
    /// (the list at +0x2CC) and none begun answers 0 until its own step starts it (`StartNextCommand` 0x0073C7D0), and
    /// ATTACK from then.
    #[test]
    fn get_current_command_type_0x0073c600_answers_0_for_a_command_queued_and_not_begun() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        assert_eq!(current_command_type(&w, c), 0);
        w.get_mut(c).unwrap().commands.push_back(CommandData {
            kind: ATTACK,
            ..CommandData::default()
        });
        assert!(w.get(c).unwrap().current.is_none());
        assert_eq!(current_command_type(&w, c), 0);
        let begun = w.get_mut(c).unwrap().commands.pop_front();
        w.get_mut(c).unwrap().current = begun;
        assert_eq!(current_command_type(&w, c), ATTACK);
    }

    /// `Commands::FlyEnd` (0x00747330): a flight's end, however it ends, gives the creature its controller back
    /// (`EnableControllerCollision` 0x006A0E10: the interaction count 1, the manual placement ended and the creature snapped to
    /// the ground), which the flight's `DisableControllerCollision` (0x007A2F86) took.
    #[test]
    fn fly_end_0x00747330_switches_the_controller_collision_back_on() {
        for status in [FAILED, CLEARED] {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            w.add_command(
                c,
                CommandData {
                    kind: crate::game::commands::FLY,
                    ..CommandData::default()
                },
            );
            w.start_next(c);
            crate::ai::movement::disable_controller_collision(&mut w, c);
            if status == CLEARED {
                w.clear_all_commands(c);
            } else {
                w.complete(c, status);
            }
            let o = w.get(c).unwrap();
            assert_eq!(o.state.get(crate::ai::movement::INTERACTION_COUNT), Some(&1));
            assert!(!o.state.contains_key(crate::ai::movement::MANUAL_PLACEMENT));
            assert!(w.placement_snaps.contains(&c));
        }
    }

    /// `Commands::ExecuteEffectStart` (0x00742B70): a creature's 32 adds sub-action 51 (`AddSubAction(0x33)` at
    /// 0x00742BF4) and answers 1, so the begun command is under way, not finished at its start.
    #[test]
    fn execute_effect_start_0x00742b70_a_creature_has_its_32_under_way() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.add_command(
            c,
            CommandData {
                kind: EXECUTE_EFFECT,
                ..CommandData::default()
            },
        );
        w.start_next(c);
        assert!(!w.finished(c));
        assert_eq!(w.under_way(c).map(|q| q.kind), Some(EXECUTE_EFFECT));
        assert!(crate::game::effects::animation::executing_effect(&w, c));
    }

    /// `Commands::ExecuteEffectStart` (0x00742B70): an object whose creature cast (slot 0x10) is null adds nothing
    /// (0x00742BA1 `JZ` to 0x00742C12, answering 0), so its 32 is finished at its start and nothing carries it out.
    #[test]
    fn execute_effect_start_0x00742b70_a_non_creature_starts_empty() {
        let (mut w, area) = world();
        let p = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "p",
            "",
            area,
            Vec3::ZERO,
        );
        w.add_command(
            p,
            CommandData {
                kind: EXECUTE_EFFECT,
                ..CommandData::default()
            },
        );
        w.start_next(p);
        assert_eq!(w.get(p).unwrap().current.as_ref().map(|q| q.kind), Some(EXECUTE_EFFECT));
        assert!(w.finished(p));
        assert!(w.under_way(p).is_none());
        assert!(!crate::game::effects::animation::executing_effect(&w, p));
    }

    /// A creature with a flight under way, its end not yet run.
    fn flying() -> (World, u32) {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.add_command(
            c,
            CommandData {
                kind: crate::game::commands::FLY,
                ..CommandData::default()
            },
        );
        w.start_next(c);
        (w, c)
    }

    /// `CCCreature::EnableControllerCollision` 0x006A0E10, from `FlyEnd` (0x00747330): `SetControllerInteractionCount(1)`
    /// (CALL 0x0069EBB0 at 0x006A0E15) puts the count at exactly 1, whatever it was, 2 here as much as 0.
    #[test]
    fn enable_controller_collision_0x006a0e10_sets_the_count_to_one_whatever_it_was() {
        for before in [0, 2] {
            let (mut w, c) = flying();
            crate::ai::movement::set_controller_interaction_count(&mut w, c, before);
            w.complete(c, FAILED);
            let o = w.get(c).unwrap();
            assert_eq!(
                o.state.get(crate::ai::movement::INTERACTION_COUNT),
                Some(&1),
                "{before}"
            );
            assert!(crate::ai::movement::controller_included(o), "{before}");
        }
    }

    /// `CCCreature::EnableControllerCollision` 0x006A0E25: the creature's slot +0x178 (`EndManualPlacement` 0x006BA870) clears
    /// the manual placement a flight's `DisableControllerCollision` set and asks the creature snapped to the ground.
    #[test]
    fn enable_controller_collision_0x006a0e10_ends_the_manual_placement_with_a_snap() {
        let (mut w, c) = flying();
        crate::ai::movement::disable_controller_collision(&mut w, c);
        assert!(
            w.get(c)
                .unwrap()
                .state
                .contains_key(crate::ai::movement::MANUAL_PLACEMENT)
        );
        w.complete(c, FAILED);
        assert!(
            !w.get(c)
                .unwrap()
                .state
                .contains_key(crate::ai::movement::MANUAL_PLACEMENT)
        );
        assert_eq!(w.placement_snaps, [c]);
    }

    /// `CCCreature::EnableControllerCollision` 0x006A0E10: `EndManualPlacement` (0x006BA870) snaps only a creature whose
    /// +0x420 was set; one with no manual placement gets no snap, though its count still goes to 1.
    #[test]
    fn enable_controller_collision_0x006a0e10_snaps_nothing_without_a_manual_placement() {
        let (mut w, c) = flying();
        crate::ai::movement::set_controller_interaction_count(&mut w, c, 0);
        assert!(
            !w.get(c)
                .unwrap()
                .state
                .contains_key(crate::ai::movement::MANUAL_PLACEMENT)
        );
        w.complete(c, FAILED);
        assert!(w.placement_snaps.is_empty());
        assert_eq!(
            w.get(c).unwrap().state.get(crate::ai::movement::INTERACTION_COUNT),
            Some(&1)
        );
    }

    /// `Commands::FlyEnd` (0x00747330): an arrival's end gives the controller back too (no status test before the call at
    /// 0x00747347).
    #[test]
    fn fly_end_0x00747330_gives_the_controller_back_on_an_arrival() {
        let (mut w, c) = flying();
        crate::ai::movement::disable_controller_collision(&mut w, c);
        let done = w.get_mut(c).unwrap().current.take().unwrap();
        w.command_ended(c, &done, SUCCESSFUL, false);
        let o = w.get(c).unwrap();
        assert_eq!(o.state.get(crate::ai::movement::INTERACTION_COUNT), Some(&1));
        assert!(!o.state.contains_key(crate::ai::movement::MANUAL_PLACEMENT));
        assert_eq!(w.placement_snaps, [c]);
    }

    /// `Commands::FlyEnd` (0x00747330): an object whose creature cast (slot 0x10) is null skips the call (JZ at 0x00747343):
    /// its count and placement are left as they are, and nothing is snapped.
    #[test]
    fn fly_end_0x00747330_leaves_a_non_creature_as_it_is() {
        /// Fixture: a count other than the 1 the end would write.
        const COUNT: i32 = 2;
        for status in [SUCCESSFUL, FAILED, CLEARED] {
            let (mut w, area) = world();
            let p = w.add(
                crate::world::state::object::ObjectType::Placeable,
                "p",
                "p",
                area,
                Vec3::ZERO,
            );
            let o = w.get_mut(p).unwrap();
            o.state.insert(crate::ai::movement::INTERACTION_COUNT, COUNT);
            o.state.insert(crate::ai::movement::MANUAL_PLACEMENT, 1);
            let done = CommandData {
                kind: crate::game::commands::FLY,
                ..CommandData::default()
            };
            w.command_ended(p, &done, status, false);
            let o = w.get(p).unwrap();
            assert_eq!(
                o.state.get(crate::ai::movement::INTERACTION_COUNT),
                Some(&COUNT),
                "status {status}"
            );
            assert!(
                o.state.contains_key(crate::ai::movement::MANUAL_PLACEMENT),
                "status {status}"
            );
            assert!(w.placement_snaps.is_empty(), "status {status}");
        }
    }

    /// `Commands::FlyEnd` (0x00747330): EndShared (0x00746900, at 0x00747354) runs at every end, for a creature and for any
    /// other object: the flight kept as the previous command.
    #[test]
    fn fly_end_0x00747330_runs_the_shared_end_whatever_the_status() {
        for status in [SUCCESSFUL, FAILED, CLEARED] {
            let (mut w, c) = flying();
            let area = w.get(c).unwrap().area;
            let p = w.add(
                crate::world::state::object::ObjectType::Placeable,
                "p",
                "p",
                area,
                Vec3::ZERO,
            );
            let done = w.get_mut(c).unwrap().current.take().unwrap();
            for o in [c, p] {
                w.command_ended(o, &done, status, false);
                let previous = w.get(o).unwrap().previous.as_ref().map(|d| d.kind);
                assert_eq!(
                    previous,
                    Some(crate::game::commands::FLY),
                    "status {status}, object {o}"
                );
            }
        }
    }

    /// A creature with a command of `kind` under way, static or not, and a static and a plain one waiting.
    fn busy(kind: i32, is_static: bool) -> (World, u32) {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.add_command(
            c,
            CommandData {
                kind,
                is_static,
                ..CommandData::default()
            },
        );
        w.start_next(c);
        for is_static in [true, false] {
            w.add_command(
                c,
                CommandData {
                    kind: WAIT,
                    is_static,
                    ..CommandData::default()
                },
            );
        }
        events(&mut w);
        (w, c)
    }

    /// The COMMAND_COMPLETEs queued to `c`: (the command's type, its status).
    fn completions(w: &mut World, c: u32) -> Vec<(i32, i32)> {
        events(w)
            .into_iter()
            .filter(|e| e.0 == c && e.1 == COMMAND_COMPLETE)
            .map(|e| (e.3[0], e.3[1]))
            .collect()
    }

    /// `ClearCurrentCommand` 0x0073C759: the script command ClearCurrentCommand (`ClearCurrentCommand(-2, 0, 1, 0)`, 0x0065BF8A)
    /// leaves a static command under way (a death's ExecuteEffect: +0xC is 1, 0x0073C749 and 0x0073C74E) running, and ends any
    /// other as cleared (0x0073C776, its a4 of 1), whatever its step.
    #[test]
    fn clear_current_command_leaves_a_static_command_running() {
        let (mut w, c) = busy(EXECUTE_EFFECT, true);
        call(&mut w, c, CLEAR_CURRENT_COMMAND, &[O(c)]);
        assert!(
            w.get(c)
                .unwrap()
                .current
                .as_ref()
                .is_some_and(|q| q.kind == EXECUTE_EFFECT)
        );
        assert!(completions(&mut w, c).is_empty());
        let (mut w, c) = busy(EXECUTE_EFFECT, false);
        call(&mut w, c, CLEAR_CURRENT_COMMAND, &[O(c)]);
        assert!(w.get(c).unwrap().current.is_none());
        assert_eq!(completions(&mut w, c), [(EXECUTE_EFFECT, CLEARED)]);
    }

    /// `Commands::End` 0x0064A510, from `ClearCurrentCommand` (0x0073C730): the command under way is ended through the
    /// handler's end (slot +0xC, `CSCommandHandler::End` 0x00742190) as cleared: its COMMAND_COMPLETE queued with -2 and its
    /// type, and it is kept as the object's previous command.
    #[test]
    fn commands_end_0x0064a510_ends_a_cleared_command_as_cleared_and_keeps_it_as_previous() {
        let (mut w, c) = busy(WAIT, false);
        assert!(w.clear_current_command(c, true, false));
        let o = w.get(c).unwrap();
        assert!(o.current.is_none());
        assert_eq!(o.previous.as_ref().map(|p| p.kind), Some(WAIT));
        assert_eq!(completions(&mut w, c), [(WAIT, CLEARED)]);
    }

    /// `Commands::End` 0x0064A510: a clear's end is not immediate, so its COMMAND_COMPLETE is queued and the shared end's
    /// creature part (`Commands::EndShared` 0x00746A0C on) runs at once, inside the clear: nothing is held for the event's
    /// delivery, and the records are reset before that event is run.
    #[test]
    fn commands_end_0x0064a510_runs_the_shared_end_at_once_for_a_clear() {
        let (mut w, c) = busy(WAIT, false);
        w.command_ends.clear();
        w.get_mut(c).unwrap().creature.lunging = true;
        assert!(w.clear_current_command(c, true, false));
        assert!(w.held_ends.is_empty());
        assert!(!w.get(c).unwrap().creature.lunging);
        assert!(w.command_ends.iter().any(|e| e.object == c));
        assert_eq!(completions(&mut w, c), [(WAIT, CLEARED)]);
    }

    /// `ClearCurrentCommand` 0x0073C752: a deactivation (`CCObject::SetActive` 0x00698CD0's `ClearAllCommands(1, 1)`, here
    /// SetObjectActive(FALSE) with no animation) ends even a static command under way, with its COMMAND_COMPLETE, while the
    /// clear of the queue (0x0073C985) keeps the static command waiting and frees the other.
    #[test]
    fn clear_current_command_ends_a_static_command_on_deactivation() {
        let (mut w, c) = busy(EXECUTE_EFFECT, true);
        call(&mut w, c, SET_OBJECT_ACTIVE, &[O(c), I(0), I(0), I(0)]);
        let o = w.get(c).unwrap();
        assert!(!o.active);
        assert!(o.current.is_none());
        assert_eq!(o.commands.iter().map(|q| q.is_static).collect::<Vec<_>>(), [true]);
        assert_eq!(completions(&mut w, c), [(EXECUTE_EFFECT, CLEARED)]);
    }

    /// `ClearCurrentCommand` with nothing under way does nothing (0x0073C73D); a soft clear (ClearAllCommands(object, FALSE),
    /// a4 0) ends a command under way only where its front sub-action gives way, its byte +4 0 (0x0073C77A, 0x0073C77F: a wait,
    /// a move, an ExecuteEffect's sub-action 51: `PUSH 0x0` at 0x00742BEB), or where it has none left (0x0073C76D, a finished
    /// command); a command whose step does not give way (a script's PlayAnimation's, byte +4 set: 0x00744870) keeps running.
    #[test]
    fn clear_current_command_a_soft_clear_ends_only_a_step_that_gives_way() {
        let (mut w, area) = world();
        let idle = creature(&mut w, area, 0, Vec3::ZERO);
        call(&mut w, idle, CLEAR_CURRENT_COMMAND, &[O(idle)]);
        assert!(completions(&mut w, idle).is_empty());
        for (kind, ends) in [
            (WAIT, true),
            (EXECUTE_EFFECT, true),
            (crate::game::commands::PLAY_ANIMATION, false),
        ] {
            let (mut w, c) = busy(kind, false);
            call(&mut w, c, CLEAR_ALL_COMMANDS, &[O(c), I(0)]);
            assert_eq!(w.get(c).unwrap().current.is_none(), ends, "{kind}");
            assert_eq!(completions(&mut w, c).len(), usize::from(ends), "{kind}");
        }
    }

    /// `ClearCurrentCommand` (0x0073C730) with no command under way (`JZ` at 0x0073C73D) ends nothing and sends no
    /// COMMAND_COMPLETE, whatever its arguments; a waiting command is not taken for one under way.
    #[test]
    fn clear_current_command_0x0073c730_does_nothing_with_none_under_way() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.add_command(
            c,
            CommandData {
                kind: WAIT,
                ..CommandData::default()
            },
        );
        events(&mut w);
        assert!(!w.clear_current_command(c, true, true));
        assert_eq!(w.get(c).unwrap().commands.len(), 1);
        assert!(completions(&mut w, c).is_empty());
    }

    /// `ClearCurrentCommand` (0x0073C730) with a4 1 (0x0073C776) ends a command that is not static whatever its step, an
    /// PlayAnimation's that does not give way included: `Commands::End` (0x0073C7A0) with -2, its COMMAND_COMPLETE CLEARED.
    #[test]
    fn clear_current_command_0x0073c730_with_a4_ends_any_plain_command_as_cleared() {
        let play = crate::game::commands::PLAY_ANIMATION;
        let (mut w, c) = busy(play, false);
        assert!(w.clear_current_command(c, true, false));
        assert!(w.get(c).unwrap().current.is_none());
        assert_eq!(completions(&mut w, c), [(play, CLEARED)]);
    }

    /// `ClearCurrentCommand` (0x0073C730): a static command under way (+0xC 1) is no candidate without a5 (0x0073C754 to the
    /// `JZ` at 0x0073C759), even with a4 1: it stays under way and no COMMAND_COMPLETE is sent.
    #[test]
    fn clear_current_command_0x0073c730_keeps_a_static_command_without_a5() {
        let (mut w, c) = busy(WAIT, true);
        assert!(!w.clear_current_command(c, true, false));
        assert!(
            w.get(c)
                .unwrap()
                .current
                .as_ref()
                .is_some_and(|q| q.kind == WAIT && q.is_static)
        );
        assert!(completions(&mut w, c).is_empty());
    }

    /// `ClearCurrentCommand` (0x0073C730): with a5 set (0x0073C754) a static command under way is a candidate, and is ended as
    /// cleared.
    #[test]
    fn clear_current_command_0x0073c730_ends_a_static_command_with_a5() {
        let (mut w, c) = busy(WAIT, true);
        assert!(w.clear_current_command(c, true, true));
        assert!(w.get(c).unwrap().current.is_none());
        assert_eq!(completions(&mut w, c), [(WAIT, CLEARED)]);
    }

    /// `ClearCurrentCommand` (0x0073C730) with a4 0: a command whose front sub-action's byte +4 is 0 (a wait's, 0x0073C77C to
    /// 0x0073C77F) gives way and is ended as cleared.
    #[test]
    fn clear_current_command_0x0073c730_soft_ends_a_step_that_gives_way() {
        let (mut w, c) = busy(WAIT, false);
        assert!(w.clear_current_command(c, false, false));
        assert!(w.get(c).unwrap().current.is_none());
        assert_eq!(completions(&mut w, c), [(WAIT, CLEARED)]);
    }

    /// `ClearCurrentCommand` (0x0073C730) with a4 0: a command whose front sub-action's byte +4 is set (a script's
    /// PlayAnimation's, `PlayAnimationStart` 0x00744870 passing GetFlag(7) == 0) does not give way (`JNZ` at 0x0073C77F): it
    /// stays under way and no COMMAND_COMPLETE is sent.
    #[test]
    fn clear_current_command_0x0073c730_soft_keeps_a_step_that_does_not_give_way() {
        let play = crate::game::commands::PLAY_ANIMATION;
        let (mut w, c) = busy(play, false);
        assert!(!w.clear_current_command(c, false, false));
        assert!(w.get(c).unwrap().current.as_ref().is_some_and(|q| q.kind == play));
        assert!(completions(&mut w, c).is_empty());
    }

    /// `Commands::ExecuteEffectStart` (0x00742B70) adds sub-action 51 with byte +4 0 (`PUSH 0x0` at 0x00742BEB): a 32 that
    /// is not static gives way to a soft clear (0x0073C77F) and ends as cleared; a static one is no candidate (0x0073C759).
    #[test]
    fn execute_effect_start_0x00742b70_its_sub_action_gives_way_to_a_soft_clear() {
        let (mut w, c) = busy(EXECUTE_EFFECT, false);
        assert!(w.clear_current_command(c, false, false));
        assert!(w.get(c).unwrap().current.is_none());
        assert_eq!(completions(&mut w, c), [(EXECUTE_EFFECT, CLEARED)]);
        let (mut w, c) = busy(EXECUTE_EFFECT, true);
        assert!(!w.clear_current_command(c, false, false));
        assert!(
            w.get(c)
                .unwrap()
                .current
                .as_ref()
                .is_some_and(|q| q.kind == EXECUTE_EFFECT)
        );
        assert!(completions(&mut w, c).is_empty());
    }

    /// `ClearCurrentCommand` (0x0073C730) with a4 0: a command with no sub-action left (an empty list, `JZ` at 0x0073C76D), a
    /// finished one, is ended as cleared whatever its kind: an ExecuteEffect's finished command too.
    #[test]
    fn clear_current_command_0x0073c730_soft_ends_a_finished_command() {
        let (mut w, c) = busy(EXECUTE_EFFECT, false);
        w.complete(c, SUCCESSFUL);
        assert!(w.finished(c));
        assert!(w.clear_current_command(c, false, false));
        assert!(w.get(c).unwrap().current.is_none());
        assert_eq!(completions(&mut w, c), [(EXECUTE_EFFECT, CLEARED)]);
    }

    /// The script command ClearAllCommands (538, `ScriptCommand::CLEARALLCOMMANDS` 0x0065BDE0): the clear is hard only where the
    /// int is exactly 1 (0x0065BE3E `CMP [ESP+0x8], 0x1; SETZ CL`), so a 2 is a soft clear and leaves a step that does not give
    /// way running; it answers 1 for any object that exists, whatever it cleared (0x0065BE50), and 0 for none (0x0065BE3C).
    #[test]
    fn clear_all_commands_is_hard_only_for_1_and_answers_whether_the_object_exists() {
        let play = crate::game::commands::PLAY_ANIMATION;
        let (mut w, c) = busy(play, false);
        assert_eq!(call(&mut w, c, CLEAR_ALL_COMMANDS, &[O(c), I(2)]), [I(1)]);
        assert!(w.get(c).unwrap().current.is_some());
        assert_eq!(call(&mut w, c, CLEAR_ALL_COMMANDS, &[O(c), I(1)]), [I(1)]);
        assert!(w.get(c).unwrap().current.is_none());
        assert_eq!(completions(&mut w, c), [(play, CLEARED)]);
        assert_eq!(
            call(&mut w, c, CLEAR_ALL_COMMANDS, &[O(c), I(1)]),
            [I(1)],
            "nothing left to clear"
        );
        assert_eq!(
            call(
                &mut w,
                c,
                CLEAR_ALL_COMMANDS,
                &[O(crate::scripting::value::OBJECT_INVALID), I(1)]
            ),
            [I(0)]
        );
    }

    /// ClearAllCommands (0x0065BDE0) answers 1 for an object `GetObjectById` finds whatever there was to clear (`MOV ESI, 1` at
    /// 0x0065BE50 after the call): a creature with nothing queued or under way answers 1 too.
    #[test]
    fn clearallcommands_0x0065bde0_answers_1_for_an_object_with_nothing_to_clear() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        for hard in [1, 0] {
            assert_eq!(call(&mut w, c, CLEAR_ALL_COMMANDS, &[O(c), I(hard)]), [I(1)], "{hard}");
        }
    }

    /// ClearAllCommands (0x0065BDE0): the object is `GetObjectById`'s (0x005D5BE0 at 0x0065BE35), which answers none for the
    /// module, an area or the party; then nothing is cleared (`JZ` at 0x0065BE3C) and the call answers 0.
    #[test]
    fn clearallcommands_0x0065bde0_answers_0_for_the_module_an_area_and_the_party() {
        let (mut w, area) = world();
        for id in [w.module(), area, w.party()] {
            if let Some(o) = w.get_mut(id) {
                o.commands.push_back(CommandData {
                    kind: WAIT,
                    ..CommandData::default()
                });
            }
            let before = w.get(id).map(|o| o.commands.len());
            assert_eq!(call(&mut w, area, CLEAR_ALL_COMMANDS, &[O(id), I(1)]), [I(0)], "{id}");
            assert_eq!(w.get(id).map(|o| o.commands.len()), before, "{id}");
        }
        // An id the object array does not hold is no object either.
        assert_eq!(
            call(
                &mut w,
                area,
                CLEAR_ALL_COMMANDS,
                &[O(crate::scripting::value::OBJECT_INVALID), I(1)]
            ),
            [I(0)]
        );
    }

    /// ClearAllCommands (0x0065BDE0): hard is the int being exactly 1 (`CMP [ESP+8], 1; SETZ` at 0x0065BE3E), so 0 and -1 are
    /// soft clears like 2: a command under way whose step does not give way (a script's PlayAnimation's, its sub-action's
    /// byte +4 set, `PlayAnimationStart` 0x00744870) keeps running, and nothing completes.
    #[test]
    fn clearallcommands_0x0065bde0_is_soft_for_0_and_a_negative_int() {
        let play = crate::game::commands::PLAY_ANIMATION;
        for soft in [0, -1, 2] {
            let (mut w, c) = busy(play, false);
            assert_eq!(call(&mut w, c, CLEAR_ALL_COMMANDS, &[O(c), I(soft)]), [I(1)]);
            assert_eq!(w.get(c).unwrap().current.as_ref().map(|c| c.kind), Some(play), "{soft}");
            assert!(completions(&mut w, c).is_empty(), "{soft}");
        }
    }

    /// ClearAllCommands (0x0065BDE0) runs `ForScript_ClearAllCommands(hard, 0)` (CALL 0x0073C930 at 0x0065BE4B): the queued
    /// commands not static go with no COMMAND_COMPLETE, a static one stays queued, and the command under way ends as cleared
    /// unless it is static (its second argument 0, so a static one is kept even by a hard clear).
    #[test]
    fn clearallcommands_0x0065bde0_keeps_static_commands_and_completes_only_the_one_under_way() {
        let (mut w, c) = busy(EXECUTE_EFFECT, false);
        assert_eq!(call(&mut w, c, CLEAR_ALL_COMMANDS, &[O(c), I(1)]), [I(1)]);
        let o = w.get(c).unwrap();
        assert!(o.current.is_none());
        assert_eq!(o.commands.len(), 1);
        assert!(o.commands[0].is_static && o.commands[0].kind == WAIT);
        assert_eq!(completions(&mut w, c), [(EXECUTE_EFFECT, CLEARED)]);

        let (mut w, c) = busy(EXECUTE_EFFECT, true);
        assert_eq!(call(&mut w, c, CLEAR_ALL_COMMANDS, &[O(c), I(1)]), [I(1)]);
        assert_eq!(w.get(c).unwrap().current.as_ref().map(|c| c.kind), Some(EXECUTE_EFFECT));
        assert!(completions(&mut w, c).is_empty(), "a static command under way stays");
    }

    /// ClearCurrentCommand (0x0065BF50) calls `ClearCurrentCommand(-2, 0, 1, 0)` (0x0065BF8A): its a4 of 1 ends a command
    /// under way that is not static whatever its step, a script's PlayAnimation's that does not give way included, as
    /// cleared (COMMAND_COMPLETE with COMMAND_FAILED_COMMAND_CLEARED); nothing is under way after.
    #[test]
    fn clearcurrentcommand_0x0065bf50_ends_a_plain_command_as_cleared_whatever_its_step() {
        let play = crate::game::commands::PLAY_ANIMATION;
        let (mut w, c) = busy(play, false);
        call(&mut w, c, CLEAR_CURRENT_COMMAND, &[O(c)]);
        assert!(w.get(c).unwrap().current.is_none());
        assert_eq!(completions(&mut w, c), [(play, CLEARED)]);
    }

    /// ClearCurrentCommand (0x0065BF50): its a5 of 0 (`PUSH 0x0` at 0x0065BF80) makes a static command under way no
    /// candidate (0x0073C759): it keeps running and no COMMAND_COMPLETE is sent.
    #[test]
    fn clearcurrentcommand_0x0065bf50_keeps_a_static_command_running() {
        let (mut w, c) = busy(WAIT, true);
        call(&mut w, c, CLEAR_CURRENT_COMMAND, &[O(c)]);
        assert!(
            w.get(c)
                .unwrap()
                .current
                .as_ref()
                .is_some_and(|q| q.kind == WAIT && q.is_static)
        );
        assert!(completions(&mut w, c).is_empty());
    }

    /// ClearCurrentCommand (0x0065BF50) ends the command under way alone: the commands waiting behind it, a static one and
    /// a plain one, stay queued in their order, with no COMMAND_COMPLETE of their own.
    #[test]
    fn clearcurrentcommand_0x0065bf50_leaves_the_queue_as_it_is() {
        let (mut w, c) = busy(EXECUTE_EFFECT, false);
        call(&mut w, c, CLEAR_CURRENT_COMMAND, &[O(c)]);
        let o = w.get(c).unwrap();
        assert!(o.current.is_none());
        assert_eq!(
            o.commands.iter().map(|q| (q.kind, q.is_static)).collect::<Vec<_>>(),
            [(WAIT, true), (WAIT, false)]
        );
        assert_eq!(completions(&mut w, c), [(EXECUTE_EFFECT, CLEARED)]);
    }

    /// ClearCurrentCommand (0x0065BF50): the object is `GetObjectById`'s (0x005D5BE0 at 0x0065BF77), which answers none
    /// for the module, an area or the party, and for an id not found; then nothing is cleared (`JZ` at 0x0065BF7E), even
    /// a command such an object holds under way, and the call still succeeds.
    #[test]
    fn clearcurrentcommand_0x0065bf50_clears_nothing_for_the_module_an_area_and_the_party() {
        let (mut w, area) = world();
        for id in [w.module(), area, w.party()] {
            if let Some(o) = w.get_mut(id) {
                o.current = Some(CommandData {
                    kind: WAIT,
                    ..CommandData::default()
                });
            }
            events(&mut w);
            let before = w.get(id).map(|o| o.current.as_ref().map(|q| q.kind));
            assert_eq!(call(&mut w, area, CLEAR_CURRENT_COMMAND, &[O(id)]), [], "{id}");
            assert_eq!(w.get(id).map(|o| o.current.as_ref().map(|q| q.kind)), before, "{id}");
            assert!(completions(&mut w, id).is_empty(), "{id}");
        }
        assert_eq!(
            call(
                &mut w,
                area,
                CLEAR_CURRENT_COMMAND,
                &[O(crate::scripting::value::OBJECT_INVALID)]
            ),
            []
        );
    }

    /// ClearCurrentCommand (0x0065BF50) pushes nothing (`XOR EAX, EAX` at 0x0065BF8F, no push): whether it cleared a
    /// command, kept a static one, or found no object.
    #[test]
    fn clearcurrentcommand_0x0065bf50_pushes_nothing() {
        let (mut w, c) = busy(WAIT, false);
        assert_eq!(call(&mut w, c, CLEAR_CURRENT_COMMAND, &[O(c)]), []);
        let (mut w, c) = busy(WAIT, true);
        assert_eq!(call(&mut w, c, CLEAR_CURRENT_COMMAND, &[O(c)]), []);
        assert_eq!(
            call(
                &mut w,
                c,
                CLEAR_CURRENT_COMMAND,
                &[O(crate::scripting::value::OBJECT_INVALID)]
            ),
            []
        );
    }

    /// ClearCurrentCommand (0x0065BF50) on a creature with no command under way (`JZ` at 0x0073C73D): nothing ends, no
    /// COMMAND_COMPLETE is sent, and a waiting command is neither begun nor taken out.
    #[test]
    fn clearcurrentcommand_0x0065bf50_does_nothing_with_none_under_way() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.add_command(
            c,
            CommandData {
                kind: WAIT,
                ..CommandData::default()
            },
        );
        events(&mut w);
        call(&mut w, c, CLEAR_CURRENT_COMMAND, &[O(c)]);
        let o = w.get(c).unwrap();
        assert!(o.current.is_none());
        assert_eq!(o.commands.len(), 1);
        assert!(completions(&mut w, c).is_empty());
    }

    /// `SetCooldown` (0x0066A150, command 194) with 3 arguments pops no tag (`0066a1e6 CMP argc,4 / JL`), and
    /// `GetRemainingCooldown` (0x0066A280, command 195) with 2 pops none (`0066a2fc CMP argc,3 / JL`): the empty tag.
    #[test]
    fn set_cooldown_0x0066a150_and_get_remaining_cooldown_0x0066a280_take_an_empty_tag_when_short() {
        use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
        let (mut w, _) = world();
        let hero = w.hero();
        // The creature's own ability: its entry is the one under the empty tag, which the short calls pass.
        w.get_mut(hero).unwrap().abilities.add_ability(1);
        assert_eq!(call(&mut w, hero, SET_COOLDOWN, &[O(hero), I(1), F(5.0)]), []);
        assert_eq!(call(&mut w, hero, GET_REMAINING_COOLDOWN, &[O(hero), I(1)]), [F(5.0)]);
    }

    /// `AddCommand` (0x0066E0E0, command 533): only a front of exactly 1 queues at the front (`0073ce93`, QueueCommand's
    /// `param_3 == 1`); the behaviour is popped for more than 4 arguments alone (`0066e165 CMP argc,4 / JLE`).
    #[test]
    fn add_command_0x0066e0e0_fronts_only_for_one_and_takes_a_default_behaviour() {
        use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
        use crate::scripting::{
            commands::Functions,
            machine::{Machine, Op, Script},
        };
        use std::sync::Arc;
        let (mut w, _) = world();
        let hero = w.hero();
        let add = |w: &mut crate::world::World, seconds: f32, front: i32| {
            let ops = vec![
                Op::Const(I(0)),
                Op::Const(I(front)),
                Op::Const(F(seconds)),
                Op::Action {
                    command: COMMAND_WAIT,
                    args: 1,
                },
                Op::Const(O(hero)),
                Op::Action {
                    command: ADD_COMMAND,
                    args: 4,
                },
                Op::Retn,
            ];
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = hero;
            machine.run(&script, &mut Functions::new(w)).unwrap();
        };
        add(&mut w, 1.0, 0);
        add(&mut w, 2.0, 2);
        add(&mut w, 3.0, 1);
        let waits: Vec<f32> = w.get(hero).unwrap().commands.iter().map(|c| c.floats[0]).collect();
        assert_eq!(waits, [3.0, 1.0, 2.0], "0073ce93: 2 goes to the back, 1 to the front");
    }

    /// `SetCooldown` (0x0066A150, command 194) reaches `CooldownManager::SetCooldown` 0x0071D630 (CALL at 0x0066A247), which
    /// writes only an entry that exists: the ability's own (an empty tag) for a creature that has it, or the item ability's
    /// instance for its tag; an item tag no instance holds, or an ability the creature lacks, keeps no cooldown.
    #[test]
    fn set_cooldown_0x0066a150_writes_only_an_existing_entry() {
        use crate::game::party::item_abilities::ItemInstance;
        use crate::scripting::value::Value::{Float as F, Int as I, Object as O, String as S};
        use crate::world::state::object::ObjectType;
        let (mut w, _) = world();
        let hero = w.hero();
        assert_eq!(w.get(hero).unwrap().kind, ObjectType::Creature);
        w.get_mut(hero).unwrap().abilities.add_ability(10);
        w.party_state.item_abilities.insert(
            hero,
            vec![ItemInstance {
                ability: 20,
                tag: "ring".into(),
                item: 5,
            }],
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
        w.get_mut(hero).unwrap().abilities.add_ability(3);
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
        w.get_mut(p).unwrap().abilities.add_ability(1);
        assert_eq!(
            call(&mut w, hero, SET_COOLDOWN, &[O(p), I(1), F(5.0), S("".into())]),
            []
        );
        assert!(w.get(p).unwrap().creature.cooldowns.is_empty());
    }

    /// `SetCooldown` (0x0066A150) through `CooldownManager::SetCooldown` 0x0071D630: the tag is found without case
    /// (`CooldownManager::Find` 0x0071C250), so an item ability's instance tagged "ring" is set by "RING".
    #[test]
    fn set_cooldown_0x0066a150_matches_the_tag_without_case() {
        use crate::game::party::item_abilities::ItemInstance;
        use crate::scripting::value::Value::{Float as F, Int as I, Object as O, String as S};
        let (mut w, _) = world();
        let hero = w.hero();
        w.party_state.item_abilities.insert(
            hero,
            vec![ItemInstance {
                ability: 20,
                tag: "ring".into(),
                item: 5,
            }],
        );
        call(&mut w, hero, SET_COOLDOWN, &[O(hero), I(20), F(4.0), S("RING".into())]);
        assert_eq!(
            call(
                &mut w,
                hero,
                GET_REMAINING_COOLDOWN,
                &[O(hero), I(20), S("ring".into())]
            ),
            [F(4.0)]
        );
    }

    /// `SetCooldown` (0x0066A150) through `CooldownManager::SetCooldown` 0x0071D630: a duration below 0 is set as 0, so
    /// nothing remains.
    #[test]
    fn set_cooldown_0x0066a150_takes_a_negative_duration_as_0() {
        use crate::scripting::value::Value::{Float as F, Int as I, Object as O, String as S};
        let (mut w, _) = world();
        let hero = w.hero();
        w.get_mut(hero).unwrap().abilities.add_ability(1);
        call(&mut w, hero, SET_COOLDOWN, &[O(hero), I(1), F(-3.0), S("".into())]);
        let c = w.get(hero).unwrap().creature.cooldowns[&(1, String::new())];
        assert_eq!(c.duration, 0.0);
        assert_eq!(
            call(&mut w, hero, GET_REMAINING_COOLDOWN, &[O(hero), I(1), S("".into())]),
            [F(0.0)]
        );
    }

    /// `SetCooldown` (0x0066A150) through `CooldownManager::SetCooldown` 0x0071D630: an entry still cooling is set anew
    /// from now with the new duration (0x0071D6A9: not put on the cooling list twice), one entry.
    #[test]
    fn set_cooldown_0x0066a150_sets_a_cooling_entry_anew() {
        use crate::scripting::value::Value::{Float as F, Int as I, Object as O, String as S};
        let (mut w, _) = world();
        let hero = w.hero();
        w.get_mut(hero).unwrap().abilities.add_ability(1);
        call(&mut w, hero, SET_COOLDOWN, &[O(hero), I(1), F(5.0), S("".into())]);
        w.now += 2.0;
        call(&mut w, hero, SET_COOLDOWN, &[O(hero), I(1), F(10.0), S("".into())]);
        assert_eq!(
            call(&mut w, hero, GET_REMAINING_COOLDOWN, &[O(hero), I(1), S("".into())]),
            [F(10.0)]
        );
        assert_eq!(w.get(hero).unwrap().creature.cooldowns.len(), 1);
    }

    /// `CCCreature::SetIsStatue` runs `ClearAllCommands(1, 1)` (PUSH 1 / PUSH 1 / CALL 0x0073C930 at 0x0069F4B3): with
    /// and_static, a static command under way is ended as cleared too.
    #[test]
    fn set_is_statue_ends_a_static_command_under_way_0x0069f4b3() {
        let (mut w, c) = busy(WAIT, true);
        crate::world::creature::setters::set_is_statue(&mut w, c, true);
        assert!(w.get(c).unwrap().current.is_none());
        assert_eq!(completions(&mut w, c), [(WAIT, CLEARED)]);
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
                    ints: vec![77],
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
            assert_eq!(e.ints.first(), Some(&TYPE_2_ROW));
            let handed = std::mem::take(&mut w.applied_visuals);
            (
                e.engine.ints.get(2).copied().unwrap_or(0),
                handed == [(c, e.id, TYPE_2_ROW)],
            )
        };
        use crate::game::effects::apply::TYPE_2_ROW;
        assert_eq!(shown(&mut w, false), (0, false));
        assert_eq!(shown(&mut w, true), (TYPE_2_ROW, true));
    }

    /// `CSSubActionHandler::RemoveTemporaryTrees` (0x007A2110): a creature owner is done (1, 0x007A21DD) with its tree change; any
    /// other owner fails the sub-action (-1, 0x007A2157).
    #[test]
    fn remove_temporary_trees_0x007a2110_answers_failed_without_a_creature() {
        use crate::game::carry_out::{TreeChange, remove_temporary_trees};
        assert_eq!(remove_temporary_trees(false, 1, "t", true, false), Err(-1));
        assert_eq!(
            remove_temporary_trees(true, 1, "t", true, false),
            Ok(TreeChange::RemoveTemporary)
        );
    }

    /// `CooldownManager::SetCooldown` (0x0071D630): a time under 0 is stored as 0 (`0071D66E JP` keeps what is not under 0).
    #[test]
    fn set_cooldown_0x0071d630_stores_a_negative_time_as_0() {
        use crate::scripting::value::Value::{Float as F, Int as I, Object as O, String as S};
        let (mut w, _) = world();
        let hero = w.hero();
        w.get_mut(hero).unwrap().abilities.add_ability(7);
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
        w.start_next(attacker);
        assert!(w.get(attacker).unwrap().current.is_some());
        assert_eq!(waiting_commands(&w, attacker), 0);
        assert!(evade_allowed(None, waiting_commands(&w, attacker), false));
        w.add_command(attacker, attack());
        assert!(!evade_allowed(None, waiting_commands(&w, attacker), false));
    }

    /// `Commands::DeathblowStart` (0x00745E10) answers 0 at 0x00745EAF and 0x00745F3D with no sub-action queued; `StartNextCommand`
    /// (0x0073C7D0) drops the answer and the command, left current with nothing to run, ends in success at the next step's head
    /// (`StepCommands` 0x0073D320, `ClearCurrentCommand(1, 1, 1, 0)`): finished, its COMMAND_COMPLETE not sent before that.
    #[test]
    fn deathblow_start_0x00745e10_refused_ends_as_a_finished_success() {
        use crate::game::commands::START_REFUSED_END;
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.add_command(
            c,
            CommandData {
                kind: crate::game::commands::DEATHBLOW,
                ..CommandData::default()
            },
        );
        w.start_next(c);
        events(&mut w);
        w.complete(c, START_REFUSED_END);
        assert!(w.finished(c));
        assert!(w.get(c).unwrap().current.is_some());
        assert!(completions(&mut w, c).is_empty());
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

    /// `Commands::UseAbilityEnd` (0x00746BA0): a use that ends other than in success (its status against 1 at 0x00746BE6) has its
    /// conjure visual taken off by the ability (0x00746C29), which the world hands the host with the ability, the command's int 0;
    /// one that ends in success does not.
    #[test]
    fn use_ability_end_0x00746ba0_lets_the_conjure_go_only_on_a_failure() {
        /// Fixture: an ability id.
        const ABILITY: i32 = 10_000;
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let ends = |w: &mut World, status: i32| {
            w.add_command(
                c,
                CommandData {
                    kind: USE_ABILITY,
                    ints: vec![ABILITY],
                    ..CommandData::default()
                },
            );
            w.start_next(c);
            w.complete(c, status);
            events(w);
        };
        ends(&mut w, FAILED);
        assert_eq!(std::mem::take(&mut w.failed_uses), [(c, ABILITY)]);
        ends(&mut w, SUCCESSFUL);
        assert!(w.failed_uses.is_empty());
    }

    /// A use-ability command whose int 0 is `ability`.
    fn use_of(ability: i32) -> CommandData {
        CommandData {
            kind: USE_ABILITY,
            ints: vec![ability],
            ..CommandData::default()
        }
    }

    /// An item in `area` whose reservations (+0x6EC) are `held`.
    fn reserved_item(w: &mut World, area: u32, held: Vec<u32>) -> u32 {
        let item = w.add(
            crate::world::state::object::ObjectType::Item,
            "i",
            "i",
            area,
            Vec3::ZERO,
        );
        let mut data = crate::game::items::ItemData::of(&crate::game::items::ItemTemplate {
            base_item: 1,
            stack: 1,
            ..Default::default()
        });
        data.reservations = held;
        w.get_mut(item).unwrap().item = Some(data);
        item
    }

    /// 0x00746BD8/0x00746BE0: for an object that is not a creature (slot 0x10 null) the end goes straight to EndShared: a
    /// failed use queues no conjure removal and lets go no reservation.
    #[test]
    fn use_ability_end_0x00746ba0_does_nothing_of_its_own_for_a_non_creature() {
        let (mut w, area) = world();
        let p = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "p",
            "p",
            area,
            Vec3::ZERO,
        );
        let item = reserved_item(&mut w, area, vec![p]);
        w.get_mut(p).unwrap().creature.cast.item = item;
        w.command_completed(p, &use_of(7), FAILED, false);
        assert!(w.failed_uses.is_empty());
        assert_eq!(w.get(item).unwrap().item.as_ref().unwrap().reservations, [p]);
        // EndShared still runs for it: the end is filed as the object's previous command.
        assert!(w.get(p).unwrap().previous.is_some());
    }

    /// 0x00746BE6: a use that ended in success (status 1) keeps its item reservation and queues no conjure removal.
    #[test]
    fn use_ability_end_0x00746ba0_keeps_the_reservation_on_a_success() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let item = reserved_item(&mut w, area, vec![c]);
        w.get_mut(c).unwrap().creature.cast.item = item;
        w.command_completed(c, &use_of(7), SUCCESSFUL, false);
        assert!(w.failed_uses.is_empty());
        assert_eq!(w.get(item).unwrap().item.as_ref().unwrap().reservations, [c]);
    }

    /// 0x00746CE2: a failed item ability's use takes the creature off its item's reservations (`VectorRemoveValue`, the
    /// others kept in order).
    #[test]
    fn use_ability_end_0x00746ba0_lets_go_the_items_place_on_a_failure() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let b = creature(&mut w, area, 0, Vec3::ZERO);
        let item = reserved_item(&mut w, area, vec![a, c, b]);
        w.get_mut(c).unwrap().creature.cast.item = item;
        w.command_completed(c, &use_of(7), FAILED, false);
        assert_eq!(w.get(item).unwrap().item.as_ref().unwrap().reservations, [a, b]);
        assert_eq!(w.failed_uses, [(c, 7)]);
    }

    /// 0x00746D16-0x00746D32: a party creature (byte +0xC95) out of combat has its target cleared at the use's end, a success's
    /// and a failure's alike; one in combat (combat data +0 == 1), or one outside the party, keeps it.
    #[test]
    fn use_ability_end_0x00746ba0_clears_a_party_members_target_out_of_combat() {
        let end = |party: bool, combat: i32, status: i32| {
            let (mut w, area) = world();
            let target = creature(&mut w, area, 0, Vec3::ZERO);
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let o = w.get_mut(c).unwrap();
            o.creature.timers.party_byte = party;
            o.state.insert("combat_state", combat);
            o.creature.attack_target = Some(target);
            w.command_completed(c, &use_of(7), status, false);
            w.get(c).unwrap().creature.attack_target.map(|t| t == target)
        };
        for status in [SUCCESSFUL, FAILED] {
            assert_eq!(end(true, 0, status), None, "status {status}");
            assert_eq!(end(true, 1, status), Some(true), "status {status}");
            assert_eq!(end(false, 0, status), Some(true), "status {status}");
        }
    }

    /// 0x00746D41: every end chains to `EndShared` (0x00746900) with the same command, a creature's and another object's, a
    /// success's and a failure's: the command is kept as the object's previous one and the end is told to the look-at.
    #[test]
    fn use_ability_end_0x00746ba0_chains_to_the_shared_end_whatever_the_object_and_status() {
        for kind in [
            crate::world::state::object::ObjectType::Creature,
            crate::world::state::object::ObjectType::Placeable,
        ] {
            for status in [SUCCESSFUL, FAILED] {
                let (mut w, area) = world();
                let o = w.add(kind, "o", "o", area, Vec3::ZERO);
                w.command_completed(o, &use_of(7), status, false);
                let previous = w.get(o).unwrap().previous.as_ref().map(|p| (p.kind, p.ints.clone()));
                assert_eq!(previous, Some((USE_ABILITY, vec![7])), "status {status}");
                assert_eq!(w.commands_ended, [o], "status {status}");
            }
        }
    }

    /// A wait whose one float tells it apart from the others queued.
    fn wait(seconds: f32) -> CommandData {
        CommandData {
            kind: WAIT,
            floats: vec![seconds],
            ..CommandData::default()
        }
    }

    /// The floats of the commands still waiting, in their order.
    fn waiting(w: &World, c: u32) -> Vec<f32> {
        w.get(c).unwrap().commands.iter().map(|q| q.floats[0]).collect()
    }

    /// `CCObject::StartNextCommand` (0x0073C7D0): with the queue's count (+0x2D4) at 0 (0x0073C7D3, `JZ 0x0073c802`) nothing is
    /// popped or started: no command under way, the queue still empty.
    #[test]
    fn start_next_command_0x0073c7d0_starts_nothing_with_nothing_waiting() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        assert!(w.start_next(c).is_none());
        let o = w.get(c).unwrap();
        assert!(o.current.is_none());
        assert!(o.commands.is_empty());
    }

    /// `CCObject::StartNextCommand` (0x0073C7D0): the head of the list at +0x2CC is popped (`PopFront` 0x005671E0 at 0x0073C7E2)
    /// and started (`Commands::Start` 0x0064A500 at 0x0073C7FD): the first command queued is the one under way, its kind and
    /// arguments its own.
    #[test]
    fn start_next_command_0x0073c7d0_starts_the_first_command_queued() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.add_command(c, wait(1.0));
        w.add_command(c, wait(2.0));
        let started = w.start_next(c).cloned().expect("the head starts");
        assert_eq!(started.kind, WAIT);
        assert_eq!(started.floats, vec![1.0]);
        let current = w.get(c).unwrap().current.as_ref().expect("under way");
        assert_eq!((current.kind, current.floats.clone()), (WAIT, vec![1.0]));
    }

    /// `CCObject::StartNextCommand` (0x0073C7D0) pops one entry only (a single `PopFront`, 0x0073C7E2): the commands behind the
    /// head stay waiting in their order, and once the head has ended the next start takes the second queued.
    #[test]
    fn start_next_command_0x0073c7d0_takes_only_the_head_and_keeps_the_order() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        for seconds in [1.0, 2.0, 3.0] {
            w.add_command(c, wait(seconds));
        }
        w.start_next(c);
        assert_eq!(waiting(&w, c), [2.0, 3.0]);
        w.complete(c, SUCCESSFUL);
        w.advance_step();
        events(&mut w);
        assert_eq!(w.start_next(c).map(|q| q.floats.clone()), Some(vec![2.0]));
        assert_eq!(waiting(&w, c), [3.0]);
    }

    /// A creature with nothing under way and waits queued, each `(seconds, static)`.
    fn queued(waits: &[(f32, bool)]) -> (World, u32) {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        for &(seconds, is_static) in waits {
            w.add_command(
                c,
                CommandData {
                    is_static,
                    ..wait(seconds)
                },
            );
        }
        events(&mut w);
        (w, c)
    }

    /// `CCObject::ForScript_ClearAllCommands` (0x0073C930): every waiting command whose +0xC is 0 (0x0073C985) is taken off
    /// the list (`ListRemoveValue` 0x0073C992) and freed (`CommandPool::Release` 0x0073C9A3), with no COMMAND_COMPLETE sent.
    #[test]
    fn for_script_clear_all_commands_0x0073c930_frees_the_plain_waiting_commands_silently() {
        let (mut w, c) = queued(&[(1.0, false), (2.0, false)]);
        assert!(w.clear_all_commands_with(c, true, false));
        assert!(w.get(c).unwrap().commands.is_empty());
        assert!(completions(&mut w, c).is_empty());
    }

    /// `CCObject::ForScript_ClearAllCommands` (0x0073C930): a waiting command whose +0xC is set (`JNZ` at 0x0073C989) stays
    /// on the list, whatever the arguments, and the static ones left keep their order.
    #[test]
    fn for_script_clear_all_commands_0x0073c930_keeps_the_static_waiting_commands_in_order() {
        for and_static in [false, true] {
            let (mut w, c) = queued(&[(1.0, true), (2.0, false), (3.0, true), (4.0, false)]);
            w.clear_all_commands_with(c, true, and_static);
            assert_eq!(waiting(&w, c), [1.0, 3.0], "{and_static}");
            assert!(completions(&mut w, c).is_empty(), "{and_static}");
        }
    }

    /// `CCObject::ForScript_ClearAllCommands` (0x0073C930) then calls `ClearCurrentCommand(-2, 0, hard, and_static)`
    /// (0x0073C9C6): a hard clear ends a plain command under way, its COMMAND_COMPLETE CLEARED (-2), and the waiting
    /// commands are dropped with no event of their own.
    #[test]
    fn for_script_clear_all_commands_0x0073c930_ends_the_command_under_way_as_cleared() {
        let (mut w, c) = busy(WAIT, false);
        assert!(w.clear_all_commands_with(c, true, false));
        let o = w.get(c).unwrap();
        assert!(o.current.is_none());
        assert_eq!(o.commands.iter().map(|q| q.is_static).collect::<Vec<_>>(), [true]);
        assert_eq!(completions(&mut w, c), [(WAIT, CLEARED)]);
    }

    /// `CCObject::ForScript_ClearAllCommands` (0x0073C930) passes its second argument as `ClearCurrentCommand`'s a5 (0x0073C9BE):
    /// a static command under way survives a hard clear without it, no COMMAND_COMPLETE sent, and ends CLEARED with it.
    #[test]
    fn for_script_clear_all_commands_0x0073c930_ends_a_static_command_under_way_only_with_and_static() {
        let (mut w, c) = busy(WAIT, true);
        w.clear_all_commands_with(c, true, false);
        assert!(w.get(c).unwrap().current.as_ref().is_some_and(|q| q.is_static));
        assert!(completions(&mut w, c).is_empty());
        let (mut w, c) = busy(WAIT, true);
        assert!(w.clear_all_commands_with(c, true, true));
        assert!(w.get(c).unwrap().current.is_none());
        assert_eq!(completions(&mut w, c), [(WAIT, CLEARED)]);
    }
}

/// `CSSubActionHandler::FilterMoveResult` (0x007A3190): which of the move update's answers hold position turns into -8.
#[cfg(test)]
mod filter_move_result_tests {
    use super::{TABLE_COMMANDS, filter_move_result};
    use crate::game::combat::ability::DISABLED;
    use crate::math::Vec3;
    use crate::test_support::{creature, world};
    use crate::{
        game::{
            combat::attack::FAILED,
            commands::{CommandData, MOVE_TO_LOCATION},
        },
        world::World,
    };

    /// commands.gda with every command type respecting hold position.
    struct Respects;

    impl crate::world::game::Data for Respects {
        fn m2da_int(&self, table: i32, column: &str, _: i32, _: &str) -> Option<i32> {
            (table == TABLE_COMMANDS && column == "RespectHoldPosition").then_some(1)
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// A party member moving on its own (not the player's order), with the party's HoldPositions as given: held where it is
    /// set (`MoveBlockedByHoldPosition` 0x007A2AE0 true), free where it is not.
    fn mover(hold: bool) -> (World, u32) {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        crate::game::party::membership::set_follower_state(&mut w, c, crate::game::party::membership::ACTIVE);
        w.add_command(
            c,
            CommandData {
                kind: MOVE_TO_LOCATION,
                ..CommandData::default()
            },
        );
        w.start_next(c);
        w.party_state.hold = hold;
        (w, c)
    }

    fn filter(w: &World, c: u32, result: i32) -> i32 {
        filter_move_result(w, Some(&Respects), c, result)
    }

    /// 0x007A3195 (`TEST ESI, ESI; JZ`): a going-on answer of a held creature becomes -8 (`MOV EAX, 0xfffffff8` at 0x007A31AA).
    #[test]
    fn filter_move_result_0x007a3190_turns_a_held_creatures_0_into_disabled() {
        let (w, c) = mover(true);
        assert_eq!(filter(&w, c, 0), DISABLED);
    }

    /// 0x007A3199 (`CMP ESI, 0x2`): an answer of 2 is filtered as 0 is.
    #[test]
    fn filter_move_result_0x007a3190_turns_a_held_creatures_2_into_disabled() {
        let (w, c) = mover(true);
        assert_eq!(filter(&w, c, 2), DISABLED);
    }

    /// 0x007A31AF (`JNZ` not taken, `MOV EAX, ESI` at 0x007A31B1): a creature hold position does not block keeps its 0 and 2.
    #[test]
    fn filter_move_result_0x007a3190_keeps_0_and_2_of_a_creature_not_held() {
        let (w, c) = mover(false);
        assert_eq!(filter(&w, c, 0), 0);
        assert_eq!(filter(&w, c, 2), 2);
    }

    /// 0x007A319C (`JNZ 0x007a31b1`): any other answer, done (1) or a failure, stands even for a held creature.
    #[test]
    fn filter_move_result_0x007a3190_passes_other_answers_through_for_a_held_creature() {
        let (w, c) = mover(true);
        assert_eq!(filter(&w, c, 1), 1);
        assert_eq!(filter(&w, c, FAILED), FAILED);
        assert_eq!(filter(&w, c, 3), 3);
    }
}

/// `CSSubActionHandler::MoveBlockedByHoldPosition` (0x007A2AE0): a creature whose effects disable movement is held; else a
/// party member of an existing party with HoldPositions set, running its own command of a type that respects it.
#[cfg(test)]
mod move_blocked_by_hold_position_tests {
    use super::{TABLE_COMMANDS, move_blocked_by_hold_position};
    use crate::game::combat::attack::swing::FLAG_MOVEMENT_DISABLED;
    use crate::game::commands::WAIT;
    use crate::game::effects::EffectData;
    use crate::math::Vec3;
    use crate::test_support::{creature, world};
    use crate::{
        game::commands::{CommandData, MOVE_TO_LOCATION},
        world::World,
    };

    /// commands.gda whose `RespectHoldPosition` is 1 for a move to a location and 0 for a wait.
    struct Rows;

    impl crate::world::game::Data for Rows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            if table != TABLE_COMMANDS || column != "RespectHoldPosition" {
                return None;
            }
            match row {
                MOVE_TO_LOCATION => Some(1),
                WAIT => Some(0),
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

    /// An ACTIVE party member running its own move to a location, the party's HoldPositions set: held.
    fn held() -> (World, u32) {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        crate::game::party::membership::set_follower_state(&mut w, c, crate::game::party::membership::ACTIVE);
        w.add_command(
            c,
            CommandData {
                kind: MOVE_TO_LOCATION,
                ..CommandData::default()
            },
        );
        w.start_next(c);
        w.party_state.hold = true;
        (w, c)
    }

    fn blocked(w: &World, c: u32) -> bool {
        move_blocked_by_hold_position(w, Some(&Rows), c)
    }

    fn disable_movement(w: &mut World, c: u32) {
        w.get_mut(c).unwrap().effects.push(EffectData {
            flags: FLAG_MOVEMENT_DISABLED,
            ..EffectData::default()
        });
    }

    /// 0x007A2AE8-0x007A2AF1: effects disabling movement answer true before anything else is asked: a creature out of the
    /// party, with no command, no hold and no table.
    #[test]
    fn move_blocked_by_hold_position_0x007a2ae0_is_true_for_movement_disabled_by_effects() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        assert!(!move_blocked_by_hold_position(&w, None, c));
        disable_movement(&mut w, c);
        assert!(move_blocked_by_hold_position(&w, None, c));
    }

    /// 0x007A2AE8: an effect whose flags lack the movement bit does not block.
    #[test]
    fn move_blocked_by_hold_position_0x007a2ae0_ignores_other_effect_flags() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(c).unwrap().effects.push(EffectData {
            flags: crate::game::effects::FLAG_DISABLE_COMBAT,
            ..EffectData::default()
        });
        assert!(!blocked(&w, c));
    }

    /// 0x007A2B01: with no current command, a party member under HoldPositions is not held.
    #[test]
    fn move_blocked_by_hold_position_0x007a2ae0_is_false_with_no_current_command() {
        let (mut w, c) = held();
        assert!(blocked(&w, c));
        w.get_mut(c).unwrap().current = None;
        assert!(!blocked(&w, c));
    }

    /// 0x007A2B0C-0x007A2B10: the player's own order (+0x10 set) is not held.
    #[test]
    fn move_blocked_by_hold_position_0x007a2ae0_is_false_for_the_players_order() {
        let (mut w, c) = held();
        w.get_mut(c).unwrap().current.as_mut().unwrap().player_issued = true;
        assert!(!blocked(&w, c));
    }

    /// 0x007A2B12-0x007A2B1F: a creature out of the party (+0x4F8 clear) is not held.
    #[test]
    fn move_blocked_by_hold_position_0x007a2ae0_is_false_out_of_the_party() {
        let (mut w, c) = held();
        crate::game::party::membership::set_follower_state(&mut w, c, crate::game::party::membership::AVAILABLE);
        assert!(!blocked(&w, c));
    }

    /// 0x007A2B21-0x007A2B2A: with no party (`GetParty` 0) nobody is held, though the hold flag stays set.
    #[test]
    fn move_blocked_by_hold_position_0x007a2ae0_is_false_with_no_party() {
        let (mut w, c) = held();
        let party = w.party();
        w.destroy(party);
        assert!(w.party_state.hold);
        assert!(!blocked(&w, c));
    }

    /// 0x007A2B33-0x007A2B42: with the party's HoldPositions (+0xA4) clear, a party member is not held.
    #[test]
    fn move_blocked_by_hold_position_0x007a2ae0_is_false_with_hold_off() {
        let (mut w, c) = held();
        w.party_state.hold = false;
        assert!(!blocked(&w, c));
    }

    /// 0x007A2B44-0x007A2B56: the command type's `RespectHoldPosition` decides the rest: 1 held, 0 not, no table not.
    #[test]
    fn move_blocked_by_hold_position_0x007a2ae0_follows_the_types_respect_hold_position() {
        let (mut w, c) = held();
        assert!(blocked(&w, c));
        assert!(!move_blocked_by_hold_position(&w, None, c));
        w.get_mut(c).unwrap().current.as_mut().unwrap().kind = WAIT;
        assert!(!blocked(&w, c));
    }

    /// 0x007A2AE0-0x007A2B5A hold no store but the stack's: asking, held or by effects, leaves the command, the membership,
    /// the hold flag and the effects as they were, and the answer the same.
    #[test]
    fn move_blocked_by_hold_position_0x007a2ae0_changes_nothing() {
        let (mut w, c) = held();
        for disabled in [false, true] {
            if disabled {
                disable_movement(&mut w, c);
            }
            for _ in 0..2 {
                assert!(blocked(&w, c));
                let o = w.get(c).unwrap();
                let command = o.current.as_ref().unwrap();
                assert_eq!(command.kind, MOVE_TO_LOCATION);
                assert!(!command.player_issued);
                assert_eq!(o.effects.len(), usize::from(disabled));
                assert!(w.party_state.hold);
                assert!(crate::game::party::membership::is_active_party_member(&w, c));
            }
        }
    }
}

/// `Command::RespectsHoldPosition` (0x007420F0): whether a command's type keeps it held by the party's HoldPositions is
/// commands.gda's `RespectHoldPosition` for that type, false with no table or row; asked through
/// `MoveBlockedByHoldPosition` (0x007A2AE0).
#[cfg(test)]
mod respects_hold_position_tests {
    use super::{TABLE_COMMANDS, move_blocked_by_hold_position};
    use crate::game::commands::WAIT;
    use crate::math::Vec3;
    use crate::test_support::{creature, world};
    use crate::{
        game::commands::{CommandData, MOVE_TO_LOCATION},
        world::World,
    };

    /// A command type commands.gda has no row for here.
    const NO_ROW: i32 = 200;

    /// commands.gda whose `RespectHoldPosition` is 1 for a move to a location, 0 for a wait, and has no other row.
    struct Rows;

    impl crate::world::game::Data for Rows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            if table != TABLE_COMMANDS || column != "RespectHoldPosition" {
                return None;
            }
            match row {
                MOVE_TO_LOCATION => Some(1),
                WAIT => Some(0),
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

    /// A party member running its own (not the player's) command of `kind`, with the party's HoldPositions set: only the
    /// command's type is left to decide whether it is held.
    fn held_party_member(kind: i32) -> (World, u32) {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        crate::game::party::membership::set_follower_state(&mut w, c, crate::game::party::membership::ACTIVE);
        w.add_command(
            c,
            CommandData {
                kind,
                ..CommandData::default()
            },
        );
        w.start_next(c);
        w.party_state.hold = true;
        (w, c)
    }

    /// 0x007420F1 and 0x0074210D: the type's own row answers; 1 for a move to a location holds it, 0 for a wait does not.
    #[test]
    fn respects_hold_position_0x007420f0_answers_the_types_row() {
        let (w, c) = held_party_member(MOVE_TO_LOCATION);
        assert!(move_blocked_by_hold_position(&w, Some(&Rows), c));
        let (w, c) = held_party_member(WAIT);
        assert!(!move_blocked_by_hold_position(&w, Some(&Rows), c));
    }

    /// 0x00742108 and 0x00A2CD2C: with no commands.gda the zeroed answer stands, false, for a type whose row would hold it.
    #[test]
    fn respects_hold_position_0x007420f0_is_false_without_a_table() {
        let (w, c) = held_party_member(MOVE_TO_LOCATION);
        assert!(move_blocked_by_hold_position(&w, Some(&Rows), c));
        assert!(!move_blocked_by_hold_position(&w, None, c));
    }

    /// 0x00742108 and 0x00742112: a type commands.gda has no row for leaves the zeroed answer, false.
    #[test]
    fn respects_hold_position_0x007420f0_is_false_without_a_row() {
        let (w, c) = held_party_member(NO_ROW);
        assert!(!move_blocked_by_hold_position(&w, Some(&Rows), c));
    }
}

/// `Commands::SendCommandComplete` (0x00743DD0): the COMMAND_COMPLETE every command's end raises (`Commands::EndShared`
/// 0x00746900), what it carries, and whether it runs inside the end or waits for the queue's drain.
#[cfg(test)]
mod send_command_complete_tests {
    use crate::game::commands::{CLEARED, COMMAND_COMPLETE, PATH_ACTION_REQUIRED, SUCCESSFUL, USE_ABILITY, WAIT};
    use crate::math::Vec3;
    use crate::scripting::events::{Dispatched, EventData, Scripts, end_finished_command};
    use crate::scripting::machine::{Op, Script};
    use crate::scripting::value::OBJECT_INVALID;
    use crate::test_support::{creature, world};
    use crate::world::World;
    use crate::world::state::object::ObjectType;
    use crate::{game::commands::CommandData, scripting::events::Queued};
    use std::sync::Arc;

    /// A status no end gives but a failure: the command ends at once with it.
    const FAILURE: i32 = -3;

    /// The scripts: `s`, which returns at once.
    struct Table;

    impl Scripts for Table {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            (name == "s").then(|| Arc::new(Script::assemble("s", vec![Op::Retn])))
        }
    }

    /// The COMMAND_COMPLETEs waiting on the queue, in order.
    fn completes(w: &mut World) -> Vec<Queued> {
        std::iter::from_fn(|| w.next_due())
            .filter(|q| q.event.kind == COMMAND_COMPLETE)
            .collect()
    }

    /// The one COMMAND_COMPLETE waiting.
    fn complete_event(w: &mut World) -> EventData {
        let mut all = completes(w);
        assert_eq!(all.len(), 1);
        all.remove(0).event
    }

    /// Int `i` as the scripts read it (`GetEventInteger`: 0 where it is not set).
    fn int(e: &EventData, i: usize) -> i32 {
        e.ints.get(i).copied().unwrap_or(0)
    }

    /// Object `i` as the scripts read it (`GetEventObject`: -1 where it is not set).
    fn object(e: &EventData, i: usize) -> u32 {
        e.objects.get(i).copied().unwrap_or(OBJECT_INVALID)
    }

    /// `object` running `command`, which then ends at once with `status` (a failure, 0x0073D436).
    fn ended(w: &mut World, object: u32, command: CommandData, status: i32) -> EventData {
        w.add_command(object, command);
        assert!(w.start_next(object).is_some());
        let _ = completes(w);
        w.complete(object, status);
        complete_event(w)
    }

    fn command(kind: i32, ints: Vec<i32>, objects: Vec<u32>) -> CommandData {
        CommandData {
            kind,
            ints,
            objects,
            ..CommandData::default()
        }
    }

    /// 0x00743E57 (type 0x24), 0x00743E63 and 0x00743F0E-0x00743F16 (the object its creator and target), 0x00743E74
    /// (SetObject(0, the object)).
    #[test]
    fn send_command_complete_0x00743dd0_is_from_and_to_the_object_which_is_object_0() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let e = ended(&mut w, c, command(WAIT, vec![], vec![]), FAILURE);
        assert_eq!(
            (e.kind, e.creator, e.target, object(&e, 0)),
            (COMMAND_COMPLETE, c, c, c)
        );
    }

    /// 0x00743E27 (GetObject(0) of the command's parameters) and 0x00743E1A (-1 for a command without them): object 1.
    #[test]
    fn send_command_complete_0x00743dd0_object_1_is_the_commands_object_0_or_none() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let t = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        let e = ended(&mut w, c, command(WAIT, vec![], vec![t, c]), FAILURE);
        assert_eq!(object(&e, 1), t);
        let e = ended(&mut w, c, command(WAIT, vec![], vec![]), FAILURE);
        assert_eq!(object(&e, 1), OBJECT_INVALID);
    }

    /// 0x00743E85 (int 0 the type byte) and 0x00743E99 (int 1 the status, +0x50).
    #[test]
    fn send_command_complete_0x00743dd0_ints_0_and_1_are_the_type_and_the_status() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let e = ended(&mut w, c, command(WAIT, vec![], vec![]), FAILURE);
        assert_eq!((int(&e, 0), int(&e, 1)), (WAIT, FAILURE));
    }

    /// 0x00743EA8 (`CMP byte ptr [EDI + 0x2], 0x19`) and 0x00743EB2: a use-ability command's int 2 is its own int 0, the
    /// ability; another type with the same int leaves int 2 unset, read as 0.
    #[test]
    fn send_command_complete_0x00743dd0_int_2_is_a_use_abilitys_ability() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let e = ended(&mut w, c, command(USE_ABILITY, vec![7], vec![c]), FAILURE);
        assert_eq!(int(&e, 2), 7);
        let e = ended(&mut w, c, command(WAIT, vec![7], vec![]), FAILURE);
        assert_eq!(int(&e, 2), 0);
    }

    /// 0x00743EC3 (status -9), 0x00743ED8 (a creature) and 0x00743EE8 (SetObject(2, PathBlocker)): a creature's
    /// PATH_ACTION_REQUIRED carries its blocker as object 2; another status, or an object that is no creature, does not.
    #[test]
    fn send_command_complete_0x00743dd0_object_2_is_a_creatures_path_blocker_at_minus_9() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(2.0, 0.0, 0.0));
        w.path_blockers.insert(c, p);
        let e = ended(&mut w, c, command(WAIT, vec![], vec![]), PATH_ACTION_REQUIRED);
        assert_eq!((int(&e, 1), object(&e, 2)), (PATH_ACTION_REQUIRED, p));
        let e = ended(&mut w, c, command(WAIT, vec![], vec![]), FAILURE);
        assert_eq!(object(&e, 2), OBJECT_INVALID);
        let e = ended(&mut w, p, command(WAIT, vec![], vec![]), PATH_ACTION_REQUIRED);
        assert_eq!(object(&e, 2), OBJECT_INVALID);
    }

    /// 0x00743EED (+0x4C = 1) and 0x00743EFA (RunEventScript 0x00698960): the step's head ends a finished command
    /// immediately, so its COMMAND_COMPLETE runs on the object's script inside the end and is not left on the queue.
    #[test]
    fn send_command_complete_0x00743dd0_an_immediate_end_runs_the_event_at_once() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(c).unwrap().script = "s".into();
        w.add_command(c, command(WAIT, vec![], vec![]));
        assert!(w.start_next(c).is_some());
        w.complete(c, SUCCESSFUL);
        w.step += 1;
        let _ = completes(&mut w);
        let mut done = Dispatched::default();
        end_finished_command(&mut w, Some(&mut Table), None, c, &mut done);
        let ran: Vec<_> = done.ran.iter().map(|r| (r.0.as_str(), r.1, r.2, r.3.is_ok())).collect();
        assert_eq!(ran, [("s", c, COMMAND_COMPLETE, true)]);
        assert!(completes(&mut w).is_empty());
    }

    /// 0x00743F01-0x00743F2C (`AddEventDeltaTime(0, 0, id, id, 10, ev)`): an end that is not immediate, a clear's, queues
    /// its COMMAND_COMPLETE due now, to the object, for the next drain; nothing runs inside the end.
    #[test]
    fn send_command_complete_0x00743dd0_any_other_end_queues_the_event_due_now() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.add_command(c, command(WAIT, vec![], vec![]));
        assert!(w.start_next(c).is_some());
        let _ = completes(&mut w);
        w.now = 4.0;
        w.clear_all_commands(c);
        let mut queued = completes(&mut w);
        assert_eq!(queued.len(), 1);
        let q = queued.remove(0);
        assert_eq!((q.at, q.event.target, int(&q.event, 1)), (4.0, c, CLEARED));
    }

    /// 0x00743F2C against 0x00743EFA: a clear's event goes through `AddEventDeltaTime` (0x0064ACE0), which only the AI
    /// master's update delivers, so it waits while the world is held and comes once it is let go; an immediate end's, run
    /// by `RunEventScript` inside the end, waits for no hold.
    #[test]
    fn send_command_complete_0x00743dd0_a_held_world_keeps_a_clears_event_and_not_an_immediate_ends() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.add_command(c, command(WAIT, vec![], vec![]));
        assert!(w.start_next(c).is_some());
        let _ = completes(&mut w);
        w.set_held(true);
        w.clear_all_commands(c);
        assert!(completes(&mut w).is_empty());
        w.set_held(false);
        assert_eq!(int(&complete_event(&mut w), 1), CLEARED);

        w.add_command(c, command(WAIT, vec![], vec![]));
        assert!(w.start_next(c).is_some());
        let _ = completes(&mut w);
        w.set_held(true);
        w.complete(c, FAILURE);
        assert_eq!(int(&complete_event(&mut w), 1), FAILURE);
    }
}

/// `CCCombatData::ClearTargetIfGone` (0x007C3490): a creature's attack target put back to none when it is gone or dead.
#[cfg(test)]
mod clear_target_if_gone_tests {
    use crate::math::Vec3;
    use crate::test_support::{creature, set_health, world};
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// An attacker and its target, both alive (health 5), in one area.
    fn pair() -> (World, u32, u32) {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let t = creature(&mut w, area, 1, Vec3::new(1.0, 0.0, 0.0));
        set_health(&mut w, a, 5.0);
        set_health(&mut w, t, 5.0);
        w.get_mut(a).unwrap().creature.attack_target = Some(t);
        (w, a, t)
    }

    fn target(w: &World, a: u32) -> Option<u32> {
        w.get(a).unwrap().creature.attack_target
    }

    /// `GetObjectById` (0x005D5BE0) finds no object (`JZ` at 0x007C34A4): a target destroyed since is put back to none
    /// (0x007C34B2).
    #[test]
    fn clear_target_if_gone_0x007c3490_clears_a_target_no_object_answers_to() {
        let (mut w, a, t) = pair();
        w.destroy(t);
        assert_eq!(target(&w, a), Some(t), "the destruction itself leaves the record");
        w.clear_target_if_gone(a);
        assert_eq!(target(&w, a), None);
    }

    /// `ForScript_IsDead` (0x00695300) answers 1, the health at or below 0 (0x007C34AD): the target is put back to none.
    #[test]
    fn clear_target_if_gone_0x007c3490_clears_a_dead_target() {
        for health in [0.0, -3.0, 0.5] {
            let (mut w, a, t) = pair();
            set_health(&mut w, t, health);
            w.clear_target_if_gone(a);
            assert_eq!(target(&w, a), None, "health {health}");
        }
    }

    /// A target found and alive (health above 0, truncated to at least 1) is kept (0x007C34B0 to 0x007C34B9).
    #[test]
    fn clear_target_if_gone_0x007c3490_keeps_a_living_target() {
        for health in [1.0, 1.5, 50.0] {
            let (mut w, a, t) = pair();
            set_health(&mut w, t, health);
            w.clear_target_if_gone(a);
            assert_eq!(target(&w, a), Some(t), "health {health}");
        }
    }

    /// Dead is the object's own slot 0x120 at or below 0 (0x00695302..0x0069530E), whatever its kind: a placeable target
    /// of health 0 is cleared, one of health 10 kept.
    #[test]
    fn clear_target_if_gone_0x007c3490_reads_a_placeables_own_health() {
        for (health, kept) in [(0, false), (10, true)] {
            let (mut w, a, _) = pair();
            let area = w.get(a).unwrap().area;
            let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
            w.get_mut(p).unwrap().state.insert("health", health);
            w.get_mut(a).unwrap().creature.attack_target = Some(p);
            w.clear_target_if_gone(a);
            assert_eq!(target(&w, a), kept.then_some(p), "health {health}");
        }
    }

    /// No target (-1, no object) stays none: the write at 0x007C34B2 puts back what was there.
    #[test]
    fn clear_target_if_gone_0x007c3490_leaves_no_target_as_none() {
        let (mut w, a, _) = pair();
        w.get_mut(a).unwrap().creature.attack_target = None;
        w.clear_target_if_gone(a);
        assert_eq!(target(&w, a), None);
    }

    /// Only the creature asked about is checked: another creature's dead target stays until its own turn.
    #[test]
    fn clear_target_if_gone_0x007c3490_clears_only_its_own_creatures_target() {
        let (mut w, a, t) = pair();
        let area = w.get(a).unwrap().area;
        let b = creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(b).unwrap().creature.attack_target = Some(t);
        set_health(&mut w, t, 0.0);
        w.clear_target_if_gone(a);
        assert_eq!(target(&w, a), None);
        assert_eq!(target(&w, b), Some(t));
    }
}

/// `Commands::EndShared` (0x00746900): what every command's end does, its COMMAND_COMPLETE gated by the record's +8
/// (`CommandData::silent`), and the creature's part.
#[cfg(test)]
mod end_shared_tests {
    use crate::game::commands::{COMMAND_COMPLETE, PLAY_ANIMATION, SHEATHING, SUCCESSFUL, WAIT};
    use crate::math::Vec3;
    use crate::scripting::events::{Dispatched, Scripts, end_finished_command};
    use crate::scripting::machine::{Op, Script};
    use crate::test_support::{creature, world};
    use crate::world::World;
    use crate::world::state::object::ObjectType;
    use crate::{game::commands::CommandData, scripting::events::Queued};
    use std::sync::Arc;

    /// A status no end gives but a failure: the command ends at once with it.
    const FAILURE: i32 = -3;

    /// The scripts: `s`, which returns at once.
    struct Table;

    impl Scripts for Table {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            (name == "s").then(|| Arc::new(Script::assemble("s", vec![Op::Retn])))
        }
    }

    fn wait(silent: bool) -> CommandData {
        CommandData {
            kind: WAIT,
            silent,
            ..CommandData::default()
        }
    }

    /// The COMMAND_COMPLETEs waiting on the queue, each as its type and status.
    fn completes(w: &mut World) -> Vec<(i32, i32)> {
        std::iter::from_fn(|| w.next_due())
            .filter(|q: &Queued| q.event.kind == COMMAND_COMPLETE)
            .map(|q| (q.event.ints[0], q.event.ints[1]))
            .collect()
    }

    /// `object` running `command`, which then ends at once with `status`.
    fn end(w: &mut World, object: u32, command: CommandData, status: i32) {
        w.add_command(object, command);
        assert!(w.start_next(object).is_some());
        w.complete(object, status);
    }

    /// 0x007469E5 (`SetCurrentCommand` 0x0073CB20): the ended command is kept as the previous one, for a creature and for an
    /// object that is none, however it ended.
    #[test]
    fn end_shared_0x00746900_keeps_the_command_as_the_previous_one() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        for o in [c, p] {
            end(
                &mut w,
                o,
                CommandData {
                    ints: vec![5],
                    ..wait(false)
                },
                FAILURE,
            );
            assert_eq!(
                w.get(o).unwrap().previous.as_ref().map(|q| (q.kind, q.ints.clone())),
                Some((WAIT, vec![5]))
            );
        }
        w.add_command(c, wait(true));
        assert!(w.start_next(c).is_some());
        w.clear_all_commands(c);
        assert!(w.get(c).unwrap().previous.as_ref().is_some_and(|q| q.silent));
    }

    /// `SetCurrentCommand` (0x0073CB20): a previous command already held is released (`CommandPool::Release` 0x0066DE30 at
    /// 0x0073CB42) and the new one written over it (0x0073CB4B): only the latest ended command is the previous one.
    #[test]
    fn set_current_command_0x0073cb20_replaces_the_previous_command() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        // A failure ends the command at once (a success only marks it finished for the next step's end).
        for n in [1, 2] {
            end(
                &mut w,
                c,
                CommandData {
                    ints: vec![n],
                    ..wait(false)
                },
                FAILURE,
            );
        }
        assert_eq!(
            w.get(c).unwrap().previous.as_ref().map(|q| q.ints.clone()),
            Some(vec![2])
        );
    }

    /// 0x007469EA (`CMP dword ptr [EBX + 0x8], 0x0`): a command with +8 set (the constructor's 1, 0x00741F1D: a script's)
    /// sends COMMAND_COMPLETE at its end; one with it clear sends none, a failure's or a clear's alike.
    #[test]
    fn end_shared_0x00746900_sends_command_complete_only_with_the_records_8_set() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let _ = completes(&mut w);
        end(&mut w, c, wait(false), FAILURE);
        assert_eq!(completes(&mut w), [(WAIT, FAILURE)]);
        end(&mut w, c, wait(true), FAILURE);
        assert!(completes(&mut w).is_empty());
        w.add_command(c, wait(true));
        assert!(w.start_next(c).is_some());
        w.clear_all_commands(c);
        assert!(completes(&mut w).is_empty());
        assert!(!CommandData::default().silent, "the constructor sets +8");
    }

    /// QueueNewCommand's last argument 0 (stored at +8, 0x0073D03A) for the engine's idle commands: the twitch's two
    /// PlayAnimations (0x006AB838, 0x006AB8C5), RecheckWeaponsDrawn's Sheathing (0x006A865E) and EnterCombat's and
    /// LeaveCombat's (0x006ABB0F, 0x006ABD15): none of them sends COMMAND_COMPLETE.
    #[test]
    fn end_shared_0x00746900_the_engines_idle_commands_send_no_command_complete() {
        let twitch = crate::animation::idle_twitch::queued_commands(true, crate::animation::idle_twitch::TWITCH_FIRST);
        assert_eq!(
            twitch.iter().map(|c| (c.kind, c.silent)).collect::<Vec<_>>(),
            [(PLAY_ANIMATION, true), (PLAY_ANIMATION, true)]
        );
        for fighting in [true, false] {
            let c = crate::game::carry_out::sheathing_command(fighting, || 0);
            assert_eq!((c.kind, c.silent), (SHEATHING, true));
        }
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(c)
            .unwrap()
            .state
            .insert(crate::world::creature::drawn_weapons::TEMPLATE_DRAWN, 1);
        assert_eq!(
            crate::world::creature::drawn_weapons::recheck_weapons_drawn(&mut w, c, false),
            crate::world::creature::drawn_weapons::Recheck::Queued
        );
        let queued = w.get(c).unwrap().commands.back().cloned().unwrap();
        assert_eq!((queued.kind, queued.silent), (SHEATHING, true));
        let _ = completes(&mut w);
        assert!(w.start_next(c).is_some());
        w.clear_all_commands(c);
        assert!(completes(&mut w).is_empty());
    }

    /// 0x007469EE then 0x007469F9: with no COMMAND_COMPLETE sent, the creature's part follows at once; a failed silent
    /// command's cast record is reset before anything else is started, where a sending one's waits for its event.
    #[test]
    fn end_shared_0x00746900_a_silent_end_resets_the_creature_at_once() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.add_command(c, wait(true));
        assert!(w.start_next(c).is_some());
        w.get_mut(c).unwrap().creature.cast.ability = 9;
        w.complete(c, FAILURE);
        assert_eq!(w.get(c).unwrap().creature.cast, crate::game::combat::CastRecord::RESET);
    }

    /// 0x007469EA at the step's head: a finished silent command ends with no event of its own, so an earlier end's
    /// COMMAND_COMPLETE still waiting on the queue is not run as if it were this one's (`end_finished_command`).
    #[test]
    fn end_shared_0x00746900_a_silent_end_at_the_step_runs_no_earlier_event() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(c).unwrap().script = "s".into();
        end(&mut w, c, wait(false), FAILURE);
        w.add_command(c, wait(true));
        assert!(w.start_next(c).is_some());
        w.complete(c, SUCCESSFUL);
        w.step += 1;
        let mut done = Dispatched::default();
        end_finished_command(&mut w, Some(&mut Table), None, c, &mut done);
        assert!(done.ran.is_empty());
        assert!(w.get(c).unwrap().previous.as_ref().is_some_and(|q| q.silent));
        assert_eq!(completes(&mut w), [(WAIT, FAILURE)]);
    }

    /// 0x00746A04 (slot +0x10 null): an object that is no creature has none of the creature's part; a creature's end asks
    /// the host for it (`World::command_ends`).
    #[test]
    fn end_shared_0x00746900_only_a_creature_has_the_creature_part() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.command_ends.clear();
        end(&mut w, p, wait(false), FAILURE);
        // The next start lets the held end finish (its event not delivered, `World::finish_ends`).
        w.add_command(p, wait(false));
        let _ = w.start_next(p);
        assert!(w.command_ends.iter().all(|e| e.object != p));
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        end(&mut w, c, wait(true), FAILURE);
        assert!(w.command_ends.iter().any(|e| e.object == c));
    }

    /// 0x00746A88 (`ResumeLookAt` 0x006A0040) and 0x00746A90 (`ResetTwitchCountdown(0)` 0x006A59D0): every end of a
    /// creature's command, a silent one's too, resumes its look-at and rolls its twitch countdown again.
    #[test]
    fn end_shared_0x00746900_resumes_the_look_at_and_resets_the_twitch() {
        for silent in [false, true] {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            w.commands_ended.clear();
            w.twitch_resets.clear();
            end(&mut w, c, wait(silent), FAILURE);
            assert!(w.commands_ended.contains(&c), "silent {silent}");
            assert!(w.twitch_resets.contains(&c), "silent {silent}");
        }
    }

    /// 0x00746AD3-0x00746AE1: the root motion's ease and lunge bytes cleared at any command's end.
    #[test]
    fn end_shared_0x00746900_clears_the_root_motion_flags() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(c).unwrap().creature.lunging = true;
        end(&mut w, c, wait(true), FAILURE);
        assert!(!w.get(c).unwrap().creature.lunging);
    }

    /// 0x00746A6F (`ReleaseLookAtAndProjectiles` 0x00745D70): a shot loaded and not fired is let go at the command's end,
    /// the look-at's loaded byte cleared and the projectile made taken off the creature's queue.
    #[test]
    fn end_shared_0x00746900_lets_go_the_loaded_shot() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(c).unwrap().creature.loaded.on_anim_event_projectile_load(7);
        end(&mut w, c, wait(true), FAILURE);
        let loaded = &w.get(c).unwrap().creature.loaded;
        assert!(!loaded.look_loaded);
        assert!(loaded.queue.is_empty());
    }

    /// 0x00746A97-0x00746AB5: both hands' attack records put back to result 0, target -1 and effect -1; 0x00746A7A and
    /// 0x00746A85: the combat data's attack and aim loop times zeroed.
    #[test]
    fn end_shared_0x00746900_resets_both_hands_attack_records_and_the_times() {
        use crate::game::combat::attack::combat_data::Hand;
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let record = &mut w.get_mut(c).unwrap().creature.attack;
        record.hands = [Hand {
            result: 1,
            target: 5,
            effect: 3,
        }; 2];
        record.duration = Some(1.5);
        record.aim_loop = Some(0.5);
        w.add_command(c, wait(false));
        assert!(w.start_next(c).is_some());
        w.clear_all_commands(c);
        let record = &w.get(c).unwrap().creature.attack;
        for hand in record.hands {
            assert_eq!(
                (hand.result, hand.target, hand.effect),
                (0, crate::scripting::value::OBJECT_INVALID, -1)
            );
        }
        assert_eq!((record.duration, record.aim_loop), (None, None));
    }

    /// 0x00746ABF (`CastRecord::Reset` 0x00695420): the cast record is reset at a command's end, here a clear's, whose
    /// queued COMMAND_COMPLETE the reset does not wait for.
    #[test]
    fn end_shared_0x00746900_resets_the_cast_record() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.add_command(c, wait(false));
        assert!(w.start_next(c).is_some());
        w.get_mut(c).unwrap().creature.cast.ability = 9;
        w.clear_all_commands(c);
        assert_eq!(w.get(c).unwrap().creature.cast, crate::game::combat::CastRecord::RESET);
    }

    /// 0x007469EE under `PlayAnimationEnd` (0x00746E80), which deactivates a marked object after the shared end: a silent
    /// PlayAnimation's end runs no COMMAND_COMPLETE handler, so nothing is kept for a later event to be taken as its own; a
    /// sending one's is kept until its event is delivered.
    #[test]
    fn end_shared_0x00746900_a_silent_ends_deactivation_waits_for_no_event() {
        for silent in [true, false] {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            w.get_mut(c).unwrap().deactivating = true;
            let twitch = CommandData {
                kind: PLAY_ANIMATION,
                silent,
                ..CommandData::default()
            };
            end(&mut w, c, twitch, FAILURE);
            let o = w.get(c).unwrap();
            assert!(!o.active && !o.deactivating, "silent {silent}");
            assert_eq!(w.deactivated_at_end.contains_key(&c), !silent, "silent {silent}");
        }
    }
}

#[cfg(test)]
mod execute_effect_end_tests {
    use crate::ai::movement::{INTERACTION_COUNT, MANUAL_PLACEMENT, set_controller_interaction_count};
    use crate::animation::sync_align::REVERSE_RATE;
    use crate::game::commands::{CLEARED, EXECUTE_EFFECT, SUCCESSFUL};
    use crate::game::effects::animation::{EFFECT_KNOCKDOWN, PARALYZE_PRIORITY, TYPE_PARALYZE};
    use crate::game::{combat::attack::FAILED, commands::CommandData, effects::EffectData};
    use crate::math::Vec3;
    use crate::test_support::{creature, world};
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// The statuses an end can carry: an arrival, a failure, a clear.
    const STATUSES: [i32; 3] = [SUCCESSFUL, FAILED, CLEARED];

    fn execute_effect() -> CommandData {
        CommandData {
            kind: EXECUTE_EFFECT,
            ..CommandData::default()
        }
    }

    /// A sync record bound to `partner` and walking at a positive rate.
    fn running_rate(w: &mut World, owner: u32, partner: u32) {
        let r = w.sync_align_mut(owner).record_mut();
        r.creature = Some(partner);
        r.a = Some(1);
        r.b = Some(2);
        r.rate = 1.0;
    }

    fn rate(w: &World, owner: u32) -> f32 {
        w.sync_aligns[&owner].record().unwrap().rate
    }

    /// A paralysis as its handler leaves it (`ApplyParalyze` 0x007A05B0: priority 998 at 0x007A05D0).
    fn paralysis(id: i32) -> EffectData {
        EffectData {
            id,
            kind: TYPE_PARALYZE,
            priority: PARALYZE_PRIORITY,
            ..EffectData::default()
        }
    }

    /// 0x0074727F: a creature's 32 end, whatever its status, sets its controller interaction count to exactly 1
    /// (`SetControllerInteractionCount(1)` 0x0069EBB0), from 0 as from 2.
    #[test]
    fn execute_effect_end_0x00747250_sets_the_interaction_count_to_one() {
        for status in STATUSES {
            for before in [0, 2] {
                let (mut w, area) = world();
                let c = creature(&mut w, area, 0, Vec3::ZERO);
                set_controller_interaction_count(&mut w, c, before);
                w.command_ended(c, &execute_effect(), status, false);
                assert_eq!(
                    w.get(c).unwrap().state.get(INTERACTION_COUNT),
                    Some(&1),
                    "status {status}, before {before}"
                );
            }
        }
    }

    /// 0x0074728E: the creature's slot +0x178 (`EndManualPlacement` 0x006BA870) clears the manual placement the sync effect set
    /// and asks for the creature's snap to the ground, whatever the status.
    #[test]
    fn execute_effect_end_0x00747250_ends_the_manual_placement_with_a_snap() {
        for status in STATUSES {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            w.get_mut(c).unwrap().state.insert(MANUAL_PLACEMENT, 1);
            w.command_ended(c, &execute_effect(), status, false);
            assert!(
                !w.get(c).unwrap().state.contains_key(MANUAL_PLACEMENT),
                "status {status}"
            );
            assert_eq!(w.placement_snaps, [c], "status {status}");
        }
    }

    /// 0x00747298 then 0x0074729F: a creature's running sync rate turns to the reverse (`ReverseIfPositive` 0x007C1A30), and
    /// the partner its link names, bound back to it, has its rate stopped (`StopPartnerRate` 0x007C1EA0), whatever the status.
    #[test]
    fn execute_effect_end_0x00747250_reverses_the_rate_and_stops_the_partners() {
        for status in STATUSES {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let partner = creature(&mut w, area, 1, Vec3::ZERO);
            running_rate(&mut w, c, partner);
            running_rate(&mut w, partner, c);
            w.sync_align_mut(c).partner = Some(partner);
            w.command_ended(c, &execute_effect(), status, false);
            assert_eq!(rate(&w, c), REVERSE_RATE, "status {status}");
            assert_eq!(rate(&w, partner), 0.0, "status {status}");
        }
    }

    /// 0x0074726B: an object that is no creature (slot 0x10 null) has none of the creature's part: its sync rate runs on.
    #[test]
    fn execute_effect_end_0x00747250_leaves_a_non_creatures_rate() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let partner = creature(&mut w, area, 0, Vec3::ZERO);
        running_rate(&mut w, p, partner);
        w.command_ended(p, &execute_effect(), SUCCESSFUL, false);
        assert_eq!(rate(&w, p), 1.0);
        assert!(w.placement_snaps.is_empty());
    }

    /// 0x007472A5..0x007472C9: a paralysis (type 8) on top of the creature's effects (+0x158) has the holder's slot 0x4C called
    /// with 0, the creature's `SetAnimationPaused(false)` (0x0069F590): its look-at enabled again, whatever the status.
    #[test]
    fn execute_effect_end_0x00747250_resumes_the_animation_under_a_top_paralysis() {
        for status in STATUSES {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            w.get_mut(c).unwrap().effects.push(paralysis(1));
            w.command_ended(c, &execute_effect(), status, false);
            assert_eq!(w.look_at_switches, [(c, true)], "status {status}");
        }
    }

    /// 0x007472B6/0x007472BC: with no top effect, or a top that is not a paralysis (a knockdown above it), nothing is resumed;
    /// a paralysis held under another top does not count, only the top's type is compared.
    #[test]
    fn execute_effect_end_0x00747250_resumes_nothing_without_a_top_paralysis() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.command_ended(c, &execute_effect(), SUCCESSFUL, false);
        assert!(w.look_at_switches.is_empty(), "no top effect");
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let o = w.get_mut(c).unwrap();
        o.effects.push(paralysis(1));
        o.effects.push(EffectData {
            id: 2,
            kind: EFFECT_KNOCKDOWN,
            animation: 1,
            priority: PARALYZE_PRIORITY + 1,
            ..EffectData::default()
        });
        w.command_ended(c, &execute_effect(), SUCCESSFUL, false);
        assert!(w.look_at_switches.is_empty(), "a knockdown on top");
    }

    /// 0x007472CF: EndShared runs at every 32 end, for a creature and for any other object: the command kept as the previous
    /// one and its end handed on.
    #[test]
    fn execute_effect_end_0x00747250_runs_the_shared_end() {
        for status in STATUSES {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
            for o in [c, p] {
                w.command_ended(o, &execute_effect(), status, false);
                let previous = w.get(o).unwrap().previous.as_ref().map(|d| d.kind);
                assert_eq!(previous, Some(EXECUTE_EFFECT), "status {status}, object {o}");
                assert!(w.commands_ended.contains(&o), "status {status}, object {o}");
            }
        }
    }
}

#[cfg(test)]
mod play_animation_end_tests {
    use crate::animation::sync_align::REVERSE_RATE;
    use crate::game::commands::{CLEARED, PLAY_ANIMATION, SUCCESSFUL, WAIT};
    use crate::game::{combat::attack::FAILED, commands::CommandData};
    use crate::math::Vec3;
    use crate::test_support::{creature, world};
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// The statuses an end can carry: an arrival, a failure, a clear.
    const STATUSES: [i32; 3] = [SUCCESSFUL, FAILED, CLEARED];

    fn play() -> CommandData {
        CommandData {
            kind: PLAY_ANIMATION,
            ..CommandData::default()
        }
    }

    /// A sync record bound and walking at a positive rate.
    fn running_rate(w: &mut World, owner: u32, partner: u32) {
        let r = w.sync_align_mut(owner).record_mut();
        r.creature = Some(partner);
        r.a = Some(1);
        r.b = Some(2);
        r.rate = 1.0;
    }

    fn rate(w: &World, owner: u32) -> f32 {
        w.sync_aligns[&owner].record().unwrap().rate
    }

    /// 0x00746EC7: a creature's sync rate still running is turned to the reverse (`ReverseIfPositive` 0x007C1A30), whatever
    /// the status.
    #[test]
    fn play_animation_end_0x00746e80_reverses_a_creatures_running_sync_rate() {
        for status in STATUSES {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let partner = creature(&mut w, area, 0, Vec3::ZERO);
            running_rate(&mut w, c, partner);
            w.command_ended(c, &play(), status, false);
            assert_eq!(rate(&w, c), REVERSE_RATE, "status {status}");
        }
    }

    /// 0x00746EA9: an object whose creature cast is null has no sync record touched.
    #[test]
    fn play_animation_end_0x00746e80_touches_no_sync_record_of_a_non_creature() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let partner = creature(&mut w, area, 0, Vec3::ZERO);
        running_rate(&mut w, p, partner);
        w.command_ended(p, &play(), SUCCESSFUL, false);
        assert_eq!(rate(&w, p), 1.0);
    }

    /// 0x00746ED8: EndShared runs at every end, for a creature and for any other object: the command kept as the previous one.
    #[test]
    fn play_animation_end_0x00746e80_runs_the_shared_end_whatever_the_status() {
        for status in STATUSES {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
            for o in [c, p] {
                w.command_ended(o, &play(), status, false);
                let previous = w.get(o).unwrap().previous.as_ref().map(|d| d.kind);
                assert_eq!(previous, Some(PLAY_ANIMATION), "status {status}, object {o}");
                assert!(w.commands_ended.contains(&o), "status {status}, object {o}");
            }
        }
    }

    /// A creature with a plain and a static command waiting.
    fn queued(w: &mut World, area: u32) -> u32 {
        let c = creature(w, area, 0, Vec3::ZERO);
        let o = w.get_mut(c).unwrap();
        for is_static in [false, true] {
            o.commands.push_back(CommandData {
                kind: WAIT,
                is_static,
                ..CommandData::default()
            });
        }
        c
    }

    /// 0x00746ED0/0x00746EEF: a deactivation pending (+0x421) is carried out after the shared end by slot 0x140 with 0: the
    /// mark cleared, the object inactive, its non-static queue dropped; whatever the status.
    #[test]
    fn play_animation_end_0x00746e80_deactivates_an_object_marked_to() {
        for status in STATUSES {
            let (mut w, area) = world();
            let c = queued(&mut w, area);
            w.get_mut(c).unwrap().deactivating = true;
            w.command_ended(c, &play(), status, false);
            let o = w.get(c).unwrap();
            assert!(!o.active && !o.deactivating, "status {status}");
            assert_eq!(o.commands.len(), 1, "status {status}");
            assert!(o.commands[0].is_static, "status {status}");
        }
    }

    /// 0x00746EE1: with no deactivation pending the object stays active and its queue is untouched.
    #[test]
    fn play_animation_end_0x00746e80_leaves_an_unmarked_object_active() {
        for status in STATUSES {
            let (mut w, area) = world();
            let c = queued(&mut w, area);
            w.command_ended(c, &play(), status, false);
            let o = w.get(c).unwrap();
            assert!(o.active && !o.deactivating, "status {status}");
            assert_eq!(o.commands.len(), 2, "status {status}");
        }
    }

    /// The creature's slot 0x140 (`CCCreature::SetActive` 0x006B5D90): a member of the active party only has its mark cleared,
    /// and stays active with its queue.
    #[test]
    fn play_animation_end_0x00746e80_only_clears_a_party_members_mark() {
        let (mut w, area) = world();
        let c = queued(&mut w, area);
        let o = w.get_mut(c).unwrap();
        o.state.insert("follower_state", crate::game::party::membership::ACTIVE);
        o.deactivating = true;
        w.command_ended(c, &play(), SUCCESSFUL, false);
        let o = w.get(c).unwrap();
        assert!(o.active && !o.deactivating);
        assert_eq!(o.commands.len(), 2);
    }
}

/// The command handler's tables as `CSCommandHandler::Initialize` (0x00747480) fills them: each type's end handler, every one
/// reaching `Commands::EndShared` (0x00746900); the types `GetMovementMode` (0x00745250) answers; the deathblow table.
#[cfg(test)]
mod command_handler_initialize_tests {
    use crate::ai::movement::{INTERACTION_COUNT, set_controller_interaction_count};
    use crate::animation::sync_align::REVERSE_RATE;
    use crate::game::combat::CastRecord;
    use crate::game::commands::{
        COMMAND_COMPLETE, DEATHBLOW, DRIVE, EQUIP_ITEM, EXECUTE_EFFECT, FLY, MOVE_TO_LOCATION, MOVE_TO_OBJECT,
        MOVE_TO_POINTS, PLAY_ANIMATION, SUCCESSFUL, TURN, UNEQUIP_ITEM, USE_ABILITY, WAIT,
    };
    use crate::game::{combat::attack::FAILED, commands::CommandData};
    use crate::math::Vec3;
    use crate::test_support::{creature, world};
    use crate::world::World;

    /// The command types with an end in the table: 1 to 42 but 34 and 35, which `Initialize` leaves 0 (no store at +0x88 or
    /// +0x8C).
    fn handled_types() -> impl Iterator<Item = i32> {
        (1..=42).filter(|t| !matches!(t, 34 | 35))
    }

    fn of(kind: i32) -> CommandData {
        CommandData {
            kind,
            ..CommandData::default()
        }
    }

    /// The COMMAND_COMPLETEs waiting, each as its type and status.
    fn completes(w: &mut World) -> Vec<(i32, i32)> {
        std::iter::from_fn(|| w.next_due())
            .filter(|q| q.event.kind == COMMAND_COMPLETE)
            .map(|q| (q.event.ints[0], q.event.ints[1]))
            .collect()
    }

    /// Every type's end reaches EndShared (the stores of 0x00746900, e.g. 0x00747528, and each own end's chain to it): the
    /// command is kept as the previous one and COMMAND_COMPLETE goes out with its type and status.
    #[test]
    fn initialize_0x00747480_every_types_end_reaches_end_shared() {
        for kind in handled_types() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let _ = completes(&mut w);
            w.command_ended(c, &of(kind), SUCCESSFUL, true);
            assert_eq!(
                w.get(c).unwrap().previous.as_ref().map(|d| d.kind),
                Some(kind),
                "type {kind}"
            );
            assert!(w.commands_ended.contains(&c), "type {kind}");
            assert_eq!(completes(&mut w), [(kind, SUCCESSFUL)], "type {kind}");
        }
    }

    /// EndShared resets a creature's cast record (0x00746AB8) at the end of every type, not only a use's.
    #[test]
    fn initialize_0x00747480_every_types_end_resets_the_cast_record() {
        for kind in handled_types() {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            w.get_mut(c).unwrap().creature.cast.ability = 7;
            w.command_ended(c, &of(kind), SUCCESSFUL, false);
            assert_eq!(w.get(c).unwrap().creature.cast, CastRecord::RESET, "type {kind}");
        }
    }

    /// UseAbility's end is `UseAbilityEnd` (slot 0x64, 0x0074750F): a use that did not succeed has its conjure visual taken
    /// down by the ability (0x00746C29); one that succeeded, and another type's failure, do not.
    #[test]
    fn initialize_0x00747480_a_use_abilitys_end_is_use_ability_end() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let use_of = CommandData {
            kind: USE_ABILITY,
            ints: vec![10],
            ..CommandData::default()
        };
        w.command_ended(c, &use_of, SUCCESSFUL, false);
        assert!(w.failed_uses.is_empty());
        w.command_ended(c, &of(WAIT), FAILED, false);
        assert!(w.failed_uses.is_empty());
        w.command_ended(c, &use_of, FAILED, false);
        assert_eq!(w.failed_uses, [(c, 10)]);
    }

    /// The interaction count a creature's end leaves, from 0.
    fn count_after(kind: i32, status: i32) -> Option<i32> {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        set_controller_interaction_count(&mut w, c, 0);
        w.command_ended(c, &of(kind), status, false);
        w.get(c).unwrap().state.get(INTERACTION_COUNT).copied()
    }

    /// Deathblow's end is `DeathblowEnd` (slot 0x98, 0x00747774): whatever the status, the controller counted in again (1).
    #[test]
    fn initialize_0x00747480_a_deathblows_end_is_deathblow_end() {
        for status in [SUCCESSFUL, FAILED] {
            assert_eq!(count_after(DEATHBLOW, status), Some(1), "status {status}");
        }
        assert_eq!(
            count_after(WAIT, SUCCESSFUL),
            Some(0),
            "a wait's end is EndShared alone"
        );
    }

    /// ExecuteEffect's end is `ExecuteEffectEnd` (slot 0x80, 0x00747643): whatever the status, the controller counted in
    /// again (1).
    #[test]
    fn initialize_0x00747480_an_execute_effects_end_is_execute_effect_end() {
        for status in [SUCCESSFUL, FAILED] {
            assert_eq!(count_after(EXECUTE_EFFECT, status), Some(1), "status {status}");
        }
    }

    /// Fly's end is `FlyEnd` (slot 0xA8, 0x007477D4): whatever the status, the controller's collision enabled again, its
    /// interaction count 1.
    #[test]
    fn initialize_0x00747480_a_flys_end_is_fly_end() {
        for status in [SUCCESSFUL, FAILED] {
            assert_eq!(count_after(FLY, status), Some(1), "status {status}");
        }
    }

    /// PlayAnimation's end is `PlayAnimationEnd` (slot 0x38, 0x0074771A): a creature's running sync rate is reversed; a
    /// wait's end leaves it running.
    #[test]
    fn initialize_0x00747480_a_play_animations_end_is_play_animation_end() {
        let rate_after = |kind: i32| {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let partner = creature(&mut w, area, 0, Vec3::ZERO);
            let r = w.sync_align_mut(c).record_mut();
            r.creature = Some(partner);
            r.a = Some(1);
            r.b = Some(2);
            r.rate = 1.0;
            w.command_ended(c, &of(kind), SUCCESSFUL, false);
            w.sync_aligns[&c].record().unwrap().rate
        };
        assert_eq!(rate_after(PLAY_ANIMATION), REVERSE_RATE);
        assert_eq!(rate_after(WAIT), 1.0);
    }

    /// The move types' ends: MoveToLocation's (`MoveToLocationEnd` 0x00746D60 at +0x50, 0x00747558) and MoveToPoints'
    /// (0x00746DC0 at +0x58, 0x0074756C, a jump to it); MoveToObject's (`MoveToObjectEnd` 0x00746DD0 at +0x54, 0x00747580)
    /// and Drive's, the same (+0x84, 0x00747597): an end that is not a success drops the walk, a success does not. Turn's
    /// (`TurnEnd` 0x00746E10 at +0xA4, 0x007475B1) drops it always.
    #[test]
    fn initialize_0x00747480_the_move_types_end_through_their_move_ends() {
        let drops = |kind: i32, status: i32| {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            w.command_ended(c, &of(kind), status, false);
            w.walk_drops.contains(&c)
        };
        for kind in [MOVE_TO_LOCATION, MOVE_TO_POINTS, MOVE_TO_OBJECT, DRIVE] {
            assert!(!drops(kind, SUCCESSFUL), "type {kind}");
            assert!(drops(kind, FAILED), "type {kind}");
        }
        for status in [SUCCESSFUL, FAILED] {
            assert!(drops(TURN, status), "status {status}");
        }
    }

    /// EquipItem's and UnequipItem's end is `EquipItemEnd` (0x00746E70 at +0x74 and +0x78, 0x007475E8 and 0x007475FC), a
    /// jump to EndShared: whatever the status, no walk dropped, the controller's count left, no use failed.
    #[test]
    fn initialize_0x00747480_an_equips_end_is_end_shared_alone() {
        for kind in [EQUIP_ITEM, UNEQUIP_ITEM] {
            for status in [SUCCESSFUL, FAILED] {
                let (mut w, area) = world();
                let c = creature(&mut w, area, 0, Vec3::ZERO);
                set_controller_interaction_count(&mut w, c, 0);
                w.command_ended(c, &of(kind), status, false);
                assert!(!w.walk_drops.contains(&c), "type {kind}, status {status}");
                assert!(w.failed_uses.is_empty(), "type {kind}, status {status}");
                assert_eq!(count_after(kind, status), Some(0), "type {kind}, status {status}");
                assert_eq!(
                    w.get(c).unwrap().previous.as_ref().map(|d| d.kind),
                    Some(kind),
                    "type {kind}, status {status}"
                );
            }
        }
    }

    /// `GetMovementMode` (0x00745250) for a listed type, as Drive's start (type 0x21) stores it as int 2: 1 in combat
    /// (`IsInCombat`, the state equal to 1), else 1 with the template's WeaponsDrawn and 2 without.
    #[test]
    fn initialize_0x00747480_a_listed_types_start_stores_the_movement_mode() {
        let mode = |combat: i32, drawn: i32| {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            let o = w.get_mut(c).unwrap();
            o.state.insert("combat_state", combat);
            o.state
                .insert(crate::world::creature::drawn_weapons::TEMPLATE_DRAWN, drawn);
            let mut command = of(DRIVE);
            crate::ai::drive::drive_start(&w, c, &mut command);
            command.ints[crate::ai::drive::MOVEMENT_MODE]
        };
        assert_eq!(mode(1, 0), 1);
        assert_eq!(mode(0, 1), 1);
        assert_eq!(mode(0, 0), 2);
        assert_eq!(mode(2, 0), 2, "a combat state other than 1 is not combat");
    }

    /// The deathblow table is 102 (`PUSH 0x66` at 0x00747AFB), its row read by the five columns of the three lists; a row
    /// missing any of them is not filed (`Load` 0x00A3B240, `ReadRowColumns` 0x00A3AEF0).
    #[test]
    fn initialize_0x00747480_loads_the_deathblow_table_102_by_its_five_columns() {
        struct Deaths(&'static [&'static str]);
        impl crate::world::game::Data for Deaths {
            fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
                (table == 102 && row == 1 && self.0.contains(&column)).then_some(3)
            }
            fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
                None
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                None
            }
        }
        assert_eq!(crate::game::combat::attack::deathblow_start::TABLE_SYNC_DEATH, 102);
        static COLUMNS: [&str; 5] = ["PiercingType", "Position", "Appearance", "WeaponWield", "Partsbased"];
        let read = |d: &Deaths| {
            crate::game::swing::CombatAnimTable::read_table_row_columns(
                d,
                crate::game::combat::attack::deathblow_start::TABLE_SYNC_DEATH,
                1,
                COLUMNS,
            )
        };
        assert_eq!(read(&Deaths(&COLUMNS)), Some([3; 5]));
        assert_eq!(
            read(&Deaths(&["PiercingType", "Position", "Appearance", "WeaponWield"])),
            None,
            "no Partsbased"
        );
    }
}
