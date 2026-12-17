//! Placeable use checks, trap triggers, and `EVENT_TYPE_USE` delivery (`CSSubActionHandler::UseObject` 0x007A78F0).

use crate::game::commands::SUCCESSFUL;
use crate::scripting::event_types::{trap_triggered, use_object as use_object_event};
use crate::scripting::events::gated;
use crate::world::World;
use crate::world::game::Data;
use crate::world::objects::placeables;

/// `COMMAND_FAILED_INVALID_DATA`: the use's target gone or dead (0x007A78F0: `007a7be4 MOV EAX,0xfffffffd`).
pub(crate) const USE_INVALID_DATA: i32 = -3;

/// script.ldf's `EVENT_TYPE_USE` (0x007A78F0: `007a7b8d MOV dword ptr [ESI+0x20],0xe`).
const USE: i32 = use_object_event::KIND;

/// The head of `CSSubActionHandler::UseObject` (sub-action 21, 0x007A78F0), before the body bag's fill: the target
/// gone, or the user (-3, COMMAND_FAILED_INVALID_DATA: `007a7948 TEST EDI,EDI / JZ 0x007a7be4`, `007a7961 TEST ESI,ESI
/// / JZ 0x007a7be4`); a dead target (`ForScript_IsDead`, health at or below 0: `007a798a CALL 0x00695300 / CMP EAX,0x1
/// / JNZ 0x007a79ab`) -3 unless it is a placeable whose inventory is not empty (`007a7994 TEST ESI,ESI / JZ 0x007a7be4
/// / ... / CALL 0x006a4500 / TEST AL,AL / JNZ 0x007a7be4`: a corpse's bag); `sees` false (`Combat::LineOfSight(user,
/// target)`, `007a79bc CALL 0x0067c750 / TEST AL,AL / JNZ 0x007a79e0`, else `OR EAX,0xffffffff`; the host's ray) -1.
/// Then a target that is not a placeable (`007a79e0 CMP byte ptr [EBX+0x14],0xa / JNZ 0x007a7bca`, the answer 1) is
/// done with no event: `Ok(false)`. `Ok(true)` goes on to [`use_object`].
pub(crate) fn use_check(world: &World, target: u32, user: u32, sees: bool) -> Result<bool, i32> {
    let (Some(t), Some(_)) = (world.object(target), world.object(user)) else {
        return Err(USE_INVALID_DATA);
    };
    let placeable = t.kind == crate::world::state::object::ObjectType::Placeable;
    if world.is_dead(target) && (!placeable || world.holdings(target).is_none_or(placeables::is_inventory_empty)) {
        return Err(USE_INVALID_DATA);
    }
    if !sees {
        return Err(crate::game::combat::attack::FAILED);
    }
    Ok(placeable)
}

/// `CSSubActionHandler::UseObject` (0x007A78F0), after [`use_check`] and the body bag's fill (`007a79ea CMP dword ptr
/// [ESI+0x600],0x0` .. `CALL 0x006b9620`, the host's): the command's `action` (int 0, compared as a short) must be one
/// the placeable's state offers, its Action0 or Action1 (`CCPlaceable::GetAction` 0x0074C720: `007a7a2d CMP BX,AX / JZ
/// 0x007a7a45`, `007a7a40 CMP BX,AX / JNZ 0x007a79c8`), else -1 with no event and nothing written; then it is kept as
/// the placeable's +0x68C (`007a7a45 MOV word ptr [ESI+0x68c],BX`, `GetPlaceableAction`'s,
/// [`crate::world::objects::placeable::Placeable::action_in_use`]); a creature using a placeable whose TrapFlag is 1
/// (`007a7a4c CMP byte ptr [EDI+0x14],0x6 / JNZ` and `CMP dword ptr [ESI+0x628],0x1 / JNZ 0x007a7af8`) springs the trap
/// and is done with no USE even if the trap event is disabled. [`trap_triggered::on_use`] builds that event and
/// [`use_object_event::use_object`] the ordinary USE. Only the enabled event (`IsEventEnabled` 0x00698490) is queued
/// through `AIMaster::AddEventDeltaTime(0, 0, user, target, 10)` (`007a7bc5 CALL 0x0064ace0`), its user the creator, int 0 1 where the user is on its front side
/// (`007a7b3b CALL 0x008d8b60 (Dot3 of +0x130 and the normalised user - placeable) / FCOMP float ptr [0x00b190a4] (0.0)
/// / TEST AH,0x1 / JNZ`, so 1 for a dot not below 0: the scripts' bVariation, a door swings away from its user). The
/// dot is in 3-D: the placeable's orientation vector as stored (+0x130, tilted or not unit as it was loaded) with the
/// user's place less the placeable's (`SUBPS` of +0x120 at 0x007A7B21) normalised by `Vector3::Normalized` (0x00451A30,
/// (1, 0, 0) for no direction), so a NaN or a dot below 0 is 0. The answer: 1, or -1.
pub fn use_object(world: &mut World, tables: &dyn Data, target: u32, user: u32, action: i32) -> i32 {
    let offered = |n| crate::world::objects::placeable::placeable_action(world, tables, target, n) as i16;
    let asked = action as i16;
    if asked != offered(0) && asked != offered(1) {
        return crate::game::combat::attack::FAILED;
    }
    let Some(placeable) = world.placeable_mut(target) else {
        return USE_INVALID_DATA;
    };
    placeable.begin_use(i32::from(asked));
    let trapped = placeable.trap.flag == 1 && crate::game::combat::is_creature(world, user);
    let kind = if trapped { trap_triggered::KIND } else { USE };
    if gated(world, target, kind) {
        return SUCCESSFUL;
    }
    let event = if trapped {
        trap_triggered::on_use(user)
    } else {
        let front = match (world.place(target), world.place(user)) {
            (Some(p), Some(u)) => p.orientation.dot((u.position - p.position).normalized()) >= 0.0,
            _ => true,
        };
        use_object_event::use_object(user, front)
    };
    world.add_event_now(target, event);
    SUCCESSFUL
}
