use crate::game::Game;
use crate::tables::abi_base;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// TargetType's bits the aim reads (0x0070D550, 0x0070F030).
pub const TARGET_SELF: i32 = 0x01;

pub const TARGET_FRIENDLY: i32 = 0x02;

pub const TARGET_HOSTILE: i32 = 0x04;

pub const TARGET_PLACEABLE: i32 = 0x08;

/// The bit an area of effect object needs (type 0xC): `GameModeExplore::ValidTarget` 0x0070D550 tests it at 0x0070D63C.
pub const TARGET_AREA_OF_EFFECT: i32 = 0x10;

pub const TARGET_BODY: i32 = 0x40;

pub const TARGET_PARTY_HOSTILE: i32 = 0x80;

/// `GameModeExplore::ValidTarget` (0x0070D550): whether an ability of `target_type` may be aimed at `id`. A creature:
/// the controlled one needs the self bit; a dead one (slot 0x1D0, 0x0070D599) the body bit; one whose cached IsHostile
/// byte (+0x4E8, [`crate::gui::explore_actions::is_hostile`], read at 0x0070D5B9 as stored, not the groups' hostility
/// now) is clear the friendly bit; a hostile member of the party (`CCParty::IsInParty` 0x00631830) 0x80; any other
/// hostile the hostile bit. A placeable needs the placeable bit and an area of effect (type 0xC, 0x0070D63C) the 0x10
/// bit; anything else is taken.
pub fn valid_target(w: &World, id: u32, target_type: i32) -> bool {
    let Some(o) = w.get(id) else { return false };
    let bit = |b: i32| target_type & b != 0;
    match o.kind {
        ObjectType::Creature => {
            let controlled = crate::game::party::selection::controlled(w.party_state());
            if id == controlled {
                bit(TARGET_SELF)
            } else if w.creature_dead(id) {
                bit(TARGET_BODY)
            } else if !crate::gui::explore_actions::is_hostile(w, id) {
                bit(TARGET_FRIENDLY)
            } else if crate::game::party::membership::in_party(w, id) {
                bit(TARGET_PARTY_HOSTILE)
            } else {
                bit(TARGET_HOSTILE)
            }
        }
        ObjectType::Placeable => bit(TARGET_PLACEABLE),
        ObjectType::AreaOfEffect => bit(TARGET_AREA_OF_EFFECT),
        _ => true,
    }
}

/// What the order does when it is not for the caster (0x00711D0C to 0x00711DFA): the target the cycling messages
/// selected (`GetObjectById(g_selectedTarget)`, 0x00711D3A; set by `SelectTarget` 0x0070D030 alone) is used on if
/// `ValidTarget` takes it, else the aim begins (0x00711D60), and AutoTarget is not asked; with none, no AutoTarget
/// begins the aim (0x00711D97); a caster that is no creature does nothing (0x00711DAA); else the caster's attack target
/// (`AttackTarget` 0x0070B980: none for a dead caster) is used on if `ValidTarget` takes it, else the aim begins
/// (0x00711DC6, 0x00711DD7).
pub fn order_off_caster(w: &World, caster: u32, selected: Option<u32>, auto_target: bool, target_type: i32) -> Order {
    if let Some(selected) = selected.filter(|id| w.get(*id).is_some()) {
        if valid_target(w, selected, target_type) {
            Order::Use(selected)
        } else {
            Order::Begin
        }
    } else if !auto_target {
        Order::Begin
    } else if !w.get(caster).is_some_and(|o| o.kind == ObjectType::Creature) {
        Order::Nothing
    } else {
        let target =
            crate::gui::explore_target_marker::attack_target(w, caster).filter(|&id| valid_target(w, id, target_type));
        target.map_or(Order::Begin, Order::Use)
    }
}

/// What `PerformAbilityMessage` (0x00711B50) does once the ability is allowed.
pub enum Order {
    /// `UseAbility` on this object (0x00711680).
    Use(u32),
    /// `BeginTargeting` (0x0070BA30).
    Begin,
    /// Neither (0x00711DAA).
    Nothing,
}

