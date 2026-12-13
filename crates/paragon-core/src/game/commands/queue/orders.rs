use crate::game::commands::{CommandData, DRIVE, MOVE_TO_LOCATION, MOVE_TO_OBJECT, MOVE_TO_POINTS, SUCCESSFUL};
use crate::game::effects::queries;
use crate::game::party::membership;
use crate::world::World;
use crate::world::game::Data;

/// An object's commands: the part of `CCObject` its command handler keeps, a component of the object's entity beside
/// its [`Object`](crate::world::state::object::Object) (#532, the objects' plan, step B5). Every object is made with an
/// empty one ([`World::add_as`]), as every object held these fields while they were `Object`'s.
///
/// The rules reach it by the object's id ([`World::orders`], [`World::orders_mut`]); a host through `Query<&Orders>` on
/// the object's entity, which a drawing's `Draws` names. A write marks this component changed, not the object. Named
/// apart from Bevy's `Commands`: these are the game's.
#[derive(Clone, Debug, Default, bevy_ecs::component::Component)]
pub struct Orders {
    /// Its commands waiting, the next first (`CCObject` +0x2CC, their count +0x2D4).
    pub commands: std::collections::VecDeque<CommandData>,
    /// The command under way: the first word of the `CurrentActionQueue` (+0x2DC).
    pub current: Option<CommandData>,
    /// The command it last finished (+0x2C8, `CCObject::GetPreviousCommand` 0x0073C5E0, `GetPreviousCommand`).
    pub previous: Option<CommandData>,
    /// What `SetCommandResult` (0x0065C0B0) last set (+0x3D4).
    pub command_result: i32,
    /// The steps of `current` still to run ([`crate::game::carry_out::SubActionList`], the `CurrentActionQueue` at
    /// +0x2DC): a command under way whose list is empty is done and ends with success at the head of the object's next
    /// step (`StepCommands` 0x0073D320 at 0x0073D360), unless a clear takes it first.
    pub sub_actions: crate::game::carry_out::SubActionList,
    /// The current cast's event 7 strings, consumed in scheduled order. The command owns
    /// the strings so its timed sub-actions can continue to copy the casting state.
    pub(crate) cast_impact_texts: std::vec::IntoIter<String>,
}

impl World {
    /// The commands of the object of id `id`, whatever its kind; none for an id naming no object.
    pub fn orders(&self, id: u32) -> Option<&Orders> {
        let entity = self.entity_of(id)?;
        self.ecs().get::<Orders>(entity)
    }

    /// [`World::orders`], to change them.
    pub fn orders_mut(&mut self, id: u32) -> Option<&mut Orders> {
        let entity = self.entity_of(id)?;
        self.ecs_mut()
            .get_mut::<Orders>(entity)
            .map(bevy_ecs::change_detection::Mut::into_inner)
    }
}

/// Whether a move's own end handler calls `CCCreature::DropWalk` (0x006A2A20, the path cleared and state 0) before
/// `EndShared`: a move to a location, through places or to an object, or a drive (`Commands::MoveToLocationEnd`
/// 0x00746D60, `MoveToPointsEnd` 0x00746DC0, `MoveToObjectEnd` 0x00746DD0), that did not succeed (the command's +0x50,
/// 1). A turn's end (`TurnEnd` 0x00746E10) calls none but sets the state 0 itself
/// ([`crate::game::end_shared::CommandEnd::turn_end`]). The one place a command's end drops a walk: the host's end of
/// the command reads it ([`crate::game::end_shared::CommandEnd::drop_walk`]).
pub(super) fn move_end_drops_walk(kind: i32, status: i32) -> bool {
    matches!(kind, MOVE_TO_LOCATION | MOVE_TO_POINTS | MOVE_TO_OBJECT | DRIVE) && status != SUCCESSFUL
}

/// A PlayAnimation's flag 7: the sub-action's byte +4 is (flag 7 == 0), so a command with it set gives way to a soft
/// clear.
pub const PLAY_INTERRUPTIBLE_FLAG: usize = 7;

/// A queue index as the exe reads it: its low 16 bits, unsigned (`movzx ... word`, commands.md:
/// RemoveCommandByIndex, GetCommandByIndex), so -1 is 65535 and 65536 is 0.
pub(crate) fn queue_index(index: i32) -> usize {
    usize::from(index as u16)
}

/// `CSSubActionHandler::MoveBlockedByHoldPosition` (0x007A2AE0): a creature whose effects disable movement
/// (`GetEffectsFlags` & 1), or one in the party (+0x4F8) with a party (`GetParty` 0x006A2CC0 non-zero, the JZ at
/// 0x007A2B2A) whose HoldPositions is set (+0xA4), whose current command is not the player's (+0x10 clear) and whose
/// type respects hold position (commands.gda's RespectHoldPosition, `Command::RespectsHoldPosition`
/// 0x007420F0). The drive (0x007A8C20) and the move update's answer ([`filter_move_result`])
/// ask it.
pub(crate) fn move_blocked_by_hold_position(world: &World, tables: &dyn Data, object: u32) -> bool {
    if queries::effects_flags(world, tables, object) & crate::game::combat::attack::swing::FLAG_MOVEMENT_DISABLED != 0 {
        return true;
    }
    let Some(command) = world.orders(object).and_then(|o| o.current.as_ref()) else {
        return false;
    };
    !command.player_issued
        && membership::is_active_party_member(world, object)
        && world.party_state().hold
        && crate::tables::commands::respect_hold_position(tables, command.kind)
}

/// `CSSubActionHandler::FilterMoveResult` (0x007A3190), at the move update's every answer (0x007A9190, 0x007A96B5,
/// 0x007A9894): 0 (going on) and 2 become -8 (`COMMAND_FAILED_DISABLED`) where the creature is blocked by hold
/// position; the others (1 done, the failures) stand.
pub(crate) fn filter_move_result(world: &World, tables: &dyn Data, object: u32, result: i32) -> i32 {
    if matches!(result, 0 | 2) && move_blocked_by_hold_position(world, tables, object) {
        crate::game::combat::ability::DISABLED
    } else {
        result
    }
}
