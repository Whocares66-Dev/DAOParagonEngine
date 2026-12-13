use super::Orders;
use crate::ai::drive;
use crate::animation::sync_align;
use crate::game::carry_out::sub_actions;
use crate::game::combat::modal;
use crate::game::commands::{
    ATTACK, CommandData, DRIVE, EXECUTE_EFFECT, FLAG_DEACTIVATE, MOVE_TO_LOCATION, PATH_ACTION_REQUIRED, SUCCESSFUL,
    Subaction, USE_ABILITY, has_start_handler,
};
use crate::game::effects::death;
use crate::scripting::events;
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;
use std::collections::VecDeque;

fn modal_enter_tree(command: &CommandData) -> Option<&str> {
    if command.is_static
        && command.kind == crate::game::commands::PLAY_ANIMATION
        && command.int(0) == modal::ANIM_MODAL_ENTER
    {
        command.strings.first().map(String::as_str).filter(|s| !s.is_empty())
    } else {
        None
    }
}

impl World {
    /// The object's current command, its queue's first taken as current if it had none: what
    /// the host is to carry out. None while the current command's sub-actions are done
    /// (`finished`): it waits for the object's next step to end it, and nothing is begun behind it
    /// before then (only `CCObject::StepCommands` 0x0073D320 starts a command, through
    /// `StartNextCommand` 0x0073C7D0, after its head has ended the finished one).
    /// The command made current is `CSCommandHandler::Start`'s (0x00742DA0): it files the command as the object's
    /// first, tells the object its type, and runs the type's start handler, which puts the command's steps on the
    /// object's list ([`crate::game::carry_out::sub_actions::started`], `tables` the game's tables a talk's and an
    /// interaction's start read). A command whose start adds no step for the object is current with an empty list, so
    /// it ends with COMMAND_SUCCESSFUL at the next step, and None is answered; an attack or a use of an ability by a
    /// creature is answered, its steps added by its start in the creature's step
    /// ([`crate::game::carry_out::step_commands`]), which reads the scripts' functions and the body.
    pub fn start_next(&mut self, object: u32, tables: &dyn Data) -> Option<&CommandData> {
        let entity = self.entity_of(object)?;
        let (has_current, sub_empty, queue_empty) = {
            let orders = self.ecs().get::<Orders>(entity)?;
            (
                orders.current.is_some(),
                orders.sub_actions.is_empty(),
                orders.commands.is_empty(),
            )
        };
        if has_current {
            return if sub_empty {
                None
            } else {
                self.ecs().get::<Orders>(entity)?.current.as_ref()
            };
        }
        if queue_empty {
            return None;
        }
        let mut next = self.ecs_mut().get_mut::<Orders>(entity)?.commands.pop_front()?;
        // A type with no start handler: popped and dropped, not current, not ended (0x00742DBD).
        if !has_start_handler(next.kind) {
            return None;
        }
        // `CSCommandHandler::Start` (0x00742DA0) tells the creature the command's type
        // (`CCCreature::OnCommandStarted` 0x006A00B0, the vtable +0xEC call at 0x00742DD5), whose answer for any
        // but ExecuteEffect is a sync rate of 0.
        let creature = self.get(object).is_some_and(|o| o.kind == ObjectType::Creature);
        if creature {
            sync_align::on_command_started(self, object, next.kind);
        }
        let deferred_start = matches!(next.kind, ATTACK | USE_ABILITY);
        let steps = if deferred_start {
            Vec::new()
        } else {
            sub_actions::started(self, tables, object, &next)
        };
        let started_in_step = deferred_start && creature;
        if steps.is_empty() && !started_in_step {
            let o = self.orders_mut(object)?;
            o.sub_actions = crate::game::carry_out::SubActionList::default();
            o.current = Some(next);
            return None;
        }
        // A creature's move to a location with bDeactivateAtEnd: the deactivation pending from its
        // start (0x00745770, its byte +0x421 set after the sub-actions are added), so it answers
        // inactive while it walks (Activity::is_active).
        let pending = next.kind == MOVE_TO_LOCATION && next.flag(FLAG_DEACTIVATE);
        self.get(object)?;
        if next.kind == ATTACK {
            self.bind_attack_target(object, next.object(0));
        }
        if let Some(a) = self.activity_mut(object) {
            a.deactivating |= pending;
        }
        let execute_effect = next.kind == EXECUTE_EFFECT;
        if next.kind == DRIVE {
            drive::drive_start(self, object, &mut next);
        }
        let o = self.orders_mut(object)?;
        o.sub_actions = crate::game::carry_out::SubActionList::of(steps);
        o.current = Some(next);
        if execute_effect {
            death::death_command_started(self, object);
        }
        self.orders(object)?.current.as_ref()
    }

