use super::order_received;
use crate::TABLE_ABILITIES;
use crate::game::combat::is_creature;
use crate::game::commands::{CommandData, Location, USE_ABILITY};
use crate::scripting::commands::Functions;
use crate::scripting::events::EventData;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::state::object::ObjectType;

/// What [`use_ability`] did with the order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AbilityOrder {
    /// Nothing: no ability, no living creature, or an item the creature cannot use.
    Nothing,
    /// A mode the creature had on switched off (`CCCreature::SwitchModalAbilityOff` 0x006B9970).
    ModeOff,
    /// The ability's `ProcessWithEvent` event delivered at once (`AIMaster::DeliverNow` 0x0064AD80).
    Event,
    /// USE_ABILITY queued as the player's (`CCObject::QueuePlayerCommand` 0x0073D060).
    Queued,
}

/// `Orders::UseAbility` (0x007F6690): the player's order for `creature` to use `ability`, from `item` (`OBJECT_INVALID`
/// for none) on `target` (`OBJECT_INVALID` for none) or at `point`.
///
/// - Nothing for ability 0 (0x007F66BD), an id `GetCreatureById` does not answer (0x007F66D7), or a creature whose slot
///   0x1D0 (`IsDead`) answers 1 (0x007F66EC).
/// - `Orders::OrderReceived` with the target (0x007F66F8).
/// - An ability in the stats' (+0x7C4) modal list (+0xF8, `VectorContains` 0x007F671A) is switched off
///   (`SwitchModalAbilityOff` 0x006B9970) and nothing more is done.
/// - An item `GetItemById` finds that the creature cannot use (`ForScript_CanUseItem` 0x006AE8B0) stops the order
///   (0x007F674E).
/// - An ability whose abi_base `ProcessWithEvent` (0x57119DC9) is found and not 0 (trap-making, herbalism and
///   poison-making, all 101, EVENT_TYPE_USE_ABILITY_IMMEDIATE) has that event delivered at once to the creature by
///   itself (`DeliverNow` 0x007F67D1): int 0 the ability, object 0 the item, its type (+0x20) the column's value.
/// - Else USE_ABILITY (25) with int 0 the ability, object 0 the target, object 1 the item and vector 0 the point
///   (0x007F67FB..0x007F682E) and nothing else (no float, no string: the command's time and the item's tag are the
///   script's `CommandUseAbility`'s), queued as the player's at the back (`QueuePlayerCommand(25, .., 0)` 0x007F683A,
///   [`crate::game::commands::queue::queue_player_command`]).
pub fn use_ability(
    f: &mut Functions<'_>,
    ability: i32,
    creature: u32,
    item: u32,
    target: u32,
    point: Option<crate::math::Vec3>,
) -> AbilityOrder {
    if ability == 0 || !is_creature(f.game.world, creature) || f.game.world.creature_dead(creature) {
        return AbilityOrder::Nothing;
    }
    order_received(f, creature, target);
    if f.game
        .world
        .creature(creature)
        .is_some_and(|o| o.modal.contains(&ability))
    {
        crate::game::combat::modal::switch_modal_off(&mut f.game, creature, ability);
        return AbilityOrder::ModeOff;
    }
    let is_item = f.game.world.get(item).is_some_and(|o| o.kind == ObjectType::Item);
    if is_item && !crate::game::items::can_use::can_use_item(&mut f.game, creature, item) {
        return AbilityOrder::Nothing;
    }
    let process = f
        .game
        .tables
        .and_then(|d| d.m2da_int(TABLE_ABILITIES, "ProcessWithEvent", ability, ""))
        .unwrap_or(0);
    if process != 0 {
        let mut event = EventData::new(process);
        event.creator = creature;
        event.target = creature;
        event.data.set_ints(vec![ability]);
        event.data.set_objects(vec![item]);
        f.run_event_script(creature, event);
        return AbilityOrder::Event;
    }
    let area = f.game.world.place(creature).map_or(OBJECT_INVALID, |o| o.area);
    let order = CommandData {
        kind: USE_ABILITY,
        ints: vec![ability],
        objects: vec![target, item],
        location: point.map(|position| Location {
            area,
            position,
            ..Location::default()
        }),
        ..CommandData::default()
    };
    crate::game::commands::queue::queue_player_command(&mut f.game, creature, order, false);
    AbilityOrder::Queued
}

/// `GameModeExplore::UseAbility` (0x00711680): the player's order given as [`use_ability`] (`Orders::UseAbility`
/// 0x007F6690, the five arguments passed through as they came, 0x00711689..0x007116AE), then the aim ended
/// (`EndTargeting` 0x007113F0 at 0x007116B5,
/// [`crate::interface::explore_targeting::end_targeting`](crate::gui::explore_targeting::end_targeting)) whatever the
/// order did. `aim` is the host's aim (`g_abilityTargeting`); returned with what the order did is the cursor the end
/// sets, for the GUI system.
pub fn game_mode_explore_use_ability<A>(
    f: &mut Functions<'_>,
    aim: &mut Option<A>,
    ability: i32,
    caster: u32,
    item: u32,
    target: u32,
    point: Option<crate::math::Vec3>,
) -> (AbilityOrder, &'static str) {
    let order = use_ability(f, ability, caster, item, target, point);
    (order, crate::gui::explore_targeting::end_targeting(aim))
}