/// Whether the order is for the caster itself (0x00711B50): the ability's `TargetType` is the self bit alone, or
/// `ForceSelfTarget` is held and the self bit is among them, or it is a mode the caster has on.
pub fn on_caster(target_type: i32, force_self: bool, mode_on: bool) -> bool {
    target_type == TARGET_SELF || (force_self && target_type & TARGET_SELF != 0) || mode_on
}

/// abi_base's `UseType` of a mode, switched on and off (compared at 0x00711CCC).
pub const USE_TYPE_MODE: i32 = 2;

/// What the player's order to use an ability ([`handle_message_perform_ability_message`]) comes to.
pub enum PerformAbility {
    /// The ability's `TargetType` is 0 (0x00711B86): nothing at all.
    NoTargetType,
    /// `CanUseAbility` refused it (0x00711C3F): nothing done, the refusal for the host to tell.
    Refused(crate::game::abilities::gate::Refusal),
    /// It is allowed: what is done, and the `TargetType` the aim keeps where it begins.
    Allowed { order: Order, target_type: i32 },
}

/// `GameModeExplore::HandleMessage_PerformAbilityMessage` (0x00711B50): the player's order to use `ability` by
/// `caster`, from `item` (`OBJECT_INVALID` for none). abi_base's `TargetType` 0 does nothing (0x00711B86). A caster
/// that is a creature (`GetCreatureById` 0x00711BC4) must be let by `CanUseAbility` with the item's tag (`item + 0xB8`,
/// empty without an item, 0x00711C13; [`crate::game::abilities::gate::can_use_ability`] with `conjuring`, the ability
/// the caster's use is conjuring). Then it is used on the caster ([`on_caster`]): `TargetType` the self bit alone
/// (0x00711C4A), input 0x2F `ForceSelfTarget` held (`force_self`, `Input::IsDown` 0x00711C90) with the self bit
/// (0x00711C99), or `UseType` [`USE_TYPE_MODE`] with `IsModeOn` 1 ([`crate::game::combat::modal::order_sees_mode_on`],
/// 0x00711CCC, 0x00711CD3); else [`order_off_caster`] with `AutoTarget` (0x00711D22) and `selected` (`g_selectedTarget`
/// 0x00C06794).
///
/// The shape the order sets after ([`ability_target_shape`], 0x00711E0D) is read for the aim's ability
/// (`g_abilityTargeting_ability` 0x00C35FA0), so it is the begun aim's own, which the host's aim keeps.
///
/// Left: `g_aimRemake` (0x00C35E74, set at 0x00711B97 by every order past `TargetType` 0) is the host's count of aims
/// begun, so an order that begins none does not remake the mark of the aim already up, which looks the same; the stats
/// attribute's null test (0x00711BDC) has no case, every creature having its stats; the answer (AL 1 on every path,
/// 0x00711E3E, 0x00711E68) has no reader, the host calling the order with no message dispatcher.
pub fn handle_message_perform_ability_message(
    f: &mut Game<'_>,
    ability: i32,
    caster: u32,
    item: u32,
    force_self: bool,
    selected: Option<u32>,
) -> PerformAbility {
    let data = f.tables;
    let target_type = abi_base::target_type(data, ability).unwrap_or(0);
    if target_type == 0 {
        return PerformAbility::NoTargetType;
    }
    let is_creature = f.world.get(caster).is_some_and(|o| o.kind == ObjectType::Creature);
    if is_creature {
        // Improvement over the exe. After a selection change the movie can still send a
        // depleted slot. A missing source must not select another tome with the same ability.
        let tag = f.world.get(item).map(|o| o.tag.clone());
        if let Err(refusal) = crate::game::abilities::gate::can_use_ability(f, caster, ability, tag.as_deref()) {
            return PerformAbility::Refused(refusal);
        }
    }
    let w = &*f.world;
    let mode_on = abi_base::use_type(data, ability).unwrap_or(0) == USE_TYPE_MODE
        && crate::game::combat::modal::order_sees_mode_on(w, data, caster, ability);
    let order = if on_caster(target_type, force_self, mode_on) {
        Order::Use(caster)
    } else {
        order_off_caster(
            w,
            caster,
            selected,
            abi_base::auto_target(data, ability) != 0,
            target_type,
        )
    };
    PerformAbility::Allowed { order, target_type }
}