    /// The next step outside the frame's pass (a test, a host with no pass of its own): the finished commands ended
    /// (`events::end_finished_command`), each COMMAND_COMPLETE run inside its end, each end's work over `tables`.
    pub fn advance_step(&mut self, tables: &dyn Data) {
        if !self.world_runs() {
            return;
        }
        let order = if self.slice().order().is_empty() {
            self.ids()
        } else {
            self.update_order()
        };
        for id in order {
            events::end_finished_command(self, tables, id);
        }
    }

    /// Whether the object's current command has all its sub-actions done (its list empty: the last answered done, its
    /// carrier called `complete` with COMMAND_SUCCESSFUL, or its start added none) and waits for its next step to end
    /// it.
    pub fn finished(&self, object: u32) -> bool {
        self.orders(object)
            .is_some_and(|o| o.current.is_some() && o.sub_actions.is_empty())
    }

    /// The object's current command while it still has sub-actions to run: none for a finished one (`finished`), which
    /// the host is not to carry out again.
    pub(crate) fn under_way(&self, object: u32) -> Option<&CommandData> {
        let orders = self.orders(object)?;
        if orders.sub_actions.is_empty() {
            return None;
        }
        orders.current.as_ref()
    }

    /// The head of the object's step (`CCObject::StepCommands` 0x0073D320, 0x0073D360-0x0073D377): a current command
    /// with no sub-action left (its list's count, `CurrentActionQueue`+0x14, 0) is taken off for its end with success.
    /// The step runs only for an active object (its byte +0x2C5, tested at the function's head) whose update runs
    /// (`update_held`: CCCreature::Update, 0x006BE958 its last call, returns early for a conversation's frozen and in a
    /// held world; every object kind's update, slot 87, calls it: CCPlaceable 0x0074DA40, CCItem 0x00752B40, CCTrigger
    /// 0x00798DB0, CCAreaOfEffectObject 0x007E4AF0), so a finished command of an inactive or held object stays current
    /// until its update runs again.
    pub(crate) fn take_finished(&mut self, object: u32) -> Option<CommandData> {
        let entity = self.entity_of(object)?;
        let orders = self.ecs().get::<Orders>(entity)?;
        if orders.current.is_none() || !orders.sub_actions.is_empty() {
            return None;
        }
        if self.update_skipped(object) || !self.activity(object)?.active {
            return None;
        }
        self.ecs_mut().get_mut::<Orders>(entity)?.current.take()
    }

