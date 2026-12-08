use super::Orders;
use crate::game::commands::{CLEARED, USE_ABILITY};
use crate::world::World;
use crate::world::game::Data;

impl World {
    /// `CCObject::ForScript_RemoveCommand` (0x0073C9E0): the command whose sequence number (its word +0, compared at
    /// 0x0073CA00 and 0x0073CA36) is `id`. The command under way with it is ended as cleared by
    /// `ClearCurrentCommand(-2, 0, 1, 0)` (0x0073CA0D, [`World::clear_current_command`]: not a static one) and the
    /// queue is not looked at; else the first queued with it (+0x2CC) is taken out silently (0x0073CA65).
    pub(crate) fn for_script_remove_command(&mut self, tables: &dyn Data, object: u32, id: u64) {
        let Some(entity) = self.entity_of(object) else { return };
        let Some(o) = self.ecs().get::<Orders>(entity) else {
            return;
        };
        if o.current.as_ref().is_some_and(|c| c.id == id) {
            self.clear_current_command(tables, object, true, false);
            return;
        }
        let Some(pos) = o.commands.iter().position(|q| q.id == id) else {
            return;
        };
        if let Some(mut o) = self.ecs_mut().get_mut::<Orders>(entity) {
            o.commands.remove(pos);
        }
    }

    /// `CCCreatureStats::RemoveQueuedAbilityCommands` (0x0071E0D0), which `RemoveAbility` (0x0071EF00, at 0x0071F12C)
    /// runs whenever the creature held the ability: the queue (+0x2CC, not the command under way) is walked from its
    /// last command back, the ids of each USE_ABILITY command whose int 0 is the ability are kept, then each is removed
    /// as `RemoveCommand` removes a queued one (`ForScript_RemoveCommand`, 0x0073C9E0), silently. Returns the ids, in
    /// the order removed.
    pub(crate) fn remove_queued_ability_commands(&mut self, creature: u32, ability: i32) -> Vec<u64> {
        let Some(o) = self.orders_mut(creature) else {
            return Vec::new();
        };
        let mut ids = Vec::new();
        o.commands.retain(|c| {
            if c.kind == USE_ABILITY && c.ints.first() == Some(&ability) {
                ids.push(c.id);
                false
            } else {
                true
            }
        });
        ids.reverse();
        ids
    }

    /// Clears an object's queue and the command under way, which completes as cleared, as the
    /// scripts' ClearAllCommands does (for the host's own orders, a player's click or the remote
    /// control).
    pub fn clear_all_commands(&mut self, tables: &dyn Data, object: u32) {
        let Some(o) = self.orders_mut(object) else { return };
        o.commands.clear();
        if let Some(c) = o.current.take() {
            self.finish_command_owned(tables, object, c, CLEARED, false);
        }
    }

    /// `ClearAllCommands(1, 0)`, the hard clear, as the engine runs it on a creature taken out of its area
    /// (`CCCreature::RemoveFromArea` 0x006B6E60, slot 0xFC): the queued commands not static freed, the command under
    /// way ended as cleared (COMMAND_COMPLETE with -2) unless static. Whether there was anything to clear.
    pub(crate) fn clear_all_commands_hard(&mut self, tables: &dyn Data, object: u32) -> bool {
        self.clear_all_commands_with(tables, object, true, false)
    }

    /// `CCObject::ForScript_ClearAllCommands(hard, and_static)` (0x0073C930): every queued command not static (+0xC ==
    /// 0, 0x0073C985) freed with no COMMAND_COMPLETE, a static one kept, then `ClearCurrentCommand(-2, 0, hard,
    /// and_static)` ([`World::clear_current_command`]). Whether anything was freed or cleared.
    pub(crate) fn clear_all_commands_with(
        &mut self,
        tables: &dyn Data,
        object: u32,
        hard: bool,
        and_static: bool,
    ) -> bool {
        let Some(entity) = self.entity_of(object) else {
            return false;
        };
        let Some(o) = self.ecs().get::<Orders>(entity) else {
            return false;
        };
        let has_non_static = o.commands.iter().any(|c| !c.is_static);
        let freed = if has_non_static {
            if let Some(mut o) = self.ecs_mut().get_mut::<Orders>(entity) {
                let queued = o.commands.len();
                o.commands.retain(|c| c.is_static);
                o.commands.len() < queued
            } else {
                false
            }
        } else {
            false
        };
        self.clear_current_command(tables, object, hard, and_static) || freed
    }

    /// `CCObject::ClearCurrentCommand(-2, 0, a4, a5)` (0x0073C730), the clear's half that ends the command under way as
    /// cleared (`Commands::End` 0x0064A510, COMMAND_COMPLETE with -2, queued): nothing with none under way
    /// (0x0073C73D). A static one (+0xC == 1) is a candidate only with `a5` (0x0073C74B-0x0073C759, 0x0073C752 the
    /// immediate test: the immediate argument, 0 here, is the other way in; its one caller passing 1 is StepCommands'
    /// own end, 0x0073D377 and 0x0073D436, which the step's ends run themselves). A candidate is cleared when its
    /// sub-action list is empty (0x0073C76D, a finished command), with `a4` 1 (0x0073C776), or when its front
    /// sub-action's byte +4 is 0 (0x0073C77F, [`crate::game::carry_out::SubActionList::front_gives_way`]). The callers:
    /// `ClearAllCommands(x, y)` passes (x, y) (0x0073C9C6), `ClearCurrentCommand`'s script handler (1, 0) (0x0065BF8A),
    /// and `RemoveCommand` (1, 0) (0x0073CA0D). Whether it was cleared.
    pub(crate) fn clear_current_command(&mut self, tables: &dyn Data, object: u32, a4: bool, a5: bool) -> bool {
        let Some(entity) = self.entity_of(object) else {
            return false;
        };
        let Some(o) = self.ecs().get::<Orders>(entity) else {
            return false;
        };
        let Some(c) = o.current.as_ref() else { return false };
        let candidate = !c.is_static || a5;
        let gives_way = a4 || o.sub_actions.front_gives_way();
        if !(candidate && gives_way) {
            return false;
        }
        let Some(c) = self
            .ecs_mut()
            .get_mut::<Orders>(entity)
            .and_then(|mut o| o.current.take())
        else {
            return false;
        };
        self.finish_command_owned(tables, object, c, CLEARED, false);
        true
    }
}