/// `GameModeGUI::HandleMessage_PerformAbilityMessage` (0x00718110): the GUI mode sends the order on to the base mode
/// (`Messages::Send` at 0x00718160, the explore handler [`handle_message_perform_ability_message`]);
/// `in_targeting_mode` is what the base mode then answers to `IsInTargetingMode` (slot 0x64, 0x0071817F). Where it
/// aims, the screens' character (`GUI.SelectedChar`, the GUI system's +0x15C read at 0x0071819E; `selected_char`, the
/// controlled creature where the tree holds none, as `OnSelectionChanged` sets it) is selected as a click selects it
/// (`CCParty::Select(id, 0)`, 0x007181AD), and the answer is whether a `HideFullScreenGUIMessage` goes to the
/// controller (0x007181DD): back to the world to pick the target. The message is handled either way (`MOV AL,0x1` at
/// 0x007181F6).
///
/// Not made: the JZ at 0x00718148 for a controller with no current mode (its +0x74, the pointer `TakeRequest`
/// 0x00640C60 and the controller's update test), which the GUI mode handling this message is; the JZ at 0x00718194 past
/// the select for a null GUI system (the app's +0x158), which lives as long as the app and whose
/// `SelectDefaultCharacter` the GUI mode's enter has called (0x007188A3); and a base mode (+0x8C) other than explore or
/// combat, whose own slot 0x64 and handler would answer: the fly and fixed cameras are the console's, and the dead
/// mode's input group lets through only the Escape menu (`PopGUIScreenMessage`, input/tables.rs), no screen with an
/// ability to use.
pub fn handle_message_perform_ability_message_gui(
    f: &mut Game<'_>,
    in_targeting_mode: bool,
    selected_char: Option<u32>,
) -> bool {
    if !in_targeting_mode {
        return false;
    }
    let selected = selected_char.unwrap_or_else(|| crate::game::party::selection::controlled(f.world.party_state()));
    crate::game::party::selection::select(f, selected, false);
    true
}

/// Whether `PerformAbilityMessage` is accepted in the given `(mode, base_mode)`: only `Explore` and `Combat` handle
/// `GameModeExplore::HandleMessage_PerformAbilityMessage` (0x00711B50), and `GameModeGUI` (0x00718110) forwards it
/// only when its base mode is `Explore` or `Combat`. Other modes (`Dialog`, `Cutscene`, `Dead`, `Loading`,
/// `PartyPicker`, `CharGen`, `Pregame`, etc.) have no handler.
pub const fn perform_ability_handled_in(mode: crate::gui::GameMode, base_mode: crate::gui::GameMode) -> bool {
    matches!(mode, crate::gui::GameMode::Explore | crate::gui::GameMode::Combat)
        || (matches!(mode, crate::gui::GameMode::Gui)
            && matches!(base_mode, crate::gui::GameMode::Explore | crate::gui::GameMode::Combat))
}

/// The ability's shape (`g_abilityTargetShape` 0x00C35F74).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AimShape {
    Creature,
    Circle,
    Cone,
}

/// abi_base's `AOE_Type` of a circle and of a cone, as `g_abilityTargetShape` (0x00C35F74) holds them; the order writes
/// 1 itself for an ability with an `AOE_Idx` (0x00711E34).
pub const AOE_TYPE_CIRCLE: i32 = 1;
pub const AOE_TYPE_CONE: i32 = 2;

/// The shape `HandleMessage_PerformAbilityMessage` (0x00711B50) sets for the aim's ability once the order is done
/// (0x00711E0D to 0x00711E61): a circle where abi_base's `AOE_Idx` (read into 0x00C35F70) is above 0 (0x00711E32), else
/// the row's `AOE_Type` (read into 0x00C35F74 at 0x00711E61): [`AOE_TYPE_CIRCLE`], [`AOE_TYPE_CONE`], any other a
/// creature's.
pub fn ability_target_shape(aoe_idx: i32, aoe_type: i32) -> AimShape {
    if aoe_idx > 0 {
        return AimShape::Circle;
    }
    match aoe_type {
        AOE_TYPE_CIRCLE => AimShape::Circle,
        AOE_TYPE_CONE => AimShape::Cone,
        _ => AimShape::Creature,
    }
}

#[cfg(test)]
#[path = "ability_tests.rs"]
mod tests;