    /// Gives an object a command at the back of its queue, as `AddCommand` does; false for no
    /// such object.
    pub fn add_command(&mut self, object: u32, mut command: CommandData) -> bool {
        if self.get(object).is_none() {
            return false;
        }
        let source = if command.player_issued {
            crate::modding::CommandSource::Player
        } else {
            crate::modding::CommandSource::Script
        };
        match self.evaluate_command_gates(&crate::game::NoTables, object, &command, source) {
            crate::modding::CommandDecision::Allow => {}
            crate::modding::CommandDecision::Block => return false,
            crate::modding::CommandDecision::HoldConjure => {
                self.effect_clock_mut().set_conjure_held(object, true);
            }
        }
        command.id = self.next_command_id();
        // CCObject::QueueCommand (0x0073CD10, 0x0073CD57..0x0073CDD1) raises EVENT_TYPE_PLAYER_COMMAND_ADDED (94) when
        // the command is the player's (its +0x10, which QueuePlayerCommand 0x0073D060 sets: `player_issued`): to the
        // ordered creature, int 0 the command's type, before the add behaviour is applied (DAOLib dev/PARTY.md under
        // ON_ORDER_RECEIVED). player_core:879-883 plays the ORDER_RECEIVED soundset line for it.
        if command.player_issued && self.get(object).is_some() {
            self.player_command_added(object, command.kind);
        }
        let Some(o) = self.get(object) else {
            return false;
        };
        let ability = (command.kind == USE_ABILITY && o.kind == ObjectType::Creature).then(|| command.int(0));
        let Some(o) = self.orders_mut(object) else {
            return false;
        };
        o.commands.push_back(command);
        if let Some(ability) = ability {
            // CCCreatureStats::CheckModalAbilities(0, ability, 0), CALL 0x0073CEF3: inside the queueing, paused or not.
            self.with_script_host(|f| modal::check_modal_abilities(f, object, false, ability, false));
        }
        true
    }

    /// A saved game's load puts an object's saved commands back (the common object read, 0x00698ED0, only on a saved
    /// game's load: DAOLib dev/SAVES.md :92). The queue is appended in order, each command with a new id (the saved id
    /// is never read: 0x00744DF0), none started. The command that was under way (the action queue's, never in the
    /// queue: :98) goes back as `current` with its sub-actions where they were (0x00747100: raw, the start handler not
    /// called), read as the command's steps ([`crate::game::carry_out::sub_actions::loaded`]). The two are read apart
    /// (0x00747199: the 0x415A list is read whether or not a current command was): a current command with no list stays
    /// current with an empty list, which the object's first step ends (0x0073D360), and a list with no current command
    /// is kept on the object, where nothing takes it up. Paragon's own save writer never writes a current command
    /// without its list (it queues one it cannot say at the front instead, `savecommand::commands_of`). The object's
    /// own commands are replaced; false for no such object.
    pub fn restore_commands(
        &mut self,
        object: u32,
        current: Option<CommandData>,
        queue: Vec<CommandData>,
        resumed: Option<Vec<Subaction>>,
    ) -> bool {
        self.restore_command_queue(object, current, queue.into(), resumed)
    }

    pub(in crate::game::commands) fn restore_command_queue(
        &mut self,
        object: u32,
        current: Option<CommandData>,
        mut commands: VecDeque<CommandData>,
        resumed: Option<Vec<Subaction>>,
    ) -> bool {
        let current = current.map(|mut c| {
            c.id = self.next_command_id();
            c
        });
        for c in &mut commands {
            c.id = self.next_command_id();
        }
        let Some(o) = self.orders_mut(object) else { return false };
        o.current = current;
        o.cast_impact_texts = Default::default();
        // The list read as the command's steps ([`crate::game::carry_out::sub_actions::loaded`]); a command saved with
        // no sub-action left (its own finished one, or one whose last answered 1 before the save) has an empty list and
        // is ended by the object's first step, as StepCommands' head ends it (0x0073D360).
        // A list read with no command (0x00747199 reads it apart) is kept by the exe where nothing runs it; here it is
        // dropped with nothing to read it.
        let list = match (o.current.as_ref(), resumed) {
            (Some(c), Some(saved)) => sub_actions::loaded(c, saved),
            _ => Vec::new(),
        };
        o.sub_actions = crate::game::carry_out::SubActionList::of(list);
        // Loading the active modes already queued quiet, static applications at the front.
        // Keep them there without running add behaviour over the resumed command. A pending
        // saved application (including APPLY_FIRST) takes precedence over reconstruction.
        for command in o.commands.drain(..).rev() {
            if let Some(tree) = modal_enter_tree(&command)
                && command.int(modal::TREE_KIND_INT) == crate::animation::trees::APPLY
                && !commands.iter().any(|c| modal_enter_tree(c) == Some(tree))
                && !o.sub_actions.entries().iter().any(|step| {
                    matches!(
                        &step.action,
                        sub_actions::SubAction::ApplyTree(crate::world::properties::TreeOrder::Apply { kind, name })
                            if *kind != crate::animation::trees::REMOVE && name == tree
                    )
                })
            {
                commands.push_front(command);
            }
        }
        o.commands = commands;
        self.bind_restored_attack(object);
        true
    }

    /// AttackStart's target write (0x00742FD0), also needed by a resumed attack whose start is skipped.
    fn bind_attack_target(&mut self, object: u32, target: u32) {
        if self.get(target).is_some()
            && let Some(c) = self.creature_mut(object)
        {
            c.combat.set_attack_target(Some(target));
        }
    }

    pub(crate) fn bind_restored_attack(&mut self, object: u32) {
        if let Some(c) = self.orders(object).and_then(|o| o.current.as_ref())
            && c.kind == ATTACK
        {
            self.bind_attack_target(object, c.object(0));
        }
    }

    /// Whether an object is doing nothing and has nothing queued.
    pub fn idle(&self, object: u32) -> bool {
        self.orders(object)
            .is_some_and(|o| o.current.is_none() && o.commands.is_empty())
    }

    /// The answer of the current command's last sub-action, as `CCObject::RunCurrentCommand` (0x0073CB60) returns it to
    /// `CCObject::StepCommands` (0x0073D320; DAOLib dev/script_commands/commands.md, "Running a command", checked by
    /// lib-agent-2):
    /// - COMMAND_SUCCESSFUL (1), the last sub-action done and off the list: nothing ends now. The command stays current
    ///   (`finished`) until the head of the object's next step ends it with `ClearCurrentCommand(1, 1, 1, 0)`
    ///   (`events::end_finished_command`), after that frame's events (World_Update 0x0064B010 runs AIMaster::Update
    ///   0x0064AF00 before the objects' updates); a clear before then (ClearAllCommands, RemoveCommand, a command
    ///   queued in front with a clear) ends it with COMMAND_FAILED_COMMAND_CLEARED instead. RunCurrentCommand has one
    ///   caller (0x0073D3AC) and never clears the command itself.
    /// - Any other status, a failure: the command ends at once, in the same step (0x0073D3C3-0x0073D436:
    ///   `ClearCurrentCommand(result, 1, 1, 0)`), and its COMMAND_COMPLETE is sent.
    ///
    /// The success is a carrier's word that the command's steps are all done: the list is let go
    /// ([`crate::game::carry_out::SubActionList::release`]), as the exe's runner lets each go that answers 1. A
    /// failure's end does its work over `tables` (`World::command_completed`).
    pub fn complete(&mut self, tables: &dyn Data, object: u32, status: i32) {
        if status == SUCCESSFUL {
            if let Some(o) = self.orders_mut(object)
                && o.current.is_some()
            {
                o.sub_actions.release();
            }
            return;
        }
        let Some(o) = self.orders_mut(object) else { return };
        let Some(done) = o.current.take() else { return };
        self.finish_command_owned(tables, object, done, status, true);
    }

    /// The status a move that found no path ends with: `PATH_ACTION_REQUIRED` where the search answered 6 and noted
    /// a blocker ([`World::path_blocker`]), else `COMMAND_FAILED_INVALID_PATH` (-4).
    pub(crate) fn no_path_status(&self, object: u32) -> i32 {
        if self.path_blocker(object).is_some() {
            PATH_ACTION_REQUIRED
        } else {
            -4
        }
    }

    /// Whether a command's end has left the creature's walk dropped, for its host to apply: a move's that did not
    /// succeed (`CommandEnd::drop_walk`) or a turn's, whose own state 0 asks no stop clip either
    /// (`CommandEnd::turn_end`).
    #[cfg(test)]
    pub(crate) fn walk_dropped(&self, object: u32) -> bool {
        self.command_ends(object).iter().any(|e| e.drop_walk || e.turn_end)
    }
}
