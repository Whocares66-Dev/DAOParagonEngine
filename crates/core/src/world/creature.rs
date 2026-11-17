//! Script functions of an object's own state (dev/plan.md, workstream 3): its group and team,
//! combat state, rank, plot flag, AI level, weapon set, interactivity, its template's gender,
//! race and packages; distances, group hostility, roaming, `RandomFloat`. Each value is the
//! template's where it has one (the host sets them), else as scripts set it, else its default.
//!
//! `CCCreature` methods whose rule the core keeps in another module (each checked against its function, 2026-11):
//! `ConsumeAmmunition` 0x006A6740 is `shot_fired` (items/equipment.rs); `GetWeaponCombatRating` 0x006A8680, `GetWeaponBaseDamage`
//! 0x006A86F0 and `GetHandWeaponArmourPenetration` 0x006A87E0 are `weapon_column` (the same file), `GetHandItems` 0x006A2B40 its
//! `hands`; `FindItemByTag` 0x006A2E60, `CountItemsByTag` 0x006A2EA0 and `TakeItemsByTag` 0x006B3410 are the arms 675, 380 and 379
//! (scripting/commands/items/inventory.rs); `ForScript_EndHeartbeat` 0x0069F460 is the arm 343 (party.rs); `GetHealth` 0x006AB4B0 is
//! [`crate::world::properties::health_of`] and `SetCurrentHealth` 0x006A7DD0 `World::set_property` of the current health (the
//! spawn-dead creature's death, effects/death.rs); `AddAbility` 0x006A8A70 and `RemoveAbility` 0x006A8A40, the party's per-member
//! item-ability instances, are party/item_abilities.rs (called from 0x0062FB25, 0x0062FC4F, 0x0062FCAC);
//! `ForScript_GetClassRank` 0x006B1560 and `ForScript_SetClassRank` 0x006B6120 are the arms 623 and 325 below.

use crate::gui::GameMode;
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{
    ADD_ABILITY,
    ENGINE_SET_IMMORTAL,
    ENGINE_SET_MODAL_ABILITY_GUI,
    GET_ACTIVE_WEAPON_SET,
    GET_AI_LEVEL,
    // GetCombatState's command id: the PUSH at 0x006780EB, immediate at 0x006780EC, registers handler 0x0065DDD0.
    GET_BACKGROUND_DEFAULTS_INDEX,
    GET_CLASS_RANK,
    GET_COMBAT_STATE,
    GET_COMBATANT_TYPE,
    GET_CREATURE_CAN_BE_TRACKED,
    // GetCreatureTreasureCategory's command id: the PUSH at 0x006765CC, immediate at 0x006765CD, registers handler 0x0065F430.
    GET_CREATURE_GENDER,
    GET_CREATURE_RACIAL_TYPE,
    GET_CREATURE_RANK,
    GET_CREATURE_TREASURE_CATEGORY,
    GET_DISTANCE_BETWEEN,
    GET_GROUP_HOSTILITY,
    GET_GROUP_ID,
    GET_ITEM_IN_EQUIP_SLOT,
    GET_NEAREST_OBJECT,
    GET_NEAREST_OBJECT_BY_GROUP,
    GET_NEAREST_OBJECT_BY_HOSTILITY,
    GET_NEAREST_OBJECT_BY_TAG,
    GET_NEAREST_OBJECT_TO_LOCATION,
    GET_OBJECT_INTERACTIVE,
    GET_PACKAGE,
    GET_PACKAGE_AI,
    GET_ROAM_LOCATION,
    // GetTeamId's command id: the PUSH at 0x00677B2B registers handler 0x0065BCD0, immediate at 0x00677B30.
    GET_STEALTH_ENABLED,
    GET_TEAM_ID,
    GET_WEAPONS_UNSHEATHED_STATUS,
    HAS_ABILITY,
    IS_CONTROLLED,
    IS_HUMANOID,
    IS_IMMORTAL,
    IS_MODAL_ABILITY_ACTIVE,
    IS_PLOT,
    PRINT_INTEGER,
    RANDOM_FLOAT,
    REMOVE_ABILITY,
    RESET_REACTION,
    // SetCombatState's command id: InitializeCommands registers its handler 0x0065DD60 with the PUSH at 0x006780D5, immediate
    // at 0x006780D6.
    SET_AI_LEVEL,
    SET_CAN_CHANGE_EQUIPMENT,
    SET_CAN_USE_ITEM,
    SET_CLASS_RANK,
    SET_COMBAT_STATE,
    SET_CREATURE_CAN_BE_TRACKED,
    SET_CREATURE_GENDER,
    SET_CREATURE_IS_GHOST,
    SET_CREATURE_IS_STATUE,
    SET_CREATURE_RACIAL_TYPE,
    SET_CREATURE_RANK,
    SET_GROUP_HOSTILITY,
    SET_GROUP_ID,
    SET_OBJECT_ALWAYS_VISIBLE,
    SET_OBJECT_INTERACTIVE,
    SET_PLOT,
    SET_REACTION_OVERRIDE,
    SET_ROAM_LOCATION,
    SET_ROAM_RADIUS,
    // SetStealthEnabled's command: script command 758 (`ClientScriptCommand::SETSTEALTHENABLED` 0x006D7840).
    SET_STEALTH_ENABLED,
    SHOW_AS_ALLY_ON_MAP,
};
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;
use crate::world::state::object::ObjectType;

pub mod appearance;
pub mod char_type;
pub mod group_hostility;
pub mod pickable;
pub mod restore_state;

/// A state's getter and setter by their script.ldf numbers (0 for none), its key in the
/// object's state and its default.
const STATES: &[(u16, u16, &str, i32)] = &[
    // GetActiveWeaponSet 0x0065CD20 (ForScript_GetActiveWeaponSet 0x00797410: the equipment's attribute at +0x10).
    (GET_ACTIVE_WEAPON_SET, 0, "weapon_set", 0),
    // GetGroupId 0x0065BAA0 answers -1 for no object. The constructor's -1 (0x00699670: +0x3C0); ReadFields 0x0069AAD0 reads GroupId over it, so an object with no group
    // field (an item, a trigger, the one template without) keeps it.
    (GET_GROUP_ID, 470, "group", -1),
    // GetGroupId 0x0065BAA0 (any object, -1 for none), SetGroupId 0x0065BB00 above.
    // GetTeamId 0x0065BCD0 (SetTeamID 0x0065BC30 is the setter).
    (GET_TEAM_ID, 806, "team", -1),
    // GetCombatState 0x0065DDD0, SetCombatState 0x0065DD60.
    (GET_COMBAT_STATE, 525, "combat_state", 0),
    (GET_OBJECT_INTERACTIVE, 676, "interactive", 1),
    // GetCreatureRank 0x0066BB30, SetCreatureRank 0x00664520.
    (GET_CREATURE_RANK, 766, "rank", 0),
    (GET_AI_LEVEL, 222, "ai_level", 0),
    // IsPlot 0x00659B10 (byte +0x2C4).
    (IS_PLOT, 218, "plot", 0),
    (GET_CREATURE_GENDER, 264, "gender", 1),
    // The racial type (`CCCreature::GetRacialType` 0x006A7D90, `SetRacialType` 0x006A7D50): the stats' value, which the setter also
    // writes into the appearance record; a creature with neither answers -1 in the exe, the template's race here.
    (GET_CREATURE_RACIAL_TYPE, 270, "race", 0),
    // GetPackage 0x00661430 (creature +0x7E8), GetPackageAI 0x00661490 (+0x7EC).
    (GET_PACKAGE, 0, "package", 0),
    (GET_PACKAGE_AI, 0, "package_ai", 0),
    // GetCombatantType 0x00664640: the creature's `Combatant` (+0xBD4, read at 0x0066467E), 0 unless the template says otherwise.
    (GET_COMBATANT_TYPE, 0, "combatant", 0),
    // Immortal: read and set by is_immortal and set_immortal; a creature's health kept from
    // falling below 1 (properties.rs).
    // IsImmortal 0x00659BE0, Engine_SetImmortal 0x00659C50 (is_immortal / set_immortal below).
    (IS_IMMORTAL, 220, "immortal", 0),
    // IsHumanoid (0x00666450): apr_base's CombatModelTree contains "combat_humanoid"; the host says.
    (IS_HUMANOID, 0, "humanoid", 0),
    // In stealth.
    (GET_STEALTH_ENABLED, 758, "stealth", 0),
    // GetWeaponsUnsheathedStatus (0x00668A20 case 0): answered from the hands' drawn bytes by `weapons_drawn`
    // (0x007C34C0), below; no state of its own, the row only lists the getter.
    (GET_WEAPONS_UNSHEATHED_STATUS, 0, DRAWN_MAIN, 0),
    // The template's TreasureCategory, where the host gives it.
    // GetCreatureTreasureCategory 0x0065F430 (creature +0xBD0).
    (GET_CREATURE_TREASURE_CATEGORY, 0, "treasure_category", 0),
    // Frozen as a statue (+0xC94: the update's statue block, creature_update.rs, is skipped); a ghost; what an item's
    // usability test answered: kept, nothing reads the last two yet.
    // SetCreatureIsStatue (`CCCreature::SetIsStatue` 0x0069F4A0, `InPartyByte` 0x0069F140's neighbour +0xC94): the byte is `value != 0`,
    // and on it ends everything the creature is doing ([`set_statue`]).
    (PRINT_INTEGER, 642, "statue", 0),
    (PRINT_INTEGER, 643, "ghost", 0),
    (PRINT_INTEGER, 813, "can_use_item", 0),
    // Hostile (1) or not (0) whatever its group (combat.rs's hostile_to); ResetReaction (669)
    // removes it.
    // SetReactionOverride 0x0065BB70 (+0x3B8 = 1, +0x3BC = bHostile; no notification).
    (PRINT_INTEGER, 471, "reaction_override", 0),
    // Whether the Survival skill can track it: a creature can until a script says otherwise.
    (GET_CREATURE_CAN_BE_TRACKED, 764, "can_be_tracked", 1),
    // Drawn however far or hidden: kept, but nothing in the exe reads the byte (+0x2C6) it writes,
    // and it is not saved (DAOLib dev/script_commands/objects.md), so the host culls nothing by it.
    (PRINT_INTEGER, 187, "always_visible", 0),
    // Whether the player may change its equipment: kept for the interface, which has none yet.
    (PRINT_INTEGER, 391, "can_change_equipment", 1),
    // GetBackgroundDefaultsIndex (637) is computed in creature_function; its row here gives the arity.
    (GET_BACKGROUND_DEFAULTS_INDEX, 0, "background_defaults_index", 0),
    // ShowAsAllyOnMap (0x006665C0): the creature's +0xCB4, which the map lists a perceived creature by (map.rs).
    (PRINT_INTEGER, SHOW_AS_ALLY_ON_MAP, "show_as_ally_on_map", 0),
];

/// The combat block's drawn byte of the main hand (`CCCombatData` +0x08, set by EquipR and UnequipR) and of the off hand
/// (+0x09, EquipL and UnequipL): the one place a creature's drawn state is kept (`CCCombatData::SetWeaponsDrawn`
/// 0x007C33D0, read by `WeaponsDrawn` 0x007C34C0). Both are 0 when a creature is made (`CCCombatData::CCCombatData` 0x007C37A0).
/// An ability record's GUIType (+0x1B8) that raises no alert: `AddUberAbilityAlert` skips 0xC (`CMP EAX, 0xC` at 0x0062921A).
const GUI_TYPE_HIDDEN: i32 = 12;

pub const DRAWN_MAIN: &str = "drawn_main";
pub const DRAWN_OFF: &str = "drawn_off";
/// A creature's weapon style: the combat block's `+0x5C` (`GetWeaponStyle` 0x006A3C30), 0 none, 1 one weapon (with or without a
/// shield), 2 dual weapons, 3 two-handed; `SetWeaponSetRecord` (0x007C3600) writes it with the record.
pub const WEAPON_STYLE: &str = "weapon_style";
/// A creature's weapon style as it is now.
pub fn weapon_style(o: &crate::world::state::object::Object) -> i32 {
    o.state.get(WEAPON_STYLE).copied().unwrap_or(0)
}
/// The id of the weapon-set record the creature's weapons make (`CCCombatData` +0x1C, `SetWeaponSetRecord` 0x007C3600 from
/// `RefreshWeaponStyleTrees` 0x006B8D40): -1 none (the made default), 0 OW, 1 WS, 2 TW, 3 DW. `WeaponsDrawn` asks for both hands
/// of 1 and 3.
pub const WEAPON_RECORD: &str = "weapon_record";

/// `CCCombatData::SetWeaponSetRecord` (0x007C3600): the record's id kept as the creature's weapon-set record (+0x1C,
/// 0x007C3611), and the weapon style made of it (+0x5C): OW (0) and WS (1) 1 (0x007C3666), DW (3) 2 (0x007C3641), TW (2)
/// 3, any other (the none record, -1) 0 (the `SETNZ`/`SUB 1`/`AND 3` at 0x007C364E..0x007C365E). The record's tree names
/// it copies (+0x20, +0x3C) are the id's ([`crate::animation::trees::weapon_set_trees`]).
pub fn set_weapon_set_record(o: &mut crate::world::state::object::Object, record: i32) {
    let style = match record {
        0 | 1 => 1,
        3 => 2,
        2 => 3,
        _ => 0,
    };
    o.state.insert(WEAPON_STYLE, style);
    o.state.insert(WEAPON_RECORD, record);
}
/// The instance's or template's `WeaponsDrawn` (`CCCombatData` +0x0A), the state the idle re-check brings the hands back to.
pub const TEMPLATE_DRAWN: &str = "weapons_drawn";

/// Which hands `CCCombatData::SetWeaponsDrawn` (0x007C33D0) sets: 0 both, 1 the main hand, 2 the off hand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawnHand {
    Both,
    Main,
    Off,
}

/// `CCCombatData::SetWeaponsDrawn` (0x007C33D0): the drawn byte of the hand (of both) set to `drawn`. Its callers are
/// `CCCreature::UpdateWeaponTrees` (0x006A56B0: [`equip_animation_event`], [`refresh_wielded_weapons`]) and the
/// Sheathing sub-action's change with no clip (`CSSubActionHandler::DrawOrSheathe` 0x007A26E0, at 0x007A28E8).
pub fn set_weapons_drawn(o: &mut crate::world::state::object::Object, drawn: bool, which: DrawnHand) {
    let drawn = i32::from(drawn);
    if matches!(which, DrawnHand::Both | DrawnHand::Main) {
        o.state.insert(DRAWN_MAIN, drawn);
    }
    if matches!(which, DrawnHand::Both | DrawnHand::Off) {
        o.state.insert(DRAWN_OFF, drawn);
    }
}

/// Whether a hand's weapon is drawn (its byte).
pub fn hand_drawn(o: &crate::world::state::object::Object, right: bool) -> bool {
    o.state
        .get(if right { DRAWN_MAIN } else { DRAWN_OFF })
        .copied()
        .unwrap_or(0)
        != 0
}

/// `CCCombatData::WeaponsDrawn` (0x007C34C0), and so GetWeaponsUnsheathedStatus (160): by the weapon-set record, none (-1),
/// OW (0) and TW (2) are drawn with the main hand, WS (1) and DW (3) when both hands are, and anything else never.
pub fn weapons_drawn(o: &crate::world::state::object::Object) -> bool {
    let (main, off) = (hand_drawn(o, true), hand_drawn(o, false));
    match o.state.get(WEAPON_RECORD).copied().unwrap_or(-1) {
        -1 | 0 | 2 => main,
        1 | 3 => main && off,
        _ => false,
    }
}

/// The hands an animation event 3 to 6 moves (`CCCreature::UpdateWeaponTrees` 0x006A56B0): EquipR and UnequipR the main
/// hand, EquipL and UnequipL the off hand; any other id (the refresh passes 0) both.
pub fn event_hand(id: i32) -> DrawnHand {
    match id {
        3 | 5 => DrawnHand::Main,
        4 | 6 => DrawnHand::Off,
        _ => DrawnHand::Both,
    }
}

/// An equip or unequip animation event (events.gda 3 EquipR, 4 EquipL, 5 UnequipR, 6 UnequipL: `CCCreature::OnEquipAnimationEvent`
/// 0x006AAC00, `HandleEquipAnimationEvent` 0x006A64B0), the creature's side: the event's hand drawn at an Equip (3, 4) and
/// sheathed at an Unequip, whether or not that hand holds anything (`UpdateWeaponTrees` 0x006A56B0 sets the byte before it moves
/// the trees). The weapon's model moving to its node, and the trees' order, are the host's.
pub fn equip_animation_event(o: &mut crate::world::state::object::Object, id: i32) {
    // Only these four reach the handler (`OnEquipAnimationEvent` 0x006AAC00): the clip's other events (the draw's BlendStart, 11,
    // at 0.23 s of a staff's 108) are not UnequipL's or anyone's to move the hands.
    if (3..=6).contains(&id) {
        update_weapon_trees(o, matches!(id, 3 | 4), event_hand(id));
    }
}

/// `CCCreature::UpdateWeaponTrees(isEquip, eventId)` (0x006A56B0): the hand's drawn byte set (`SetWeaponsDrawn` 0x007C33D0,
/// 0x006A590D's two arms), then the animation set's trees moved ([`crate::animation::trees::TreeSet::update_weapon_trees`]),
/// which the host that has the set does in its turn, in order with the creature's other tree orders
/// ([`crate::world::properties::TreeOrder::WeaponTrees`]); a creature with no figure has nothing to move (0x006A591E).
pub fn update_weapon_trees(o: &mut crate::world::state::object::Object, equip: bool, which: DrawnHand) {
    set_weapons_drawn(o, equip, which);
    o.creature
        .tree_orders
        .push(crate::world::properties::TreeOrder::WeaponTrees { equip });
}

/// `CCCreature::RefreshWieldedWeapons` (0x006A6640), run after an item is equipped or unequipped (`OnItemEquipped` 0x006C16E0,
/// `OnItemUnequipped` 0x006C19F0, the model having been rebuilt): a creature with its weapons drawn keeps them so for any slot
/// but the weapon hands' (0 and 1), where the events 3 and 4 are raised again to hang them; otherwise both hands go to
/// sheathed (`UpdateWeaponTrees(0, 0)`).
pub fn refresh_wielded_weapons(o: &mut crate::world::state::object::Object, slot: i32) {
    if weapons_drawn(o) && !matches!(slot, 0 | 1) {
        equip_animation_event(o, 3);
        equip_animation_event(o, 4);
    } else {
        update_weapon_trees(o, false, DrawnHand::Both);
    }
}

/// What `CCCreature::RecheckWeaponsDrawn` (0x006A8580) did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recheck {
    /// The drawn state is the template's (and `force` is off): nothing.
    Same,
    /// A Sheathing command was queued at the back with no delay: int 0 is 1 (draw) for a template with `WeaponsDrawn`, else 2
    /// (toggle).
    Queued,
    /// The instant form raised the draws (events 3 and 4) of a template with `WeaponsDrawn`: the host takes the combat trees
    /// (`SetCombatTrees(1)`).
    Drawn,
    /// The instant form for a template without `WeaponsDrawn` does nothing.
    Kept,
}

/// `CCCreature::RecheckWeaponsDrawn(instant = 1, force)` (0x006A8580): when `WeaponsDrawn` (0x007C34C0) differs from the
/// template's byte (+0x0A), or `force`, the events 3 and 4 at once for a template that is drawn (the creature's load, 0x006C04C0
/// at 0x006C061C; a look change, `SetItemMaterialType` 0x00756540); nothing for one that is not.
pub fn recheck_instant(o: &mut crate::world::state::object::Object, force: bool) -> Recheck {
    let template = o.state.get(TEMPLATE_DRAWN).copied().unwrap_or(0) != 0;
    if weapons_drawn(o) == template && !force {
        return Recheck::Same;
    }
    if template {
        equip_animation_event(o, 3);
        equip_animation_event(o, 4);
        Recheck::Drawn
    } else {
        Recheck::Kept
    }
}

/// `RecheckWeaponsDrawn(instant = 0, force)`: the idle re-check's (0x006AB6E0 at 0x006AB7C2) Sheathing queued at the back
/// (`QueueNewCommand(39, ..)`, 0x006A8580), its int 0 1 for a template with `WeaponsDrawn` and 2 (toggle) otherwise, int 1 (the
/// delay) 0.
pub fn recheck_weapons_drawn(world: &mut crate::world::World, creature: u32, force: bool) -> Recheck {
    let Some(o) = world.get(creature) else {
        return Recheck::Same;
    };
    let template = o.state.get(TEMPLATE_DRAWN).copied().unwrap_or(0) != 0;
    if weapons_drawn(o) == template && !force {
        return Recheck::Same;
    }
    world.add_command(
        creature,
        crate::game::commands::CommandData {
            kind: crate::game::commands::SHEATHING,
            ints: vec![if template { 1 } else { 2 }, 0],
            // `QueueNewCommand`'s last argument 0 (`PUSH 0x0` before 0x006A865E): its end sends no COMMAND_COMPLETE.
            silent: true,
            ..Default::default()
        },
    );
    Recheck::Queued
}

/// The mode `AnimBase::OnModelActivated` (0x00A5D660) hands the creature's callback for its model's first activation, the model
/// just added to the scene (0x00A5D66B): `CCCreature::OnModelLoaded`'s test against 0 (`CMP EAX, EBX` with EBX 0, 0x006C0509).
pub const MODEL_LOADED: i32 = 0;
/// The mode for a model of another level of detail taking over (`AnimModelLods::ActivatePendingModel` 0x00A68910, 0x00A5D6AC):
/// `OnModelLoaded`'s `CMP EAX, 0x1` (0x006C0635).
pub const MODEL_LEVEL_SWAPPED: i32 = 1;

/// `CCCreature::OnCreated` (0x006C2010), a creature's last step of its load, in its order:
/// - a creature whose local `PHYSICS_DISABLED` (the well-known variable 11, key {0, 0xB} at 0x006C2052; absent is 0) is not
///   0 has its controller interaction count set to 0 (`SetControllerInteractionCount` 0x0069EBB0, 0x006C2074): its controller
///   is EXCLUDEd, met by no other's sweep;
/// - the mover's appearance type (0x00A63D10) and the module's tag slot (`CCModule::SetNamedSlot` 0x00602650) are the host's;
/// - its appearance loaded (`LoadAppearance(appearance, struct, 0, 1)` 0x006C1E00 -> `SetAppearance` 0x006C1400), whose model's
///   first activation runs [`on_model_loaded`] in [`MODEL_LOADED`];
/// - the twitch countdown's first roll (`ResetTwitchCountdown` 0x006C2118, its initial
///   [`crate::animation::idle_twitch::load_offset_ms`]) is drawn at the creature's first twitch pass ([`crate::animation::idle_twitch::update`]), as
///   the countdown is kept by the host with the figure that twitches (as `EndShared`'s reset is, `World::twitch_resets`): the
///   hostility to the controlled creature and the game mode are read then, not here;
/// - a creature whose top effect is a valid death one (`SEffectsHolder::HasTopDeathEffect(0)` 0x0079F4A0, 0x006C2122: a dead
///   creature restored from a save) gets the interactive effect (`CCObject::AddInteractiveEffect` 0x0069B900, 0x006C212D), the
///   shimmer of a body that holds loot.
///
/// Left: the debug name `"(%u)%ls"` of the id and tag handed to slot +0x70 (0x006C2183), which no rule reads, and slot +0x64's
/// call (0x006C218C), whose answer is dropped.
pub fn on_created(f: &mut Functions, creature: u32) {
    let disabled = f
        .world
        .get(creature)
        .is_some_and(|o| o.locals.ints.get(crate::gui::PHYSICS_DISABLED).is_some_and(|&v| v != 0));
    if disabled {
        crate::ai::movement::set_controller_interaction_count(f.world, creature, 0); // CALL 0x0069EBB0 at 0x006C2074
    }
    on_model_loaded(f.world, creature, MODEL_LOADED); // LoadAppearance 0x006C1E00 at 0x006C20CD
    if f.world
        .get(creature)
        .is_some_and(|o| crate::game::effects::has_top_death_effect(o, false))
    {
        f.add_interactive_effect(creature); // CALL 0x0069B900 at 0x006C212D
    }
}

/// `CCCreature::OnModelLoaded` (0x006C04C0), the callback `SetAppearance` (0x006C1400) hangs on every creature's model
/// (0x006C1565; `BuildModel` 0x006BDC70 hangs it again for a combat humanoid, 0x006BDD8E) and `OnModelActivated` calls through
/// `OnModelLoadedCallback` (0x006C13B0, `GetCreatureById`: a creature alone). A creature is made with its appearance waiting
/// (`OnCreated` 0x006C2010 -> `LoadAppearance(appearance, struct, 0, 1)` at 0x006C20CD, +0x7BC set at 0x006C1625), so the first
/// mode's whole body runs once for each creature at its load; the cut-offs for no model (0x006C0513) and no appearance waiting
/// (0x006C053E) belong to the deferred load, which Paragon does not have.
///
/// - [`MODEL_LOADED`]: the model's place, facing and head parts, the build of the appearance waiting (+0x7BC), the melee rings
///   (0x006AC2A0) and the model's shown state (slot 0x140 with `IsActive`) are the host's. Each mode in the stats' list is told to
///   the interface as on (`SetAbilityGuiAttribute(mode, 1)`, 0x006C060A), which
///   [`CreatureData::ability_status`](crate::game::combat::CreatureData::ability_status) answers for a mode with no other record. Then
///   the weapons drawn at once with no clip where the template says so (`RecheckWeaponsDrawn(1, 0)` 0x006A8580, 0x006C061C,
///   [`recheck_instant`]) and the statue byte (+0xC94) given again to `SetIsStatue` (0x0069F4A0, 0x006C062B, [`set_is_statue`]).
/// - [`MODEL_LEVEL_SWAPPED`]: the head's morph on a near model (`GetModelLodLevel` below 2, 0x006C0647) is the host's; then the
///   synced-kill alignment refreshed with its partner's (`SyncAlign::RefreshWithPartner` 0x007C1A60, 0x006C06B9,
///   [`crate::animation::sync_align::refresh_with_partner`]) and the hand items' stealth made due again (+0x7F8 = 1, 0x006C06BE).
///
/// Either way the fade is applied to the model (`ApplyFade(1)` 0x00695080, 0x006C06C9), the host's drawing of
/// [`crate::game::combat::decay::CorpseDecay::fade`]. Any other mode does nothing more.
pub fn on_model_loaded(world: &mut crate::world::World, creature: u32, mode: i32) {
    if !world.get(creature).is_some_and(|o| o.kind == ObjectType::Creature) {
        return;
    }
    match mode {
        MODEL_LOADED => {
            let Some(o) = world.get_mut(creature) else { return };
            recheck_instant(o, false); // CALL 0x006A8580 at 0x006C061C
            let statue = o.state.get("statue").copied().unwrap_or(0) != 0; // MOVZX EAX, byte [ESI + 0xC94]
            set_is_statue(world, creature, statue); // CALL 0x0069F4A0 at 0x006C062B
        }
        MODEL_LEVEL_SWAPPED => {
            crate::animation::sync_align::refresh_with_partner(world, creature); // CALL 0x007C1A60 at 0x006C06B9
            if let Some(o) = world.get_mut(creature) {
                o.creature.timers.stealth_dirty = true; // MOV byte [ESI + 0x7F8], 1 at 0x006C06BE
            }
        }
        _ => {}
    }
}

/// A state's key by its name, for setting one an object has not been given yet.
pub fn state_key(name: &str) -> Option<&'static str> {
    STATES.iter().map(|s| s.2).find(|k| *k == name)
}

/// The states a creature alone has (the exe's shared object getter and setter, 0x00668A20 and
/// 0x0066BE50, fall through for anything else: DAOLib dev/script_commands/Party.md and
/// spells_combat.md): their getters answer 0 and their setters do nothing for another object.
/// GetStealthEnabled, SetStealthEnabled, GetCreatureCanBeTracked, SetCreatureCanBeTracked,
/// SetCreatureRank.
/// SetCanChangeEquipment too, which keeps the int as a flag (inventory.md, 0x00665C80).
/// SetCreatureRacialType (0x0065A600, bio_appearance.md): any int, on a creature; the model rebuilt
/// from its own appearance is the host's, the scripts doing the rest (Chargen_SelectRace).
const CREATURE_ONLY: &[u16] = &[
    GET_STEALTH_ENABLED,
    SET_STEALTH_ENABLED,
    GET_CREATURE_CAN_BE_TRACKED,
    SET_CREATURE_CAN_BE_TRACKED,
    SET_CREATURE_RANK,
    SET_CAN_CHANGE_EQUIPMENT,
    SET_CREATURE_RACIAL_TYPE,
    // SetCreatureGender (0x0065A470): the object's creature cast (slot 0x10, CALL at 0x0065A4F5) null for any other kind.
    SET_CREATURE_GENDER,
    // SetCreatureIsStatue (case 0x282), SetCreatureIsGhost (0x283) and SetCanUseItem (0x32D) of `ScriptCommand::SetObjectProperty`
    // (0x0066BE50): cases of its creature cast alone (slot 0x10, CALL at 0x0066BEB8, `JZ` at 0x0066BEC2); any other object
    // falls through to the item, area-of-effect and placeable cases, which do not take them.
    SET_CREATURE_IS_STATUE,
    SET_CREATURE_IS_GHOST,
    SET_CAN_USE_ITEM,
];
/// These find the object with GetCreatureById, which answers null for any other kind: 0, and nothing stored (the `JZ`
/// at 0x0065DDB6 SetCombatState, 0x0065DE0C GetCombatState, 0x0065F464 GetCreatureTreasureCategory, 0x0065CD54
/// GetActiveWeaponSet, 0x00661464 GetPackage, 0x006614C4 GetPackageAI, 0x0066467C GetCombatantType, 0x00666625
/// ShowAsAllyOnMap and 0x0066BB6C GetCreatureRank).
const CREATURE_BY_ID_ONLY: &[u16] = &[
    GET_CREATURE_RANK,
    SHOW_AS_ALLY_ON_MAP,
    SET_COMBAT_STATE,
    GET_COMBAT_STATE,
    GET_CREATURE_TREASURE_CATEGORY,
    GET_ACTIVE_WEAPON_SET,
    GET_PACKAGE,
    GET_PACKAGE_AI,
    GET_COMBATANT_TYPE,
];

/// The flags of a `CCObject` (DAOLib dev/script_commands/objects.md): SetObjectAlwaysVisible,
/// IsPlot, SetPlot, IsImmortal, Engine_SetImmortal, and SetReactionOverride's +0x3B8/+0x3BC. Their handlers find the object
/// with `GetObjectById`, so an area, the module or the party answers 0 and is not set (SetReactionOverride 0x0065BB70: CALL
/// 0x005D5BE0 at 0x0065BBAF, `JZ` at 0x0065BBB6).
const OBJECT_ONLY: &[u16] = &[
    SET_REACTION_OVERRIDE,
    SET_OBJECT_ALWAYS_VISIBLE,
    IS_PLOT,
    SET_PLOT,
    IS_IMMORTAL,
    ENGINE_SET_IMMORTAL,
];

/// A creature's Health "don't regenerate" flag (the property's +0x74), which `SetPlot` sets: the
/// key in its state, read by properties.rs's regeneration.
pub(crate) const HEALTH_NO_REGEN: &str = "health_no_regen";

/// A creature's Health minimum (the property's +0x78), 1 while `Engine_SetImmortal` has made it
/// immortal: the key in its state, read by properties.rs's clamp of the current.
pub(crate) const HEALTH_MINIMUM: &str = "health_minimum";

/// `IsImmortal` (219, main-vtable slot +0x168, objects.md): the immortal int as stored (+0x2C0)
/// for an object not a creature, so 5 set gives 5; for a creature (0x006A3750) 1 when it is
/// non-zero or the command it is doing (`GetCurrentCommandType` 0x0073C600: the one under way, a queued one not
/// counted) is a deathblow (COMMAND_TYPE_DEATHBLOW, 38), else
/// 0. No object, an area, the module or the party: 0.
pub(crate) fn is_immortal(world: &crate::world::World, o: u32) -> i32 {
    let Some(x) = world.object(o) else { return 0 };
    let stored = x.state.get("immortal").copied().unwrap_or(0);
    if x.kind != ObjectType::Creature {
        return stored;
    }
    let deathblow = crate::game::commands::current_command_type(world, o) == crate::game::commands::DEATHBLOW;
    i32::from(stored != 0 || deathblow)
}

/// `Engine_SetImmortal` (220, slot +0x16C, objects.md): the int stored as given (+0x2C0). A
/// creature's (0x006AD130) also sets its Health's minimum to 1 for a non-zero int, 0 for zero
/// (Health's slot 12, 0x0079C490), so any later set of its current health stays at 1 or more
/// (properties.rs). Nothing for no object, an area, the module or the party. The death effect
/// calls it with 0 on an immortal creature before it is prepared (effects.rs).
pub fn set_immortal(world: &mut crate::world::World, o: u32, v: i32) {
    let Some(x) = world.object_mut(o) else { return };
    x.state.insert("immortal", v);
    if x.kind == ObjectType::Creature {
        x.state.insert(HEALTH_MINIMUM, i32::from(v != 0));
    }
}

/// A saved object's immortal flag (SavegameObjectImmortal 16220) as the save load puts it back: `CCObject::LoadFromStruct`
/// (0x00698ED0) stores the byte alone (+0x2BC), as the template's is (area.rs), not `set_immortal`'s property write. So a
/// follower the save has immortal keeps Health's minimum at 0, as seen in the original (`SetCreatureProperty` health 0
/// took it to 0, dead with no death effect), where after `Engine_SetImmortal(1)` the same write stopped at 1.
pub fn restore_immortal(world: &mut crate::world::World, o: u32, v: i32) {
    if let Some(x) = world.object_mut(o) {
        x.state.insert("immortal", v);
    }
}

/// A creature's sound set (creature +0x96C, a name such as `ss_pc_mhuman_wise`): the one its barks play from
/// (PlaySoundSet's lines are `sst_<set>`'s and `sse_<set>`'s), kept in its `strings` under this key. None or empty: no
/// set.
pub const SOUND_SET: &str = "sound_set";
/// A creature's default sound set (+0x988, saved as SavegameDefaultSoundSet 16952): its template's, or the last
/// SetSoundSet's. A model build of a changed appearance at the creature's own one goes back to it ([`rebuild_sound_set`]).
pub const DEFAULT_SOUND_SET: &str = "default_sound_set";

/// `CCCreature::ForScript_SetSoundSet` (0x006BD0E0, GOG; DAOLib dev/AUDIO.md "0x006BD0E0 in full", DAOLib 806d525):
/// nothing when the name is the creature's set already (0x004C0DE0 at 0x006BD12D, exact and case-sensitive); else
/// the name stored as given (+0x96C, 0x006BD155) and, with `default`, as the default too (+0x988, 0x006BD16B). Both
/// stores come before the project load (0x005BA220 at 0x006BD182), so a failed load leaves them; the load is handed to the
/// host's audio (`World::sound_set_loads`), which raises `Disable2DAProbabilities` (0x006BD1EB) then, not at a bark. The set
/// replaced is unloaded before it (0x005B8630 at 0x006BD14D, `World::sound_set_unloads`). Its callers: SetSoundSet
/// (182, `ScriptCommand::SETSOUNDSET` 0x00664350) with `default`; the template load (`load_sound_set`); the save load
/// (0x006BE980: SavegameDefaultSoundSet 16952 into +0x988, then SavegamePlayerSoundSet 16951 through this call without
/// `default`); the GUI's SetSoundSetMessage (0x0060B9C0, directly) without it; the creature's message handler
/// (0x006BE480) without it, assigning +0x988 too. Not a creature: nothing.
pub fn set_sound_set(world: &mut crate::world::World, creature: u32, name: &str, default: bool) {
    let Some(x) = world.object_mut(creature).filter(|x| x.kind == ObjectType::Creature) else {
        return;
    };
    // An equal name skips the default's store too (that store is inside the branch).
    if x.strings.get(SOUND_SET).map_or("", String::as_str) == name {
        return;
    }
    let replaced = x.strings.insert(SOUND_SET, name.to_owned());
    if default {
        x.strings.insert(DEFAULT_SOUND_SET, name.to_owned());
    }
    // The set it had (+0x980 not 0, 0x006BD13C) lets its project go first (`SoundManager::UnloadProject` 0x005B8630, CALL
    // 0x006BD14D, before the stores): the host's audio, ahead of the load below.
    if let Some(old) = replaced.filter(|old| !old.is_empty()) {
        world.sound_set_unloads.push((world.sound_set_loads.len(), old));
    }
    // An empty name loads nothing (0x006BD173); else the project's load and its `Disable2DAProbabilities` test, the host's
    // audio, at the assignment.
    if !name.is_empty() {
        world.sound_set_loads.push((creature, name.to_owned())); // CALL 0x006BD182
    }
}

/// `CCCreature::HandleMessage_SetSoundSetMessage` (0x006BE480): the message's string (+4) given through `ForScript_SetSoundSet`
/// without `default` (CALL 0x006BE48E, [`set_sound_set`]), then stored as the default (+0x988, 0x006BE49A) whatever that call
/// did, so a name equal to the set, which the call leaves alone, still becomes the default. Handled (`MOV AL, 1`, 0x006BE4A0).
/// The handler is the creature's (filed for `CCCreature` by 0x006BFC00): for a receiver of another class the registry finds
/// none and the message is not handled (`MessageRegistry::Dispatch` 0x004D8330, `XOR AL, AL` at 0x004D8375), nothing stored.
///
/// Left: the app's GUI dispatch has no arm calling this. The message is made only by the movies' text route
/// (`SetSoundSetMessage::Create` 0x00607D30 from `GuiExternal::BuildSendMessage` 0x00524E30), which sends it to the object
/// the movie's path names; the voice page names the GUI system, whose own handler (0x0060B9C0,
/// `chargen::handle_message_set_sound_set`) is the one Paragon runs. The exe's code names no movie that sends it to a
/// creature's path, so none is routed here.
pub fn handle_message_set_sound_set_message(world: &mut crate::world::World, creature: u32, name: &str) -> bool {
    if !world.get(creature).is_some_and(|x| x.kind == ObjectType::Creature) {
        return false;
    }
    set_sound_set(world, creature, name, false);
    if let Some(x) = world.object_mut(creature) {
        x.strings.insert(DEFAULT_SOUND_SET, name.to_owned());
    }
    true
}

/// apr_base's `Default_Sound_Set` (0x1F6B90F1), the sound set a creature takes with an appearance that is not its own
/// (`CCCreature::BuildModel` 0x006BDC70 at 0x006BE063: `CRules::GetString(2, row, 0x1F6B90F1)`).
const DEFAULT_SOUND_SET_COLUMN: &str = "Default_Sound_Set";

/// The sound set `CCCreature::BuildModel` (0x006BDC70) leaves on a creature whose appearance it has rebuilt after a change (its
/// `SetAppearance` 0x006C1400 passes the change in `BuildModel`'s third argument): the appearance copy's own row (+0x58) is the
/// one it was made with (+0x5A, `original`): the creature's default sound set (+0x988) again (0x006BE021 to 0x006BE02C, `SetSoundSet`
/// without `default`); another row: its apr_base `Default_Sound_Set`, where the table has one (0x006BE063 to 0x006BE08A).
pub fn rebuild_sound_set(
    world: &mut crate::world::World,
    data: Option<&dyn crate::world::game::Data>,
    creature: u32,
    original: i32,
) {
    let Some(x) = world.get(creature).filter(|x| x.kind == ObjectType::Creature) else {
        return;
    };
    let row = x.appearance;
    let set = if row == original {
        Some(x.strings.get(DEFAULT_SOUND_SET).cloned().unwrap_or_default())
    } else {
        data.and_then(|d| d.m2da_string(crate::TABLE_APPEARANCE, DEFAULT_SOUND_SET_COLUMN, row, ""))
    };
    if let Some(set) = set {
        set_sound_set(world, creature, &set, false);
    }
}

/// The template load's part (0x006C06F0): the template's SoundSet resource name cut at its first '.' (0x006C0972 to
/// 0x006C099A) stored as the default (+0x988, 0x006C09C7) whatever the set is, then given through `set_sound_set`
/// without `default` (0x006C09DE). Not a creature: nothing.
pub fn load_sound_set(world: &mut crate::world::World, creature: u32, template_set: &str) {
    let Some(x) = world.object_mut(creature).filter(|x| x.kind == ObjectType::Creature) else {
        return;
    };
    let template_set = template_set.split('.').next().unwrap_or_default();
    x.strings.insert(DEFAULT_SOUND_SET, template_set.to_owned());
    set_sound_set(world, creature, template_set, false);
}

/// A creature's sound set (`SOUND_SET`, +0x96C): empty for none, or for no creature.
pub fn sound_set(world: &crate::world::World, creature: u32) -> &str {
    world
        .get(creature)
        .and_then(|x| x.strings.get(SOUND_SET))
        .map_or("", String::as_str)
}

/// A creature's Disable2DAProbabilities flag (+0x969, a byte): the set's project says so (its group `VO`'s property of that
/// name is 1) when `SetSoundSet` 0x006BD0E0 loads it (0x006BD1EB tests it, 0x006BD1ED: `mov [ebx+0x969], 1`), and nothing clears it, not even a
/// set that is changed. While it stands, every bark of the creature plays (`EntryTables::ignores_probabilities`). It is
/// kept in the creature's `state`, set by the host's audio, which is the one that reads the project.
pub const IGNORES_2DA_PROBABILITIES: &str = "ignores_2da_probabilities";

/// The creature's flag is raised (0x006BD1EB); nothing for a thing that is not a creature.
pub fn set_ignores_2da_probabilities(world: &mut crate::world::World, creature: u32) {
    if let Some(x) = world.object_mut(creature).filter(|x| x.kind == ObjectType::Creature) {
        x.state.insert(IGNORES_2DA_PROBABILITIES, 1);
    }
}

/// Whether the creature's Disable2DAProbabilities flag (+0x969) is raised.
pub fn ignores_2da_probabilities(world: &crate::world::World, creature: u32) -> bool {
    world
        .get(creature)
        .is_some_and(|x| x.state.get(IGNORES_2DA_PROBABILITIES).copied().unwrap_or(0) != 0)
}

/// What a GetNearestObject* asks for (the shared handler ScriptCommand::GetNearestObjects 0x00671510 serves 127 and 433
/// to 436) besides the type and the flags: a tag (435; empty for the
/// rest), a group (436; -1, any, for the rest) and whether only hostile objects count (127, an
/// on/off switch; off for the rest). The handler starts the group at -1 and the hostility at 0
/// (0x0067156E, 0x00671572), which the commands that pop neither keep.
pub(crate) struct Nearest {
    pub(crate) tag: String,
    pub(crate) group: i32,
    pub(crate) hostile: bool,
}

impl Nearest {
    fn any() -> Self {
        Nearest {
            tag: String::new(),
            group: -1,
            hostile: false,
        }
    }
}

/// Part of the nearest-object script commands: the ids of an area's objects in the order of its list sorted by x
/// (CCArea +0x690, which those queries walk); equal x are in the reverse of the order they joined the area in: `AddToObjectLists`
/// (0x00682450) inserts at `FindObjectIndexByX` (0x0067CD00), whose search goes right only of an element below the x (the
/// `FCOMPP` at 0x0067CD7C and the `JP` at 0x0067CD83 take the right half for x above the element alone, so an equal one is
/// gone left of), so a later one comes before an equal one. The list follows each object's current x, not its x when it
/// joined: every kind's position change (`OnPositionChanged`: CCObject 0x00697AE0, CCCreature 0x006B5EF0, CCPlaceable
/// 0x0074BB70, CCSoundObject 0x007C2010, CCAreaOfEffectObject 0x007E64A0) runs `ResortObjectByX` (0x0067F660), one insertion
/// step that carries the object past each neighbour whose x is strictly beyond its own and stops at an equal one, so the
/// list stays sorted. Only where a moved object lands on exactly another's x does history decide (it stays on the side it
/// came from); the join order stands for it here. Core has no area type (an area is an id the world's objects carry), so
/// the list is built from the world here, beside the commands that read it; every walk of +0x690 takes this order.
///
/// A projectile carries an area's id and is on no area's list: `CProjectile::Start` (0x007E8700) writes its +0x254
/// (0x007E8728) and puts its model in the area's scene (`AddModelToArea` 0x007E69B0), and does not call `CCArea::AddObject`
/// (0x0068BF90), the one caller of `AddToObjectLists`, itself called by `CCObject::SetLocation` (0x00696F90) alone.
pub fn area_by_x(world: &crate::world::World, area: u32) -> Vec<u32> {
    let mut sorted: Vec<(f32, u64, u32)> = world
        .ids()
        .into_iter()
        .filter_map(|id| world.get(id))
        .filter(|o| o.area == area && o.kind != ObjectType::Projectile)
        .map(|o| (o.position.x, o.area_joined, o.id))
        .collect();
    sorted.sort_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)).then(a.2.cmp(&b.2)));
    sorted.into_iter().map(|(_, _, id)| id).collect()
}

/// `CCCreatureStats::RemoveAbility` (0x0071EF00) for a creature that holds the ability, of a type but an item's (an item
/// ability goes through [`crate::game::party::item_abilities::remove_ability`]): the script command RemoveAbility (0x00669AB0, at
/// 0x00669BA2, mode 3) and `CharGen_ClearAbilityList` (0x0071F160, at its call of 0x0071EF00, mode 1) both end here. The ability
/// goes out of its vector; its passive and animation tree go off with it (properties.rs `sync_passives`: `ApplyPassive(false)`
/// and the tree's count); the party's tracking is worked out again for a member, the current quickbar's slots for it are emptied
/// and its queued uses dropped. The party's tracking is worked out again past the mode test (0x0071EF66: the script's mode is 3, `CharGen_ClearAbilityList`'s
/// is 1, neither the 2 that skips the block). No ability-acquired event (an item ability's alone, type 4), and its cooldown stays.
pub(crate) fn remove_ability(f: &mut Functions<'_>, o: u32, ability: i32) {
    // `CooldownManager::Remove` (0x0071C7E0) takes the entry off the abilities' list but not out of the cooling
    // list while it cools, which `Find` (0x0071C250) still reads: the cooldown kept here runs out as it does.
    let held = f.world.get_mut(o).is_some_and(|c| c.abilities.remove(&ability));
    f.sync_passives(o);
    // RemoveAbility goes on for a held ability only: its slots on the current quickbar are emptied (the party data's
    // `RemoveQuickslotsFor` 0x0062BFA0 with no tag, mode 1; mode 3's `PartyData::RemoveAbility` 0x0062CF60 ends there too), then
    // its queued uses go (0x0071F12C).
    if held {
        // The party's tracking worked out again (`CCParty::UpdateSurvival`, 0x0071F002) only for a creature in the party
        // (`IsInParty`, tested at 0x0071EFF6).
        let member = crate::game::party::membership::in_party(f.world, o); // CALL 0x00631830 at 0x0071EFEF
        if member {
            f.refresh_survival();
        }
        crate::gui::quickbar::remove_quickslots_for(f.world, o, ability, None);
        f.world.remove_queued_ability_commands(o, ability);
    }
}

impl Functions<'_> {
    /// The body of script command 433 (GetNearestObject) and of 127, 434 and 435 (GetNearestObjectByHostility,
    /// GetNearestObjectToLocation, GetNearestObjectByTag), which share its handler 0x00671510.
    ///
    /// The GetNearestObject* search (ScriptBackend::GetNearestObjects 0x006849C0 and its filter
    /// 0x0067FEC0; lib-agent-2's reading, 2026-10-18, lib-agent-2-nearest.md): the objects of the
    /// source's area, nearest first by squared 3-D distance from `at`, as many as asked (0 or
    /// fewer is 1), each passing, in order:
    /// - active, unless a tag is asked for (scripts find a creature they set inactive by its tag,
    ///   bhm100tr_jowan_caught's Irving, Greagoir and Duncan);
    /// - the type mask (OBJECT_TYPE_* bits);
    /// - the tag, compared without case (`ECString::EqualsNoCase` in the filter 0x0067FEC0, whose body 0x004C0350 lowers A-Z);
    /// - the group, unless -1;
    /// - hostile to the source by IsObjectHostile's rule (0x0064B900, both creatures), when asked;
    /// - living, when asked: the health slot (+0x120) above 0, so an item (-1) never is;
    /// - perceived, when asked: in the source creature's perceived set (+0xC18), membership alone
    ///   (sight and stealth decide what goes in the set, perception.rs). A source that is not a
    ///   creature dereferences null in the exe; here it perceives nothing.
    ///
    /// The source itself only with `include_self`. Equal distances keep the exe's scan order, the
    /// area's list sorted by x walked outward from the source (0x006849C0, as `area_by_x` holds it).
    pub(crate) fn get_nearest_objects(
        &self,
        area: u32,
        at: Vec3,
        from: u32,
        kind: i32,
        count: i32,
        living: bool,
        perceived: bool,
        include_self: bool,
        what: &Nearest,
    ) -> Vec<Value> {
        let seen = self
            .world
            .get(from)
            .filter(|o| o.kind == ObjectType::Creature)
            .map(|o| o.creature.perceived.clone())
            .unwrap_or_default();
        let passes = |o: &crate::world::state::object::Object| {
            (o.is_active() || !what.tag.is_empty())
                && (kind == -1 || o.kind.bit() & kind != 0)
                && (what.tag.is_empty() || o.tag.eq_ignore_ascii_case(&what.tag))
                && (what.group == -1 || o.state.get("group").copied().unwrap_or(-1) == what.group)
                && (!what.hostile || crate::game::combat::hostile_to(self.world, o.id, from))
                && (!living || crate::world::properties::health_of(self.world, o.id) > 0)
                && (!perceived || seen.contains(&o.id))
        };
        // GetNearestObjects (0x006849C0): the area's list sorted by x, the source found in it (0x00684AEE and 0x00684B02: none, no result),
        // the source first at distance 0 with include_self when it passes the filter, then the list walked outward from the
        // source's index. An id already held is skipped, an id the world no longer has is skipped, and an object that fails the
        // filter is skipped without a stop test.
        let sorted = area_by_x(self.world, area);
        let Some(start) = sorted.iter().position(|&id| id == from) else {
            return Vec::new();
        };
        let wanted = count.max(1) as usize; // 0x00671510 clamps the count to at least 1 before the call
        let mut found: Vec<(f32, u32)> = Vec::new();
        if include_self && self.world.get(from).is_some_and(passes) {
            found.insert(0, (0.0, from));
        }
        // The walk from the source's index (0x00684D71-0x00684DA3, one code with 0x00684DD0's: `area_index::walk_nearest`),
        // the ends of the list at 0x00684B8F and 0x00684BB7, the stop test at 0x00684CAD, the insertion at 0x00684D2F.
        let world = &*self.world;
        let found = crate::world::area_index::walk_nearest(&sorted, start, at, wanted, found, |id| {
            world.get(id).filter(|o| passes(o)).map(|o| o.position)
        });
        // The caller (the command's handler, 0x00671828) keeps the first `count` of the list given.
        found
            .into_iter()
            .take(wanted)
            .map(|(_, id)| Value::Object(id))
            .collect()
    }

    /// The banner of an ability given (`Notifications::AddUberAbilityAlert` 0x006291C0): only when the ability's GUI record
    /// (`GuiAbilityRecords::Find` 0x0062C730: here an abi_base row) exists and its GUIType (+0x1B8) is not 12; the record's
    /// name (+0x1C8, `NameStrRef`, hash 0x3273F70D, read at 0x0062CA5B) and icon (+0xD0, `Icon`) go with it. The record is an abi_base row:
    /// `GuiAbilityRecords::Find` (0x0062C730) reads each field of it from table 1 by column hash (GUIType 0xDE32796D into
    /// +0x1B8 at 0x0062C97D).
    fn alert_ability_given(&mut self, creature: u32, ability: i32, kind: i32) {
        let Some(d) = self.data else { return };
        let Some(ability_type) = d.m2da_int(1, "AbilityType", ability, "") else {
            return;
        };
        if d.m2da_int(1, "GUIType", ability, "") == Some(GUI_TYPE_HIDDEN) {
            return;
        }
        let name = d.m2da_int(1, "NameStrRef", ability, "").unwrap_or(0);
        let icon = d.m2da_string(1, "Icon", ability, "").unwrap_or_default();
        self.world
            .interface
            .alert_requests
            .push(crate::gui::AlertRequest::UberAbility {
                creature,
                ability,
                kind,
                name,
                icon,
                ability_type,
            });
    }

    /// An object-state function by its number (one `arity` lists).
    pub(crate) fn creature_function(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        let only_creatures = CREATURE_ONLY.contains(&command) || CREATURE_BY_ID_ONLY.contains(&command);
        let only_objects = OBJECT_ONLY.contains(&command);
        let fits = |o: &crate::world::state::object::Object| {
            (!only_creatures || o.kind == ObjectType::Creature) && (!only_objects || o.kind.is_object())
        };
        if matches!(command, GET_CREATURE_GENDER | GET_CREATURE_RACIAL_TYPE) {
            // GetCreatureGender (0x0065A400), GetCreatureRacialType (0x0065A590): a creature's,
            // -1 for anything else and no object (DAOLib dev/script_commands/bio_appearance.md).
            let key = if command == GET_CREATURE_GENDER {
                "gender"
            } else {
                "race"
            };
            let o = m.pop_object()?;
            let v = match self.world.get(o) {
                Some(o) if o.kind == ObjectType::Creature => o
                    .state
                    .get(key)
                    .copied()
                    .unwrap_or(if command == GET_CREATURE_GENDER { 1 } else { 0 }),
                _ => -1,
            };
            m.push(Value::Int(v));
            return Ok(());
        }
        if command == GET_BACKGROUND_DEFAULTS_INDEX {
            // GetBackgroundDefaultsIndex (0x0066C500 over 0x0071BE90): race * 1000 + class * 100 + background, as the
            // party's hero set-up computes it (party/names.rs); -1 for anything not a creature.
            let o = m.pop_object()?;
            // A creature without a stats object (no properties, the convention `set_hero` uses) leaves the result -1
            // (`JZ` at 0x0066C548, the +0x7C4 attribute's Get answering null).
            let v = if self
                .world
                .get(o)
                .is_some_and(|c| c.kind == ObjectType::Creature && !c.properties.is_empty())
            {
                crate::game::party::names::background_defaults_index(self.world, o)
            } else {
                -1
            };
            m.push(Value::Int(v));
            return Ok(());
        }
        if command == IS_IMMORTAL {
            let o = m.pop_object()?;
            m.push(Value::Int(is_immortal(self.world, o)));
            return Ok(());
        }
        if command == ENGINE_SET_IMMORTAL {
            let o = m.pop_object()?;
            let v = m.pop_int()?;
            set_immortal(self.world, o, v);
            return Ok(());
        }
        // IsHumanoid is read from the creature's appearance as it stands (`ForScript_IsHumanoid`, 0x006A25A0), so a hero
        // whose race creation has just changed is answered for the new look; the state is the host's where there is no data.
        if command == IS_HUMANOID && self.data.is_some() {
            let o = m.pop_object()?;
            let v = i32::from(
                self.world.get(o).is_some() && crate::game::combat::attack::deathblow_start::combat_humanoid(self, o),
            );
            m.push(Value::Int(v));
            return Ok(());
        }
        // GetWeaponsUnsheathedStatus (0x00668A20 case 0): `CCCombatData::WeaponsDrawn` on a creature's combat block, 0 for
        // anything else.
        if command == GET_WEAPONS_UNSHEATHED_STATUS {
            let o = m.pop_object()?;
            let v = self
                .world
                .get(o)
                .filter(|x| x.kind == ObjectType::Creature)
                .map_or(0, |x| i32::from(weapons_drawn(x)));
            m.push(Value::Int(v));
            return Ok(());
        }
        // GetAILevel (0x00659DE0) and SetAILevel (0x00659E40), DAOLib dev/PARTY.md:519, :525: the level as
        // the engine chooses it (or the one a script pinned), -1 unlocking.
        if command == GET_AI_LEVEL {
            let o = m.pop_object()?;
            // The object found by `GetObjectById` (CALL 0x005D5BE0 at 0x00659E0B): an area, the module or the party is none,
            // and so is an id not there; the answer then stays -1 (`OR ESI, -1` at 0x00659E08, `JZ` at 0x00659E12). Any
            // other object answers the level its `CCObject` holds at +0x2B0 (0x00659E14), a placeable's, a trigger's or an
            // area of effect's as well as a creature's (`held_ai_level`).
            let v = if self.world.object(o).is_some() {
                crate::ai::ai_level::held_ai_level(self.world, o)
            } else {
                -1
            };
            m.push(Value::Int(v));
            return Ok(());
        }
        if command == SET_AI_LEVEL {
            let o = m.pop_object()?;
            let v = m.pop_int()?;
            // SETAILEVEL (0x00659E40) finds its object with `GetObjectById` (CALL 0x005D5BE0 at 0x00659E80): any class but an
            // area, the module or the party, which `set_ai_level` tests.
            crate::ai::ai_level::set_ai_level(self.world, o, v);
            return Ok(());
        }
        if let Some(&(_, _, key, default)) = STATES.iter().find(|s| s.0 == command) {
            let o = m.pop_object()?;
            // GetGroupId (0x0065BAA0) finds its object with `GetObjectById` (CALL 0x005D5BE0 at 0x0065BACB), which answers
            // null for an area, the module or the party: -1, the answer it starts with (`OR ESI, -1` at 0x0065BAC8).
            let found = if command == GET_GROUP_ID {
                self.world.object(o)
            } else {
                self.world.get(o)
            };
            let v = match found {
                Some(o) if fits(o) => o.state.get(key).copied().unwrap_or(default),
                Some(_) => 0,
                None => default,
            };
            m.push(Value::Int(v));
            return Ok(());
        }
        if command == SET_GROUP_ID {
            // SetGroupId (0x0065BB00, reaction.md): a creature's change of group tells perception
            // who now differs in hostility (perception.rs); any other object's is a plain write.
            let o = m.pop_object()?;
            let group = m.pop_int()?;
            // The object found by `GetObjectById` (CALL 0x005D5BE0 at 0x0065BB3F): an area, the module or the party is none,
            // and nothing is written (`JZ` at 0x0065BB46).
            let Some(x) = self.world.object(o) else { return Ok(()) };
            let (creature, old) = (
                x.kind == ObjectType::Creature,
                crate::game::combat::perception::group(self.world, o),
            );
            if creature && old == group {
                return Ok(());
            }
            if let Some(x) = self.world.get_mut(o) {
                x.state.insert("group", group);
            }
            if creature {
                crate::game::combat::perception::group_changed(self.world, o, old);
            }
            return Ok(());
        }
        if command == SET_OBJECT_INTERACTIVE {
            // SetObjectInteractive (case 0x2A4 of `ScriptCommand::SetObjectProperty` 0x0066BE50, 0x0066C163): any object
            // `GetObjectById` (0x005D5BE0, `JZ` at 0x0066BEA9) finds, an area, the module and the party none, given whether the
            // int is not 0 (`SETNZ` at 0x0066C172) through `CCObject::SetObjectInteractive` (CALL 0x0069BA70 at 0x0066C176).
            let o = m.pop_object()?;
            let on = m.pop_int()? != 0;
            if self.world.object(o).is_some() {
                self.set_object_interactive(o, on);
            }
            return Ok(());
        }
        if let Some(&(_, _, key, _)) = STATES.iter().find(|s| s.1 == command) {
            let o = m.pop_object()?;
            let v = m.pop_int()?;
            // SetCanChangeEquipment, SetObjectAlwaysVisible (0x00661C00) and SetPlot (0x00659B70)
            // keep the int as a flag; so does ShowAsAllyOnMap (0x006665C0), its `SETNZ` at 0x00666635 handed to the
            // bool attribute's setter (+0xCB4, slot +0x54).
            let v = if matches!(
                command,
                SET_CAN_CHANGE_EQUIPMENT
                    | SET_OBJECT_ALWAYS_VISIBLE
                    | SET_PLOT
                    | SET_CREATURE_IS_STATUE
                    | SHOW_AS_ALLY_ON_MAP
            ) {
                i32::from(v != 0)
            } else {
                v
            };
            // SetCreatureGender (0x0065A470) and SetCreatureRacialType (0x0065A600) act only for a different value,
            // and then rebuild the model through SetAppearance (0x006C1400).
            let held = self.world.get(o).filter(|x| x.kind == ObjectType::Creature).map(|x| {
                x.state
                    .get(key)
                    .copied()
                    .unwrap_or(i32::from(command == SET_CREATURE_GENDER))
            });
            let appearance =
                matches!(command, SET_CREATURE_GENDER | SET_CREATURE_RACIAL_TYPE) && held.is_some_and(|h| h != v);
            // The gender stored is 1 where the number is not 1 to 3 (CAppearance::SetGender 0x00747B50, called at 0x0065A554 on
            // the copy and again at 0x006A68CF by CCCreature::SetGender 0x006A68C0), the change test above having compared the
            // number as given (0x0065A50B).
            let v = if command == SET_CREATURE_GENDER {
                crate::world::creature::appearance::set_gender(v)
            } else {
                v
            };
            // SetAppearance's own compare (0x006C147F) is of the copy's gender, clamped, against the creature's: a number out of
            // range for a creature of gender 1 rebuilds unchanged. A new race keeps row and gender and is not a change (CALL at
            // 0x0065A67E, the creature's own appearance).
            let appearance_changed = command == SET_CREATURE_GENDER && held != Some(v);
            // SetCombatState (0x006AE0A0) returns at once for the value it holds, and stores the script's int raw.
            if command == SET_COMBAT_STATE
                && self
                    .world
                    .get(o)
                    .is_some_and(|x| x.kind == ObjectType::Creature && x.state.get(key).copied().unwrap_or(0) == v)
            {
                return Ok(());
            }
            // SetStealthEnabled (0x006A2400) and SetGhost (0x006BBFC0) act on a change of the stored int alone, and their
            // hand items' effects follow (effects/hand_items.rs).
            // SetStealthEnabled also takes an unchanged value through while the game mode is 9, loading (0x006A244C).
            let loading = command == SET_STEALTH_ENABLED && self.world.interface.game_mode == GameMode::Loading;
            let changed = matches!(command, SET_STEALTH_ENABLED | SET_CREATURE_IS_GHOST)
                && self.world.get(o).is_some_and(|x| {
                    x.kind == ObjectType::Creature
                        && fits(x)
                        && (loading || x.state.get(key).copied().unwrap_or(0) != v)
                });
            // SetTeamId (0x0065BC30) takes the object out of its area's team and puts it back at the end of the new
            // team's list (`CCArea::RemoveObjectFromTeam` 0x00687A50, `AddObjectToTeam` 0x00687980), which GetTeam lists
            // in that order: the join's number, kept in "team_seq".
            // The write is made only where the object's area (slot 0xA0) is found: with none the handler returns with no
            // removal, no add and no store (`JZ` at 0x0065BC94).
            let in_area = key != "team"
                || self
                    .world
                    .get(o)
                    .is_some_and(|x| self.world.get(x.area).is_some_and(|a| a.kind == ObjectType::Area));
            let team_seq = (key == "team" && in_area).then(|| self.world.next_team_seq()); // CALL AddObjectToTeam at 0x0065BCAD
            if let Some(x) = self.world.get_mut(o).filter(|o| in_area && fits(o)) {
                if let Some(seq) = team_seq {
                    x.state.insert("team_seq", seq);
                }
                // SetTeamId (0x0065BC30) writes the current team (+0x3C4) and not the original (+0x3C8), which a pooled
                // creature's reset (0x006AB900) puts back: the team the creature had before its first change is kept.
                if key == "team" {
                    let before = x.state.get(key).copied().unwrap_or(-1);
                    x.state.entry("team_original").or_insert(before);
                }
                x.state.insert(key, v);
                // Only 1 enters combat; any other value runs the leave, which puts the attack target back to none
                // (0x006ABBF0, DAOLib dev/ANIMATION.md).
                if command == SET_COMBAT_STATE && v != 1 && x.kind == ObjectType::Creature {
                    x.creature.attack_target = None;
                }
                // SetPlot on a creature (0x006AD1A0) also sets its Health's "don't regenerate"
                // flag (+0x74), so a creature made plot by script stops regenerating health
                // (properties.rs); a template's Plot does not (objects.md).
                if command == SET_PLOT && x.kind == ObjectType::Creature {
                    x.state.insert(HEALTH_NO_REGEN, v);
                }
            }
            if changed {
                match command {
                    // The CALL at 0x006D78B2 (SETSTEALTHENABLED).
                    SET_STEALTH_ENABLED => crate::game::effects::set_stealth_enabled(self.world, o), // 0x006D78B2
                    _ => self.ghost_changed(o, v != 0),
                }
            }
            if command == SET_CREATURE_IS_STATUE {
                set_is_statue(self.world, o, v != 0);
            }
            // SetCombatState (0x006AE0A0) runs the enter or leave for every change of the value (0x006AE0B7), then UpdateAILevel,
            // which reads nothing the enter or leave writes. The enter's command is queued here, inside the call
            // ([`crate::game::carry_out::enter_combat_commands`], #521); the rest of the enter, and the leave, are the host's.
            if command == SET_COMBAT_STATE {
                if self.world.get(o).is_some_and(|x| x.kind == ObjectType::Creature) {
                    let entered = (v == 1).then(|| crate::game::carry_out::enter_combat_commands(self, o)); // CALL 0x006AE0B9
                    self.world.combat_changes.push((o, v, entered)); // CALL 0x006AE0B9 / 0x006AE0C0
                }
                crate::ai::ai_level::update_ai_level(self.world, o);
            }
            if appearance {
                crate::game::items::equipment::set_appearance(self, o, appearance_changed); // CALL 0x006C1400 at 0x0065A562
                if command == SET_CREATURE_GENDER {
                    set_gender(self.world, o); // CALL 0x006A68C0 at 0x0065A56E
                }
            }
            return Ok(());
        }
        match command {
            // IsControlled 0x00660C90: handler (DAOLib dev/script_commands)
            IS_CONTROLLED => {
                // #34: IsControlled (0x006316D0): in the party's selection, the controlled
                // creature or any other the player has selected with it (party.rs).
                let o = m.pop_object()?;
                m.push(Value::Int(
                    crate::game::party::selection::selection(self.world).contains(&o).into(),
                ));
            }
            GET_DISTANCE_BETWEEN => {
                let a = m.pop_object()?;
                let b = m.pop_object()?;
                // GetDistanceBetween (0x00655A50): each id found (`GetGameObjectById` 0x005D5840) and taken as an object (its
                // slot +0x18, 0x00655AC9/0x00655ADA, as `GetObjectById` 0x005D5BE0 takes it): the module, an area or the
                // party is no object, and the answer stays -1 (0x00655A59). No area test: two objects in different areas
                // give the plain difference of their positions (+0x120, `SUBPS` at 0x00655B2A, `Magnitude` 0x00451990).
                let d = match (self.world.object(a), self.world.object(b)) {
                    (Some(a), Some(b)) => a.position.distance(b.position),
                    _ => -1.0,
                };
                m.push(Value::Float(d));
            }
            // GetGroupHostility 0x0065B920: handler (DAOLib dev/script_commands)
            GET_GROUP_HOSTILITY => {
                // GetGroupHostility (0x0064B9A0, reaction.md): the matrix alone, overrides not
                // read; a group is never hostile to itself.
                let a = m.pop_int()?;
                let b = m.pop_int()?;
                m.push(Value::Int(self.world.hostile(a, b).into()));
            }
            // SetGroupHostility 0x0065B9A0: handler (DAOLib dev/script_commands)
            SET_GROUP_HOSTILITY => {
                // SetGroupHostility (0x0064C060, reaction.md): nothing for a group with itself or where the value
                // is the hostility held (0 or 1, compared as the raw int); else 1 makes them hostile and any
                // other value (2 included, which no hostility equals) not, and perception is refreshed, in the
                // controlled creature's area alone (perception.rs).
                let a = m.pop_int()?;
                let b = m.pop_int()?;
                let value = m.pop_int()?;
                if a != b && i32::from(self.world.hostile(a, b)) != value {
                    self.world.set_hostile(a, b, value == 1);
                    crate::game::combat::perception::group_hostility_changed(self.world, a, b);
                }
            }
            HAS_ABILITY => {
                // HasAbility (0x00669AB0, case 252): 0 for an ability not above 0, an object no creature
                // (`GetCreatureById` 0x005D58C0) or an ability with no abi_base row (`CRules::GetInt(1, ability,
                // AbilityType)`, the tests at 0x00669B57..0x00669B67, then 0 pushed at 0x00669C4D); else
                // `CCCreatureStats::HasAbility(ability, type)` (0x0071BEC0 at 0x00669C34), whether the ability is in
                // its type's vector, which the one list in the order given holds (abilities.rs). With no tables at
                // hand the row is not asked for (as AddAbility).
                let o = m.pop_object()?;
                let ability = m.pop_int()?;
                let row = self
                    .data
                    .is_none_or(|d| d.m2da_int(1, "AbilityType", ability, "").is_some());
                let has = ability > 0
                    && row
                    && self
                        .world
                        .get(o)
                        .is_some_and(|c| c.kind == ObjectType::Creature && c.abilities.contains(&ability));
                m.push(Value::Int(has.into()));
            }
            // Engine_SetModalAbilityGUI 0x00669E80: handler (DAOLib dev/script_commands)
            ENGINE_SET_MODAL_ABILITY_GUI => {
                // Engine_SetModalAbilityGUI: the modal ability switched on or off, as the upkeep
                // effect's apply and removal (effect_upkeep_h) say (0x0071DA90, modal.rs).
                let o = m.pop_object()?;
                let ability = m.pop_int()?;
                let on = m.pop_int()? != 0;
                // `ScriptCommand::SETMODALABILITY` calls `Engine_SetModalAbilityGUI` (0x0071DA90) at 0x00669F0A with quiet 0, which
                // tells the interface through `SetAbilityGuiAttribute` (0x00719A40) at 0x0071DCA8. The object is found by
                // `GetCreatureById` (CALL 0x005D58C0 at 0x00669EE8): anything not a creature is none and nothing is done
                // (`JZ` at 0x00669EEF). The first int popped is the ability, the second the switch (pushed in that order
                // before the call, 0x00669EFB..0x00669EFC).
                if self.world.get(o).is_some_and(|c| c.kind == ObjectType::Creature) {
                    self.set_modal_ability(o, ability, on, false); // call at 0x00669F0A
                }
            }
            // IsModalAbilityActive 0x0066DD80: handler (DAOLib dev/script_commands)
            IS_MODAL_ABILITY_ACTIVE => {
                // IsModalAbilityActive: as Engine_SetModalAbilityGUI set it. Without it the AI
                // switches a modal ability on again each time it may (the Rage demon's
                // MONSTER_AURA_FIRE, 90151, every frame).
                let o = m.pop_object()?;
                let ability = m.pop_int()?;
                // The object found by `GetCreatureById` (CALL 0x005D58C0 at 0x0066DDD5): anything not a creature is none and
                // the answer stays 0 (`JZ` at 0x0066DDDC); a creature's stats' modal list (+0xF8) is searched for the
                // ability (`VectorContains` 0x008663A0 at 0x0066DDFC).
                let on = self
                    .world
                    .get(o)
                    .is_some_and(|o| o.kind == ObjectType::Creature && o.creature.modal.contains(&ability));
                m.push(Value::Int(on.into()));
            }
            ADD_ABILITY => {
                // AddAbility (0x00669AB0, case 253; ClientScriptCommand::ADDABILITY, the same body, call 0x006D91BD): a creature, an
                // ability above 0 with an abi_base row (`CRules::GetInt(1, ability, AbilityType)`), and not type 4, an item's
                // ability (refused silently); with no tables at hand the row is not asked for (as RemoveAbility).
                let o = m.pop_object()?;
                let ability = m.pop_int()?;
                let uber = m.pop_int()? != 0;
                let kind = self.data.map(|d| d.m2da_int(1, "AbilityType", ability, ""));
                let allowed = ability > 0 && !matches!(kind, Some(None) | Some(Some(4)));
                if !allowed || !self.world.get(o).is_some_and(|c| c.kind == ObjectType::Creature) {
                    return Ok(());
                }
                // `CCCreatureStats::AddAbility` (0x0071EAC0, called with item -1 at 0x00669BCB) reads the type again
                // (`GetAbilityType` 0x00719990) and returns at once for type 0 (`JZ` at 0x0071EB07): nothing is added.
                let typed = kind.is_none_or(|k| crate::game::combat::abilities::list_of(k).is_some());
                let added = typed && self.world.get_mut(o).is_some_and(|c| c.abilities.add_ability(ability));
                // The third argument set and the creature in the party's pool (`CCParty::IsInPartyPool`):
                // `Notifications::AddUberAbilityAlert(creature, type, ability)` (0x006291C0), the banner of an ability given.
                if uber && crate::game::party::membership::in_pool(self.world, o) {
                    self.alert_ability_given(o, ability, kind.flatten().unwrap_or(0));
                }
                // Its passive on the creature's properties (properties.rs).
                self.sync_passives(o);
                // The command native 0x00669AB0 calls AddAbility (0x0071EAC0, at 0x00669BCB), which works the party's
                // tracking out again (0x0071EB7F) for a creature in the party (`CCParty::IsInParty`, tested at 0x0071EB71);
                // it returns early for an ability already held (type 4 excepted, 0x0071EB1C), so only an ability newly given
                // refreshes.
                if added && crate::game::party::membership::in_party(self.world, o) {
                    self.refresh_survival();
                }
            }
            REMOVE_ABILITY => {
                // RemoveAbility (0x00669AB0, case 254; DAOLib dev/script_commands/stats.md): on a
                // creature, an ability above 0 with an abi_base row whose AbilityType is not 4: an
                // item ability is silently kept, as AddAbility refuses one. No event. With no
                // tables at hand the row is not asked for. Its passive and animation tree go off with it
                // (properties.rs `sync_passives`), its slots on the current quickbar are emptied and its queued uses dropped;
                // its cooldown stays (see below).
                let o = m.pop_object()?;
                let ability = m.pop_int()?;
                let kind = self.data.map(|d| d.m2da_int(1, "AbilityType", ability, ""));
                let removable = ability > 0 && !matches!(kind, Some(None) | Some(Some(4)));
                if self.world.get(o).is_some_and(|c| c.kind == ObjectType::Creature) && removable {
                    remove_ability(self, o, ability); // CALL 0x0071EF00 at 0x00669BA2
                }
            }
            // GetItemInEquipSlot 0x00669C70: handler (DAOLib dev/script_commands)
            GET_ITEM_IN_EQUIP_SLOT => {
                // GetItemInEquipSlot (items.rs): the set -1, the active one.
                let slot = m.pop_int()?;
                let creature = m.pop_object()?;
                let set = m.pop_int()?;
                m.push(Value::Object(self.item_in_equip_slot(creature, slot, set)));
            }
            GET_NEAREST_OBJECT
            | GET_NEAREST_OBJECT_BY_TAG
            | GET_NEAREST_OBJECT_BY_GROUP
            | GET_NEAREST_OBJECT_BY_HOSTILITY => {
                let from = m.pop_object()?;
                let mut what = Nearest::any();
                match command {
                    GET_NEAREST_OBJECT_BY_TAG => what.tag = m.pop_string()?.to_string(),
                    GET_NEAREST_OBJECT_BY_GROUP => what.group = m.pop_int()?,
                    GET_NEAREST_OBJECT_BY_HOSTILITY => what.hostile = m.pop_int()? != 0,
                    _ => {}
                }
                let kind = m.pop_int()?;
                let count = m.pop_int()?;
                let living = m.pop_int()? != 0;
                let perceived = m.pop_int()? != 0;
                let include_self = m.pop_int()? != 0;
                // The source found by `GetObjectById` (CALL 0x005D5BE0 at 0x006717B7: an area, the module or the party is none)
                // and its area by `CCObject::Area` (CALL 0x00695180 at 0x006717C4: none where its area id names no area); either
                // missing pushes the empty array (`JZ` at 0x006717C0 and 0x006717CB to 0x00671828).
                let source = self
                    .world
                    .object(from)
                    .and_then(|o| self.world.area(from).map(|area| (area, o.position)));
                let found = source.map_or_else(Vec::new, |(area, at)| {
                    self.get_nearest_objects(area, at, from, kind, count, living, perceived, include_self, &what) // 0x00671800
                });
                m.push(Value::array(0x43, found));
            }
            GET_NEAREST_OBJECT_TO_LOCATION => {
                // GetNearestObjectToLocation (0x00684DD0, DAOLib dev/script_commands/get_nearest.md): the area's X-sorted list walked
                // outward from the location, only the id and type-bit tests (inactive objects count), by 3-D squared distance.
                let l = self.pop_location(m)?;
                let kind = m.pop_int()?;
                // A count of 0 or less is 1 (0x006716AB), and the ids are cut to it (0x00671845).
                let count = m.pop_int()?.max(1) as usize; // StackPopInteger called at 0x0067169A
                // The location's area found by `GetGameObjectById` (CALL 0x005D5840 at 0x0067170E): an id that names no game
                // object (an empty location's OBJECT_INVALID) searches nothing, and the empty array is pushed (`JZ` at
                // 0x00671715 to 0x00671828), though objects may carry that id as their area.
                let sorted = if self.world.get(l.area).is_some() {
                    area_by_x(self.world, l.area)
                } else {
                    Vec::new()
                };
                let world = &*self.world;
                let found = crate::world::area_index::nearest_objects(
                    &sorted,
                    l.position,
                    kind as u32,
                    count,
                    |id| {
                        world.get(id).map(|o| crate::world::area_index::Spatial {
                            kind: o.kind.bit().trailing_zeros() as u8 + 1,
                            pos: o.position,
                        })
                    },
                    |id| world.get(id).map(|o| o.position.x),
                );
                let found: Vec<Value> = found.into_iter().take(count).map(Value::Object).collect();
                m.push(Value::array(crate::game::combat::OBJECTS, found)); // StackPushArray called at 0x006718C4
            }
            RESET_REACTION => {
                // ResetReaction (0x0065BBE0, reaction.md): SetReactionOverride's (471, any object,
                // the raw int) undone on any object, its groups' hostility again. Neither tells
                // perception.
                let o = m.pop_object()?;
                if let Some(o) = self.world.get_mut(o) {
                    o.state.remove("reaction_override");
                }
            }
            SET_CLASS_RANK => {
                // SetClassRank (0x0065F490 into `CCCreature::ForScript_SetClassRank` 0x006B6120, DAOLib dev/script_commands/placeables.md): a creature's
                // class list (combat.rs's CreatureData) walked in order for the first entry of the class: a rank of 0 takes it out
                // where it stands (`RemoveAt`), any other sets its rank in place; with none found, a rank other than 0 is added at
                // the end (`push_back`) and 0 does nothing. Nothing is recomputed and no event sent. Anything not a creature: nothing.
                let o = m.pop_object()?;
                let class = m.pop_int()?;
                let rank = m.pop_int()?;
                set_class_rank(self.world, o, class, rank); // CALL 0x0065F4F8
            }
            GET_CLASS_RANK => {
                // GetClassRank (0x0065F510 into `CCCreature::ForScript_GetClassRank` 0x006B1560): the rank of the first entry of the
                // class in a creature's list (+0x544, walked in order), else 0. The list is a save's as loaded, then as SetClassRank
                // changes it.
                let o = m.pop_object()?;
                let class = m.pop_int()?;
                let rank = self
                    .world
                    .get(o)
                    .and_then(|o| o.creature.class_ranks.iter().find(|&&(c, _)| c == class))
                    .map_or(0, |&(_, rank)| rank);
                m.push(Value::Int(rank));
            }
            // RandomFloat 0x0064EB20 (random.rs unit: MSVC rand on its own state, 0 to 1 inclusive).
            RANDOM_FLOAT => {
                let n = self.random_unit();
                m.push(Value::Float(n));
            }
            // SetRoamRadius 0x00666AB0: handler (DAOLib dev/script_commands)
            SET_ROAM_RADIUS => {
                let o = m.pop_object()?;
                let r = m.pop_float()?;
                // The object is found by `GetCreatureById` (CALL 0x005D58C0 at 0x00666AEF): anything not a creature is none
                // and nothing is written (`JZ` at 0x00666AF6); a creature's +0xCE0 takes the float as given (0x00666AFC).
                if let Some(o) = self.world.get_mut(o).filter(|c| c.kind == ObjectType::Creature) {
                    o.roam_radius = r;
                }
            }
            // SetRoamLocation 0x00666A10: handler (DAOLib dev/script_commands)
            SET_ROAM_LOCATION => {
                let o = m.pop_object()?;
                let l = self.pop_location(m)?;
                // The object is found by `GetCreatureById` (CALL 0x005D58C0 at 0x00666A5B): anything not a creature is none
                // and nothing is written (`JZ` at 0x00666A62). Only the position is read back (+0xCD0, `MOVAPS` at 0x00666A81).
                if let Some(o) = self.world.get_mut(o).filter(|c| c.kind == ObjectType::Creature) {
                    o.roam = Some(l);
                }
            }
            // GetRoamLocation 0x006668D0: handler (DAOLib dev/script_commands)
            GET_ROAM_LOCATION => {
                let o = m.pop_object()?;
                // 0x0066696F: a creature found gives its roam position (+0xCD0, zero until set: the creature's
                // memory is zeroed when it is made), its own area (+0x254) and the zero orientation; none found keeps the
                // constructor's default (the CALL to 0x007ABD00 at 0x00666916, area -1), pushed as it is. The object is found
                // by `GetCreatureById` (CALL 0x005D58C0 at 0x00666960): anything not a creature is none (`JZ` at 0x00666967).
                let l = self
                    .world
                    .get(o)
                    .filter(|c| c.kind == ObjectType::Creature)
                    .map_or_else(crate::game::commands::Location::empty, |c| {
                        crate::game::commands::Location {
                            area: c.area,
                            position: c.roam.map_or(Vec3::ZERO, |r| r.position),
                            ..crate::game::commands::Location::empty() // the constructor's CALL at 0x00666916
                        }
                    });
                let v = self.keep_location(l);
                m.push(v);
            }
            _ => unreachable!("arity() lists only these"),
        }
        Ok(())
    }
}

/// The arguments the object-state functions take (script.ldf).
pub(crate) fn arity(command: u16) -> Option<u8> {
    // 0 is STATES' "none" (and PrintInteger, which is not here).
    if command == PRINT_INTEGER {
        return None;
    }
    if STATES.iter().any(|s| s.0 == command) {
        return Some(1);
    }
    if STATES.iter().any(|s| s.1 == command) {
        return Some(2);
    }
    Some(match command {
        IS_CONTROLLED | GET_ROAM_LOCATION => 1,          // IsControlled, GetRoamLocation
        GET_DISTANCE_BETWEEN | GET_GROUP_HOSTILITY => 2, // GetDistanceBetween, GetGroupHostility
        HAS_ABILITY => 2,                                // HasAbility
        ADD_ABILITY => 3,                                // AddAbility
        ENGINE_SET_MODAL_ABILITY_GUI => 3,               // Engine_SetModalAbilityGUI
        IS_MODAL_ABILITY_ACTIVE => 2,                    // IsModalAbilityActive
        GET_NEAREST_OBJECT => 6,                         // GetNearestObject
        GET_NEAREST_OBJECT_TO_LOCATION => 3,             // GetNearestObjectToLocation
        GET_NEAREST_OBJECT_BY_TAG | GET_NEAREST_OBJECT_BY_GROUP | GET_NEAREST_OBJECT_BY_HOSTILITY => 7, // GetNearestObjectByTag, ByGroup, ByHostility
        REMOVE_ABILITY => 2,
        SET_ROAM_RADIUS | SET_ROAM_LOCATION => 2, // SetRoamRadius, SetRoamLocation
        SET_GROUP_HOSTILITY => 3,                 // SetGroupHostility
        GET_ITEM_IN_EQUIP_SLOT => 3,              // GetItemInEquipSlot
        RANDOM_FLOAT => 0,                        // RandomFloat
        RESET_REACTION => 1,                      // ResetReaction
        GET_CLASS_RANK => 2,                      // GetClassRank
        SET_CLASS_RANK => 3,                      // SetClassRank
        _ => return None,
    })
}

/// `CCCreature::SetGender` (0x006A68C0, from SetCreatureGender 0x0065A470 at 0x0065A56E), after the gender is stored on the
/// creature's appearance (`CAppearance::SetGender` at 0x006A68CF, the "gender" state its caller wrote): where the creature is
/// the party's leader (party +0x1E8 against the creature's id, 0x006A68F2), the talk tables are ordered by its gender
/// (`CTlkTable::SetGender`, 0x006A6904 and 0x006A691A), female for 2, as `SetPartyLeader` orders them.
pub(crate) fn set_gender(world: &mut crate::world::World, o: u32) {
    if crate::game::party::membership::leader(world) != o {
        return; // JNZ at 0x006A68F5
    }
    let female = world.get(o).and_then(|c| c.state.get("gender")).copied() == Some(crate::gui::portrait::GENDER_FEMALE); // CMP [ECX + 0x50], 2 at 0x006A68FD
    world.party_state.talk_female = Some(female);
}

/// `CCCreature::SetIsStatue` (0x0069F4A0, from SetCreatureIsStatue 0x0066BE50): the statue byte (+0xC94, the state "statue") is
/// written first, whichever way (0x0069F4A9), with no test of the value it held. A creature made a statue has everything it was
/// doing ended, `ClearAllCommands(1, 1)` (0x0069F4B7, the hard clear: what is not static dropped, the command under way ended
/// as cleared, a static one too). Then its animation is paused (slot 0x4C at 0x0069F4C9), its next animation (`GetNextAnimation` 0x00695700, AnimBase +0x140)
/// played again from its start (slot 0xB0 `Play(anim, 1.0, -2.0, 1)` at 0x0069F4F1) and its speed set to 0 (slot 0x58 at
/// 0x0069F500); made a creature again, it is unpaused (0x0069F515) and its speed set back to 1 (0x0069F524). The clips are the
/// host's: the change is queued for it ([`crate::world::World::statues`]). The update's statue block, which a statue skips, is the turn's
/// [`crate::world_update::Turn::statue_block`]. Nothing for a thing that is not a creature.
pub fn set_is_statue(world: &mut crate::world::World, o: u32, statue: bool) {
    let Some(x) = world.get_mut(o).filter(|x| x.kind == ObjectType::Creature) else {
        return;
    };
    x.state.insert("statue", i32::from(statue)); // MOV byte [ESI + 0xC94], AL at 0x0069F4A9
    if statue {
        // PUSH 1 / PUSH 1 / CALL 0x0073C930 at 0x0069F4B3: hard and and_static, a static command under way ended too.
        world.clear_all_commands_with(o, true, true);
    }
    // Slot 0x4C, the creature's `SetAnimationPaused`: paused at 0x0069F4C9, unpaused at 0x0069F515.
    set_animation_paused(world, o, statue);
    world.statues.push((o, statue));
}

/// `CCCreature::SetAnimationPaused` (0x0069F590, the creature's slot 0x4C): the object's pause first (`CCObject::
/// SetAnimationPaused` 0x00695380, at 0x0069F599: the animation object's pause, which is the host's clips), then the
/// creature's look-at: disabled when it pauses (`LookAt::Disable` 0x006C9E60 at 0x0069F5AC), enabled when it resumes
/// (`LookAt::Enable` 0x006CAB00 at 0x0069F5B6). The look-at is the host's: each is queued for it in the order of the calls
/// ([`crate::world::World::look_at_switches`]), so a pause and a resume of one frame end as the later one.
pub fn set_animation_paused(world: &mut crate::world::World, o: u32, paused: bool) {
    world.look_at_switches.push((o, !paused));
}

/// `CCCreature::ForScript_SetClassRank` (0x006B6120): the creature's class list (+0x544) walked in order for the first entry of
/// `class`: a `rank` of 0 takes it out where it stands (`RemoveAt`), any other sets its rank in place; with none found, a rank
/// other than 0 is added at the end (`push_back`) and 0 does nothing. Its callers: the script command `SetClassRank`
/// (0x0065F490) and the creature's load, once for each entry of SavegameCreatureClassRankList (`CCCreature::LoadFromStruct`
/// 0x006BE980, CALL 0x006BEF48). Anything not a creature: nothing.
pub fn set_class_rank(world: &mut crate::world::World, creature: u32, class: i32, rank: i32) {
    let Some(o) = world.get_mut(creature).filter(|o| o.kind == ObjectType::Creature) else {
        return;
    };
    let ranks = &mut o.creature.class_ranks;
    match ranks.iter().position(|&(c, _)| c == class) {
        Some(at) if rank == 0 => {
            ranks.remove(at);
        }
        Some(at) => ranks[at].1 = rank,
        None if rank != 0 => ranks.push((class, rank)),
        None => {}
    }
}

/// `CCCreature::GetMinimapFlags` (0x006A4270), the word the map movies draw a creature's dot by: 1 the hostile byte (+0x4E8), 2 in
/// the party (+0x4F8, which the creature's update sets from `CCParty::IsInParty`, 0x006BD4D0), 4 shown as an ally on the map
/// (+0xCB4, ShowAsAllyOnMap), 8 the controlled creature itself (`CClientExoApp::GetControlledCreatureId`). The hostile byte
/// +0x4E8 is the cached IsHostile, which `CCCreature::OnGroupChanged` (0x006B8250) writes as `GetGroupHostility(party+0x1E4, group+0x3C0) == 1`
/// ([`crate::game::combat::perception::cache_hostility`]; party+0x1E4 is the party's group, [`crate::game::party::membership::PARTY_GROUP`]), not the hostility to
/// the controlled creature. `0` for a creature that is not there.
pub fn get_minimap_flags(world: &crate::world::World, creature: u32, controlled: u32) -> i32 {
    let Some(o) = world.get(creature) else {
        return MINIMAP_NONE;
    };
    let ally = o.state.get("show_as_ally_on_map").is_some_and(|v| *v != 0);
    let flag = |set: bool, bit: i32| if set { bit } else { MINIMAP_NONE };
    flag(
        crate::gui::explore_actions::is_hostile(world, creature),
        MINIMAP_HOSTILE,
    ) | flag(crate::game::party::membership::in_party(world, creature), MINIMAP_PARTY)
        | flag(ally, MINIMAP_ALLY)
        | flag(creature == controlled, MINIMAP_CONTROLLED)
}

/// [`get_minimap_flags`]' answer for no flag, and for a creature that is not there (0x006A4270).
pub const MINIMAP_NONE: i32 = 0;
/// [`get_minimap_flags`]' bit for a hostile creature (the cached IsHostile, +0x4E8; 0x006A4270).
pub const MINIMAP_HOSTILE: i32 = 1;
/// [`get_minimap_flags`]' bit for a party member (+0x4F8; 0x006A4270).
pub const MINIMAP_PARTY: i32 = 2;
/// [`get_minimap_flags`]' bit for a creature shown as an ally on the map (0x006A4270).
pub const MINIMAP_ALLY: i32 = 4;
/// [`get_minimap_flags`]' bit for the controlled creature (0x006A4270).
pub const MINIMAP_CONTROLLED: i32 = 8;

/// Whether a holder's removing an item tells the holder INVENTORY_REMOVED. `CCCreature::OnItemRemoved` (0x006A2FA0, the
/// holder's override of `ItemPossessor::OnItemRemoved` 0x007633C0, which `ItemLocation::Remove` 0x007619E0 calls on the owner
/// and which raises the event, 0x00763240) sets the item flag 0x2 (no inventory events) for the base call only when the
/// party exists (`GetParty` 0x006A2CC0, the JZ at 0x006A2FD4) and the creature is not in it (`IsInParty` 0x00631830, the JNZ
/// at 0x006A2FF2): a creature outside the active party, a companion left at camp too, is told nothing of what leaves its
/// equipment or pack, while with no party every creature is told. Any other holder (the party's pack, a placeable, a store)
/// raises it as before.
pub(crate) fn raises_item_removed(world: &crate::world::World, holder: u32) -> bool {
    !world.get(holder).is_some_and(|h| h.kind == ObjectType::Creature)
        || crate::game::party::membership::get_party(world).is_none()
        || crate::game::party::membership::in_party(world, holder)
}

/// Whether a holder's adding an item tells the holder INVENTORY_ADDED (the possessor's slot 7, `CCCreature::OnItemAdded`
/// 0x006A2EE0, its OR of 2 into the flags at 0x006A2F5B, put back at 0x006A2F7B, which `RaiseInventoryAddedEvent` 0x00763100 tests at 0x00763123):
/// a creature's own possessor raises it only with a party (`GetParty` 0x006A2CC0, the JZ at 0x006A2F14) that has the
/// creature active in it (`IsInParty` 0x00631830, the JZ at 0x006A2F32). A pool member's backpack is the party's, whose
/// possessor is `CCParty` (`CCParty::OnItemAdded` 0x006313A0, not this one), so an add into a member at camp is told as
/// any party add is; any other holder is told.
pub(crate) fn raises_item_added(world: &crate::world::World, holder: u32) -> bool {
    let possessor = world.pack_of(holder);
    possessor != holder
        || !world.get(holder).is_some_and(|h| h.kind == ObjectType::Creature)
        || crate::game::party::membership::is_active_party_member(world, holder)
}

/// `CCCreature::GetShownInRoom` (0x006A0E70, vtable +0x138; the safe-location discs ask it; `GETISVISIBLE` does not, it reads the byte +0x23C itself): the object's room
/// flag (`CCObject::GetShownInRoom`, +0x23C, [`refresh_shown_in_room`]) and, besides, either it is in the party (+0x4F8) or its
/// stealth word (+0x7F0) is 0: a stealthed creature outside the party is not shown even in a room in view.
pub fn shown_in_room(world: &crate::world::World, creature: u32) -> bool {
    world.get(creature).is_some_and(|o| {
        o.shown_in_room
            && (crate::game::party::membership::in_party(world, creature)
                || o.state.get("stealth").copied().unwrap_or(0) == 0)
    })
}

/// Whether an object's room lets its model be drawn:
/// - A creature by its shown-in-room flag as `CCObject::ApplyShownInRoomFlag` (0x0069A7A0) reads it, through the creature's
///   `GetShownInRoom` (vtable +0x138, CALL at 0x0069A7CF, [`shown_in_room`]: the room's darkness below 0.7, and a stealthed
///   creature outside the party not shown). The function sets (slot +0x9C, 0x0069A8B5) or clears (slot +0xA0, 0x0069A8E5)
///   flag 1 on every graphics object the creature lists (`CCCreature::AppendModelObjects` 0x006B7330, vtable +0x1BC, CALL at
///   0x0069A7F5: its model and its two wielded weapons) and on each of its effects' ([`holder_emits`]). With the flag cleared
///   the object's nodes leave the visibility query (DAOLib dev/COLLISION.md, "Show"), so the creature is not drawn in a room
///   seen before or never seen. Its scripts and AI run on.
/// - A placeable by its flag (+0x23C) as its update makes it from its rooms' state (`CCPlaceable::AIUpdate` 0x0074D8C0,
///   [`crate::world::objects::placeables::placeable_ai_update`]) and `CCPlaceable::SetShownInRoom` (0x0074BDC0) applies it: drawn in a room in view or
///   seen before.
/// - Any other object by its room (`rooms.hidden`, the app's world/rooms.rs): not drawn in a room the party has never seen.
pub fn shown_in_its_room(
    world: &crate::world::World,
    rooms: &crate::world::rooms::RoomVisibility,
    object: u32,
) -> bool {
    match world.get(object).map(|o| o.kind) {
        Some(ObjectType::Creature) => shown_in_room(world, object),
        Some(ObjectType::Placeable) => world.get(object).is_some_and(|o| o.shown_in_room),
        _ => !rooms.hidden.contains(&object),
    }
}

/// The emit bit of the effects on `holder`, tested before the spawn count (0x005530DC; DAOLib EFFECTS.md, "The emit bit"): what
/// `CCObject::ApplyShownInRoomFlag` (0x0069A7A0) puts on each effect of the object (`VfxManager::CollectEffectsOfObject`
/// 0x0079E4C0, CALL at 0x0069A81C), set (slot +0x9C) or cleared (slot +0xA0) by its `GetShownInRoom` (vtable +0x138, CALL at
/// 0x0069A7CF). For a creature that is [`shown_in_room`]: the client update makes it from the room's darkness
/// (`RefreshIsInParty` 0x006BD4D0, below 0.7), so a creature's effects stop their births in a room seen before or never seen,
/// and a stealthed creature's outside the party; a cut sets it on its own (`SuspendForCutscene` 0x0067C980: off for the party,
/// on for the rest, then on for each object the cut binds; `ResumeAfterCutscene` 0x0067CAD0 on for all). What is alive goes
/// on ageing. A placeable's is its flag (+0x23C) as its update makes it from its rooms' state (`CCPlaceable::AIUpdate`
/// 0x0074D8C0 through slot +0x134, 0x0074BDC0, [`crate::world::objects::placeables::placeable_ai_update`]): its effects emit in a room in view or seen
/// before. Not ported: any other object's flag, which the world does not keep, so the effects of one emit always.
pub fn holder_emits(world: &crate::world::World, holder: Option<u32>) -> bool {
    match holder.and_then(|h| world.get(h).map(|o| (h, o))) {
        Some((h, o)) if o.kind == ObjectType::Creature => shown_in_room(world, h),
        Some((_, o)) if o.kind == ObjectType::Placeable => o.shown_in_room,
        _ => true,
    }
}

/// `CCCreature::SetShownInRoom` (0x006A0EA0, vtable +0x134): the flag (+0x23C) is written when it changes
/// (`CCObject::SetShownInRoom` 0x0069B640, which applies it to the effect visuals' emit bit, `ApplyShownInRoomFlag` 0x0069A7A0),
/// and a creature turned on stores the throttle's wake-up value (+0xD00, 0x00AE2E00 = -1.0). Answers whether it was turned on, for
/// the host to wake the throttle ([`crate::game::creature_throttle::UpdateThrottle::wake`]).
///
/// The same slot of a placeable is `CCPlaceable::SetShownInRoom` (0x0074BDC0): the byte is written (0x0074BDC4) and applied
/// (`ApplyShownInRoomFlag`, CALL at 0x0074BDCA) with no test of the old value, which ends as the guarded write does, the apply
/// only setting or clearing flags; it stores no wake-up value, so nothing but a creature answers turned on (the other kinds'
/// slot is `CCObject::SetShownInRoom` itself, which stores none either). The apply of a placeable's byte is read where it is
/// drawn and emits ([`shown_in_its_room`], [`holder_emits`]). Its update makes that byte again every frame from the placeable's
/// rooms (`CCPlaceable::AIUpdate` 0x0074D8C0, its calls of this slot at 0x0074D9F7 and 0x0074DA10,
/// [`crate::world::objects::placeables::placeable_ai_update`]), over what a cut wrote.
pub fn set_shown_in_room(world: &mut crate::world::World, creature: u32, shown: bool) -> bool {
    match world.get_mut(creature) {
        Some(o) if o.shown_in_room != shown => {
            o.shown_in_room = shown;
            shown && o.kind == ObjectType::Creature
        }
        _ => false,
    }
}

/// The client update's own call of it (`CCCreature::RefreshIsInParty` 0x006BD4D0, 0x006BD591-0x006BD5D0, after the corpse decay):
/// a creature whose +0x23D is set has the flag made again, on when it has a room (+0x41C, `CCObject::SetRoom` 0x00695D10) whose
/// darkness (`CRoom::GetDarknessLevel` 0x005D33E0, the room's vtable +0x6C) is below 0.7 (0x00B58750,
/// [`world::rooms::DARK_SEEN_BEFORE`]): a room in view, or one fading in. A room seen before is dimmed to exactly 0.7 and so is not,
/// and one never seen is at 1.0: what stands in them is not shown. `darkness` is the room's now, none for a creature with no room.
/// Answers whether it was turned on (see [`set_shown_in_room`]).
pub fn refresh_shown_in_room(world: &mut crate::world::World, creature: u32, darkness: Option<f32>) -> bool {
    if !world.get(creature).is_some_and(|o| o.shown_automatic) {
        return false;
    }
    set_shown_in_room(
        world,
        creature,
        darkness.is_some_and(|d| d < crate::world::rooms::DARK_SEEN_BEFORE),
    )
}

/// `CCArea::SuspendForCutscene` (0x0067C980, `CutscenePlayer::Update` 0x007E3F76 with 1, once the cut's actors are bound), the
/// part over the area's object list (+0x694, [`crate::world::World`]'s objects of `area`): a party member's flag is turned off
/// (slot 0x134, [`set_shown_in_room`]) and its +0x23D cleared, so the creature update stops making it from its room; every other
/// object takes `emit` (the cut player passes 1). The rooms, the area's update and +0x608 are the host's (world/rooms.rs).
/// The objects turned on are filed in `World::shown_on`, for the host to wake their throttles.
pub fn suspend_for_cutscene(world: &mut crate::world::World, area: u32, emit: bool) {
    for id in world.ids() {
        if !world.get(id).is_some_and(|o| o.kind.is_object() && o.area == area) {
            continue;
        }
        let party = crate::game::party::membership::in_party(world, id);
        if set_shown_in_room(world, id, if party { false } else { emit }) {
            world.shown_on.push(id);
        }
        if party && let Some(o) = world.get_mut(id) {
            o.shown_automatic = false;
        }
    }
}

/// `CCArea::ResumeAfterCutscene` (0x0067CAD0, `CutscenePlayer` teardown 0x007E1784), the part over the area's object list: every
/// object is shown and takes its automatic showing back (+0x23D set), so the creature update makes the flag from its room again.
/// The objects turned on are filed as [`suspend_for_cutscene`] files them.
pub fn resume_after_cutscene(world: &mut crate::world::World, area: u32) {
    for id in world.ids() {
        if !world.get(id).is_some_and(|o| o.kind.is_object() && o.area == area) {
            continue;
        }
        if set_shown_in_room(world, id, true) {
            world.shown_on.push(id);
        }
        if let Some(o) = world.get_mut(id) {
            o.shown_automatic = true;
        }
    }
}

/// `CCCreature::IsWithinCameraRange` (0x006A3E80): the object's own test (`CCObject::IsWithinCameraRange`, the camera's, which the
/// host answers as `object_in_range`), then the client's party (`GetParty` 0x006A2CC0 answering 0 returns false, the JZ at
/// 0x006A3E99; a world whose party object is gone), and the party's sight, here the byte +0xB80
/// ([`crate::game::combat::CreatureData::seen_by_party`]).
pub fn within_camera_range(world: &crate::world::World, creature: u32, object_in_range: bool) -> bool {
    object_in_range
        && world.get(world.party()).is_some()
        && world.get(creature).is_some_and(|o| o.creature.seen_by_party)
}

/// Part of `CCCreature::ShouldShowInteractiveEffect`: `CCCreature::ShouldShowInteractiveEffect` (0x006BA840): a dead creature (slot 0x1D0 answers 1) that is interactive (+0x42C) and has
/// something to loot (`HasLootableItems` 0x006A90D0, [`crate::game::combat::body_bag`]) shows the interactive sparkle.
pub fn creature_should_show_interactive_effect(world: &crate::world::World, creature: u32) -> bool {
    let Some(o) = world.get(creature).filter(|o| o.kind == ObjectType::Creature) else {
        return false;
    };
    world.creature_dead(creature)
        && o.state.get("interactive").copied().unwrap_or(1) != 0
        && crate::game::combat::body_bag::has_loot(world, o)
}

/// `CCCreature::HasParalyzeEffect` (0x006B9050): an effect of type 8 (EFFECT_TYPE_PARALYZE) held; the portrait's paralysis mark,
/// kept by `RefreshPoolMemberState` (0x006BBCB0) for a member of the pool.
pub fn has_paralyze_effect(world: &crate::world::World, creature: u32) -> bool {
    holds_effect_of_type(world, creature, 8)
}

/// `CCCreature::HasPoisonEffect` (0x006B90E0): an effect of type 0x401 (1025) held; the portrait's poison mark.
pub fn has_poison_effect(world: &crate::world::World, creature: u32) -> bool {
    holds_effect_of_type(world, creature, 0x401)
}

fn holds_effect_of_type(world: &crate::world::World, creature: u32, kind: i32) -> bool {
    world
        .get(creature)
        .is_some_and(|o| o.effects.valid().any(|e| e.kind == kind))
}

/// `CCCreature::CanBleed` (0x006A3A30): apr_base's `BCanBleed` of the appearance (hash 0x423AD260, 1 where the cell is not read);
/// the decapitation's blood (`OnAnimEventDecapitateVFX` 0x006A5C10) and the second caller 0x006A6327 ask it.
pub fn can_bleed(data: &dyn crate::world::game::Data, appearance: i32) -> bool {
    data.m2da_int(crate::TABLE_APPEARANCE, "BCanBleed", appearance, "")
        .unwrap_or(1)
        != 0
}

/// `CCCreature::GetAppearanceHasTurnAttacks` (0x006A8AA0): apr_base's `HasTurnAttacks` (hash 0xB0EAC96B), which `AttackPrepare`
/// (0x007A6150, at 0x007A62C4) tests before it turns a creature toward a target well off its facing.
/// Its caller is `combat::attack::turn_attack_wanted`.
pub fn appearance_has_turn_attacks(data: &dyn crate::world::game::Data, appearance: i32) -> bool {
    data.m2da_int(crate::TABLE_APPEARANCE, "HasTurnAttacks", appearance, "")
        .unwrap_or(0)
        != 0
}

#[cfg(test)]
mod tests {
    use crate::game::combat::tests::call;
    use crate::math::Vec3;
    use crate::scripting::commands::names::GET_ITEM_IN_EQUIP_SLOT;
    use crate::scripting::commands::names::{
        ENGINE_SET_IMMORTAL,
        ENGINE_SET_MODAL_ABILITY_GUI,
        GET_ACTIVE_WEAPON_SET,
        GET_CLASS_RANK,
        GET_CREATURE_CAN_BE_TRACKED,
        GET_CREATURE_RACIAL_TYPE,
        GET_CREATURE_RANK,
        GET_GROUP_ID,
        GET_NEAREST_OBJECT,
        GET_NEAREST_OBJECT_BY_GROUP,
        GET_NEAREST_OBJECT_BY_HOSTILITY,
        GET_NEAREST_OBJECT_BY_TAG,
        GET_OBJECT_INTERACTIVE,
        GET_TEAM,
        GET_TEAM_ID,
        IS_IMMORTAL,
        IS_MODAL_ABILITY_ACTIVE,
        IS_PLOT,
        RESET_REACTION,
        SET_CAN_CHANGE_EQUIPMENT,
        SET_CLASS_RANK,
        SET_CREATURE_CAN_BE_TRACKED,
        SET_CREATURE_IS_STATUE,
        SET_CREATURE_PROPERTY,
        SET_CREATURE_RACIAL_TYPE,
        SET_CREATURE_RANK,
        SET_GROUP_ID,
        SET_OBJECT_ALWAYS_VISIBLE,
        SET_OBJECT_INTERACTIVE,
        SET_PLOT,
        // SetTeamID's command id: `InitializeCommands` (0x00675210) registers its handler 0x0065BC30 with the PUSH at 0x00677B15, immediate at 0x00677B1A.
        SET_REACTION_OVERRIDE,
        SET_TEAM_ID,
        SWITCH_WEAPON_SET,
    };
    use crate::scripting::value::Value;
    use crate::scripting::value::Value::{Int as I, Object as O};
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// Runs `GetAILevel(object)` and answers the stack it leaves, or the script's failure.
    fn get_ai_level(world: &mut World, object: Value) -> Result<Vec<Value>, crate::scripting::machine::Error> {
        use crate::scripting::machine::{Machine, Op, Script};
        let script = std::sync::Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(object),
                Op::Action {
                    command: crate::scripting::commands::names::GET_AI_LEVEL,
                    args: 1,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine.run(&script, &mut crate::scripting::commands::Functions::new(world))?;
        Ok(machine.stack().to_vec())
    }

    /// GetAILevel 0x00659DE0: a creature pushes the level its CCObject holds at +0x2B0 (0x00659E14), as stored.
    #[test]
    fn get_ai_level_0x00659de0_a_creature_answers_its_held_level() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        for level in [0, 2, 4] {
            crate::ai::ai_level::ccobject_set_ai_level(&mut w, c, level);
            assert_eq!(get_ai_level(&mut w, O(c)).unwrap(), [I(level)], "{level}");
        }
    }

    /// A creature no level was ever stored on holds the constructor's -1.
    #[test]
    fn get_ai_level_0x00659de0_a_creature_with_no_level_answers_minus_1() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        assert_eq!(get_ai_level(&mut w, O(c)).unwrap(), [I(-1)]);
    }

    /// A placeable, a trigger and an area of effect hold 0 from their making (`AIMaster::SetAILevel(this, 0)` in their
    /// constructors) and answer it, then any level stored on them.
    #[test]
    fn get_ai_level_0x00659de0_a_placeable_trigger_or_aoe_answers_its_level() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        for kind in [ObjectType::Placeable, ObjectType::Trigger, ObjectType::AreaOfEffect] {
            let o = w.add(kind, "o", "o", area, Vec3::ZERO);
            assert_eq!(get_ai_level(&mut w, O(o)).unwrap(), [I(0)], "{kind:?}");
            crate::ai::ai_level::ccobject_set_ai_level(&mut w, o, 3);
            assert_eq!(get_ai_level(&mut w, O(o)).unwrap(), [I(3)], "{kind:?}");
        }
    }

    /// An area, the module and the party are not answered by `GetObjectById` (0x005D5BE0): -1 (`OR ESI,-1` at 0x00659E08,
    /// `JZ` at 0x00659E12), whatever level is stored on them.
    #[test]
    fn get_ai_level_0x00659de0_an_area_the_module_or_the_party_answers_minus_1() {
        let mut w = World::default();
        let module = w.module();
        let area = w.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
        let party = w.party();
        for o in [area, module, party] {
            crate::ai::ai_level::ccobject_set_ai_level(&mut w, o, 2);
            assert_eq!(get_ai_level(&mut w, O(o)).unwrap(), [I(-1)], "{o:x}");
        }
    }

    /// An id not there pushes -1: OBJECT_INVALID, an id never made, a destroyed object.
    #[test]
    fn get_ai_level_0x00659de0_an_id_not_there_answers_minus_1() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        crate::ai::ai_level::ccobject_set_ai_level(&mut w, c, 2);
        assert_eq!(
            get_ai_level(&mut w, O(crate::scripting::value::OBJECT_INVALID)).unwrap(),
            [I(-1)]
        );
        assert_eq!(get_ai_level(&mut w, O(c + 1000)).unwrap(), [I(-1)]);
        w.destroy(c);
        assert_eq!(get_ai_level(&mut w, O(c)).unwrap(), [I(-1)]);
    }

    /// A value that is not an object fails StackPopObject and the script (-639, 0x00659DF4).
    #[test]
    fn get_ai_level_0x00659de0_a_non_object_fails_the_script() {
        let mut w = World::default();
        assert!(get_ai_level(&mut w, I(2)).is_err());
        assert!(get_ai_level(&mut w, Value::Float(2.0)).is_err());
    }

    /// A creature in a new world, for `SetWeaponSetRecord`'s tests: its record and style after `record` is set.
    fn record_and_style(record: i32) -> (Option<i32>, i32) {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let o = w.get_mut(c).unwrap();
        super::set_weapon_set_record(o, record);
        (o.state.get(super::WEAPON_RECORD).copied(), super::weapon_style(o))
    }

    /// `SetWeaponSetRecord` (0x007C3600): the record's id is kept as the creature's weapon-set record (+0x1C, 0x007C3611),
    /// each of OW 0, WS 1, TW 2, DW 3 and the none record -1, and a later record replaces it.
    #[test]
    fn set_weapon_set_record_0x007c3600_keeps_the_records_id() {
        for record in [0, 1, 2, 3, -1] {
            assert_eq!(record_and_style(record).0, Some(record), "{record}");
        }
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let o = w.get_mut(c).unwrap();
        super::set_weapon_set_record(o, 2);
        super::set_weapon_set_record(o, -1);
        assert_eq!(o.state.get(super::WEAPON_RECORD), Some(&-1));
        assert_eq!(super::weapon_style(o), 0);
    }

    /// `SetWeaponSetRecord` (0x007C3600): an OW (0) or WS (1) record sets the weapon style to 1 (the compares at 0x007C3628
    /// and 0x007C3630 to 0x007C3666).
    #[test]
    fn set_weapon_set_record_0x007c3600_ow_and_ws_are_style_1() {
        assert_eq!(record_and_style(0).1, 1);
        assert_eq!(record_and_style(1).1, 1);
    }

    /// `SetWeaponSetRecord` (0x007C3600): a DW record (3) sets the weapon style to 2 (0x007C3638, 0x007C3641).
    #[test]
    fn set_weapon_set_record_0x007c3600_dw_is_style_2() {
        assert_eq!(record_and_style(3).1, 2);
    }

    /// `SetWeaponSetRecord` (0x007C3600): a TW record (2) sets the weapon style to 3 (`(0 - 1) & 3`, 0x007C364E..0x007C365E).
    #[test]
    fn set_weapon_set_record_0x007c3600_tw_is_style_3() {
        assert_eq!(record_and_style(2).1, 3);
    }

    /// `SetWeaponSetRecord` (0x007C3600): any other record, the none record -1 among them, sets the weapon style to 0
    /// (`(1 - 1) & 3`, 0x007C364E..0x007C365E).
    #[test]
    fn set_weapon_set_record_0x007c3600_any_other_record_is_style_0() {
        for record in [-1, 4, 7, 100] {
            assert_eq!(record_and_style(record).1, 0, "{record}");
        }
    }

    /// apr_base's `HasTurnAttacks` by row: row 10 set (1), row 11 set to another non-zero value (2), row 12 cleared (0), any
    /// other row without the cell.
    struct TurnRows;

    impl crate::world::game::Data for TurnRows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            if table != crate::TABLE_APPEARANCE || column != "HasTurnAttacks" {
                return None;
            }
            match row {
                10 => Some(1),
                11 => Some(2),
                12 => Some(0),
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

    /// abi_base (table 1) and guitypes (table 111) for `AddAbility`: 10 a talent and 11 a spell, both of GUIType 5, whose
    /// BlendTree is "tree_a", 11 named by string 777 with the icon "ico_11"; 12 of AbilityType 0; 13 an item's ability
    /// (type 4); 14 a talent of GUIType [`super::GUI_TYPE_HIDDEN`]; 100051 to 100054 the Survival ranks, skills. Any other ability
    /// has no row.
    struct AddRows;

    impl crate::world::game::Data for AddRows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            if table != 1 {
                return None;
            }
            match (row, column) {
                (10, "AbilityType") => Some(1),
                (11, "AbilityType") => Some(2),
                (12, "AbilityType") => Some(0),
                (13, "AbilityType") => Some(crate::game::combat::abilities::ITEM),
                (14, "AbilityType") => Some(1),
                (100_051..=100_054, "AbilityType") => Some(3),
                (10 | 11, "GUIType") => Some(5),
                (14, "GUIType") => Some(super::GUI_TYPE_HIDDEN),
                (11, "NameStrRef") => Some(777),
                _ => None,
            }
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            match (table, column, row) {
                (111, "BlendTree", 5) => Some("tree_a".to_owned()),
                (1, "Icon", 11) => Some("ico_11".to_owned()),
                _ => None,
            }
        }
    }

    /// The script's AddAbility (253, the native 0x00669AB0 calling `AddAbility` 0x0071EAC0 at 0x00669BCB) of `ability` on
    /// `o`, no banner asked, with [`AddRows`].
    fn add(w: &mut World, o: u32, ability: i32) {
        use crate::scripting::machine::{Machine, Op, Script};
        let ops = vec![
            Op::Const(I(0)),
            Op::Const(I(ability)),
            Op::Const(O(o)),
            Op::Action {
                command: crate::scripting::commands::names::ADD_ABILITY,
                args: 3,
            },
            Op::Retn,
        ];
        let script = std::sync::Arc::new(Script::assemble("t", ops));
        let mut f = crate::scripting::commands::Functions::new(w);
        f.data = Some(&AddRows);
        Machine::default().run(&script, &mut f).unwrap();
    }

    /// One of the abilities' script commands (HasAbility 252, AddAbility 253, RemoveAbility 254: the native 0x00669AB0)
    /// run with `args` and [`AddRows`]; what it left on the stack, or its failure.
    fn ability_command(w: &mut World, command: u16, args: &[Value]) -> Result<Vec<Value>, String> {
        use crate::scripting::machine::{Machine, Op, Script};
        let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command,
            args: args.len() as u8,
        });
        ops.push(Op::Retn);
        let script = std::sync::Arc::new(Script::assemble("t", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let mut f = crate::scripting::commands::Functions::new(w);
        f.data = Some(&AddRows);
        machine.run(&script, &mut f).map_err(|e| format!("{e:?}"))?;
        Ok(machine.stack().to_vec())
    }

    /// HasAbility (252) of `ability` on `o`, the one int it pushes.
    fn has(w: &mut World, o: u32, ability: i32) -> Vec<Value> {
        ability_command(w, crate::scripting::commands::names::HAS_ABILITY, &[O(o), I(ability)]).unwrap()
    }

    /// `ability` put straight in `o`'s list, past every command's gate.
    fn give(w: &mut World, o: u32, ability: i32) {
        w.get_mut(o).unwrap().abilities.add_ability(ability);
    }

    /// HasAbility (0x00669C21..0x00669C4F): one int pushed, 1 for an ability the creature holds (`HasAbility` 0x0071BEC0),
    /// 0 for one it does not.
    #[test]
    fn has_add_or_remove_ability_0x00669ab0_has_ability_pushes_one_int() {
        let mut w = World::default();
        let c = stranger(&mut w);
        add(&mut w, c, 10);
        assert_eq!(has(&mut w, c, 10), [I(1)]);
        assert_eq!(has(&mut w, c, 11), [I(0)]);
    }

    /// HasAbility pushes 0 for an ability not above 0 (`JLE` at 0x00669B57), though the creature's list holds it.
    #[test]
    fn has_add_or_remove_ability_0x00669ab0_has_ability_is_0_for_an_ability_not_above_0() {
        let mut w = World::default();
        let c = stranger(&mut w);
        for ability in [0, -5] {
            give(&mut w, c, ability);
            assert_eq!(has(&mut w, c, ability), [I(0)], "{ability}");
        }
    }

    /// HasAbility pushes 0 for an object no creature (`GetCreatureById` 0x005D58C0 null, `JZ` at 0x00669B5F), whatever
    /// its list holds, and for an id naming nothing.
    #[test]
    fn has_add_or_remove_ability_0x00669ab0_has_ability_is_0_for_no_creature() {
        let mut w = World::default();
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        give(&mut w, p, 10);
        assert_eq!(has(&mut w, p, 10), [I(0)]);
        assert_eq!(has(&mut w, crate::scripting::value::OBJECT_INVALID, 10), [I(0)]);
    }

    /// HasAbility pushes 0 for an ability with no abi_base row (`CRules::GetInt` failing, `JZ` at 0x00669B67), though the
    /// creature's list holds it.
    #[test]
    fn has_add_or_remove_ability_0x00669ab0_has_ability_is_0_without_a_row() {
        let mut w = World::default();
        let c = stranger(&mut w);
        give(&mut w, c, 99);
        assert_eq!(has(&mut w, c, 99), [I(0)]);
    }

    /// AddAbility (`AddAbility` 0x0071EAC0 at 0x00669BCB) gives a creature an ability with a row, not an item's: HasAbility
    /// answers 1 after, and a second add keeps one entry.
    #[test]
    fn has_add_or_remove_ability_0x00669ab0_add_ability_gives_the_ability() {
        let mut w = World::default();
        let c = stranger(&mut w);
        assert_eq!(has(&mut w, c, 11), [I(0)]);
        add(&mut w, c, 11);
        add(&mut w, c, 11);
        assert_eq!(has(&mut w, c, 11), [I(1)]);
        assert_eq!(held(&w, c), [11]);
    }

    /// AddAbility refuses silently an ability not above 0, one with no row, an item's (type 4, `JZ` at 0x00669BB8) and any
    /// object no creature: nothing is added, no banner, the third argument set.
    #[test]
    fn has_add_or_remove_ability_0x00669ab0_add_ability_refuses_what_it_may_not_give() {
        let mut w = World::default();
        let hero = w.hero();
        for ability in [0, -3, 99, 13] {
            ability_command(
                &mut w,
                crate::scripting::commands::names::ADD_ABILITY,
                &[O(hero), I(ability), I(1)],
            )
            .unwrap();
            assert!(!held(&w, hero).contains(&ability), "{ability}");
        }
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        ability_command(
            &mut w,
            crate::scripting::commands::names::ADD_ABILITY,
            &[O(p), I(10), I(1)],
        )
        .unwrap();
        assert!(held(&w, p).is_empty());
        assert!(crate::gui::interface_queues::take_alert_requests(&mut w).is_empty());
    }

    /// AddAbility raises `AddUberAbilityAlert(creature, type, ability)` (0x006291C0 at 0x00669C12) only with its third
    /// argument set (0x00669BD0) and the creature in the party's pool (`IsInPartyPool` 0x006316F0 at 0x00669BE9), after the
    /// add, an ability already held raising it again.
    #[test]
    fn has_add_or_remove_ability_0x00669ab0_add_ability_banners_a_pool_member_when_asked() {
        use crate::gui::AlertRequest::UberAbility;
        let mut w = World::default();
        let hero = w.hero();
        add(&mut w, hero, 10);
        assert!(
            crate::gui::interface_queues::take_alert_requests(&mut w).is_empty(),
            "no banner without the flag"
        );
        let s = stranger(&mut w);
        ability_command(
            &mut w,
            crate::scripting::commands::names::ADD_ABILITY,
            &[O(s), I(11), I(1)],
        )
        .unwrap();
        assert!(
            crate::gui::interface_queues::take_alert_requests(&mut w).is_empty(),
            "none outside the pool"
        );
        assert!(held(&w, s).contains(&11), "given all the same");
        for _ in 0..2 {
            ability_command(
                &mut w,
                crate::scripting::commands::names::ADD_ABILITY,
                &[O(hero), I(11), I(1)],
            )
            .unwrap();
            let banners = crate::gui::interface_queues::take_alert_requests(&mut w);
            assert!(
                matches!(banners[..], [UberAbility { creature, ability: 11, kind: 2, .. }] if creature == hero),
                "{banners:?}"
            );
        }
    }

    /// `Notifications::AddUberAbilityAlert` 0x006291C0: no banner for an ability whose GUI record's GUIType is 12 (the JZ
    /// at 0x0062921D) or that has no record (0x00629209), the ability given all the same.
    #[test]
    fn add_uber_ability_alert_0x006291c0_none_for_a_hidden_or_missing_record() {
        let mut w = World::default();
        let hero = w.hero();
        ability_command(
            &mut w,
            crate::scripting::commands::names::ADD_ABILITY,
            &[O(hero), I(14), I(1)],
        )
        .unwrap();
        assert!(held(&w, hero).contains(&14));
        assert!(crate::gui::interface_queues::take_alert_requests(&mut w).is_empty());
        ability_command(
            &mut w,
            crate::scripting::commands::names::ADD_ABILITY,
            &[O(hero), I(99), I(1)],
        )
        .unwrap();
        assert!(crate::gui::interface_queues::take_alert_requests(&mut w).is_empty());
    }

    /// `Notifications::AddUberAbilityAlert` 0x006291C0: a shown ability's banner carries the creature, the ability, the
    /// record's name string (+0x1C8) and icon (+0xD0), and its AbilityType (+0x68) for the small alert after it.
    #[test]
    fn add_uber_ability_alert_0x006291c0_takes_the_records_name_and_icon() {
        use crate::gui::AlertRequest::UberAbility;
        let mut w = World::default();
        let hero = w.hero();
        ability_command(
            &mut w,
            crate::scripting::commands::names::ADD_ABILITY,
            &[O(hero), I(11), I(1)],
        )
        .unwrap();
        let banners = crate::gui::interface_queues::take_alert_requests(&mut w);
        assert_eq!(
            banners,
            [UberAbility {
                creature: hero,
                ability: 11,
                kind: 2,
                name: 777,
                icon: "ico_11".to_owned(),
                ability_type: 2,
            }]
        );
    }

    /// RemoveAbility (`RemoveAbility` 0x0071EF00 at 0x00669BA2, mode 3) takes a held ability away, HasAbility answering 0
    /// after; an item's (type 4, 0x00669B8D), one with no row, one not above 0 and a non-creature's stay.
    #[test]
    fn has_add_or_remove_ability_0x00669ab0_remove_ability_takes_only_what_it_may() {
        let mut w = World::default();
        let c = stranger(&mut w);
        add(&mut w, c, 10);
        remove(&mut w, c, 10);
        assert_eq!(has(&mut w, c, 10), [I(0)]);
        for ability in [13, 99, 0, -2] {
            give(&mut w, c, ability);
            remove(&mut w, c, ability);
            assert!(held(&w, c).contains(&ability), "{ability}");
        }
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        give(&mut w, p, 10);
        remove(&mut w, p, 10);
        assert_eq!(held(&w, p), [10]);
    }

    /// A failed pop of the object (0x00669ACD), the ability (0x00669AF4) or AddAbility's third int (0x00669B17) fails
    /// the command (0xFFFFFD81, 0x00669ACF) and gives nothing.
    #[test]
    fn has_add_or_remove_ability_0x00669ab0_a_failed_pop_fails_and_changes_nothing() {
        let mut w = World::default();
        let c = stranger(&mut w);
        for args in [
            [I(1), I(10), I(0)],
            [O(c), Value::Float(10.0), I(0)],
            [O(c), I(10), Value::Float(0.0)],
        ] {
            assert!(ability_command(&mut w, crate::scripting::commands::names::ADD_ABILITY, &args).is_err());
            assert!(held(&w, c).is_empty());
        }
        assert!(
            ability_command(
                &mut w,
                crate::scripting::commands::names::HAS_ABILITY,
                &[O(c), Value::Float(10.0)]
            )
            .is_err()
        );
    }

    /// AddAbility and RemoveAbility push nothing (0x00669BA7 returns without `StackPushInteger`).
    #[test]
    fn has_add_or_remove_ability_0x00669ab0_add_and_remove_push_nothing() {
        let mut w = World::default();
        let c = stranger(&mut w);
        let added = ability_command(
            &mut w,
            crate::scripting::commands::names::ADD_ABILITY,
            &[O(c), I(10), I(0)],
        )
        .unwrap();
        assert!(added.is_empty(), "{added:?}");
        let removed = ability_command(
            &mut w,
            crate::scripting::commands::names::REMOVE_ABILITY,
            &[O(c), I(10)],
        )
        .unwrap();
        assert!(removed.is_empty(), "{removed:?}");
        assert!(held(&w, c).is_empty());
    }

    /// A creature outside the party, in the hero's area.
    fn stranger(w: &mut World) -> u32 {
        w.add(ObjectType::Creature, "s", "s", w.module(), Vec3::ZERO)
    }

    fn held(w: &World, o: u32) -> Vec<i32> {
        w.get(o).unwrap().abilities.iter().copied().collect()
    }

    /// GetDistanceBetween (command 37, handler 0x00655A50) of `a` and `b`, as the one float it pushes.
    fn distance_between(w: &mut World, a: u32, b: u32) -> f32 {
        match call(
            w,
            a,
            crate::scripting::commands::names::GET_DISTANCE_BETWEEN,
            &[O(a), O(b)],
        )[..]
        {
            [Value::Float(d)] => d,
            ref other => panic!("pushed {other:?}"),
        }
    }

    /// A world with an area holding two creatures at `at_a` and `at_b`.
    fn pair(at_a: Vec3, at_b: Vec3) -> (World, u32, u32, u32) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let a = w.add(ObjectType::Creature, "c1", "c1", area, at_a);
        let b = w.add(ObjectType::Creature, "c2", "c2", area, at_b);
        (w, area, a, b)
    }

    /// 0x00655B18..0x00655B38: two objects found give the magnitude of the difference of their positions (+0x120), in
    /// three dimensions, z counted.
    #[test]
    fn get_distance_between_0x00655a50_is_the_3d_distance_of_two_objects() {
        let (mut w, _, a, b) = pair(Vec3::new(1.0, 2.0, 3.0), Vec3::new(4.0, 6.0, 15.0));
        assert_eq!(distance_between(&mut w, a, b), 13.0);
        let (mut w, _, a, b) = pair(Vec3::new(1.0, 1.0, 0.0), Vec3::new(1.0, 1.0, 0.0));
        assert_eq!(distance_between(&mut w, a, b), 0.0, "one place: 0, not -1");
        assert_eq!(distance_between(&mut w, a, a), 0.0, "an object and itself");
    }

    /// The handler has no area test: an object in another area gives the plain distance between the coordinates.
    #[test]
    fn get_distance_between_0x00655a50_ignores_the_areas() {
        let (mut w, _, a, _) = pair(Vec3::ZERO, Vec3::ZERO);
        let other = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let far = w.add(ObjectType::Placeable, "p", "p", other, Vec3::new(3.0, 4.0, 0.0));
        assert_eq!(distance_between(&mut w, a, far), 5.0);
    }

    /// Only the squares of the difference count (`Magnitude` 0x00451990): either order gives the same distance.
    #[test]
    fn get_distance_between_0x00655a50_is_the_same_either_way_round() {
        let (mut w, _, a, b) = pair(Vec3::new(-2.5, 7.0, 1.0), Vec3::new(3.0, -1.0, 4.5));
        let ab = distance_between(&mut w, a, b);
        assert_eq!(ab, distance_between(&mut w, b, a));
        assert!(ab > 0.0);
    }

    /// 0x00655AC0/0x00655AD1: an id `GetGameObjectById` finds nothing for, first or second (the invalid id or one never
    /// made), leaves the -1 the handler started with (0x00655A59).
    #[test]
    fn get_distance_between_0x00655a50_is_minus_1_for_an_id_naming_nothing() {
        let (mut w, _, a, b) = pair(Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0));
        let gone = b + 100;
        for (x, y) in [
            (a, gone),
            (gone, a),
            (a, crate::scripting::value::OBJECT_INVALID),
            (crate::scripting::value::OBJECT_INVALID, a),
        ] {
            assert_eq!(distance_between(&mut w, x, y), -1.0, "{x} {y}");
        }
    }

    /// Slot +0x18 (0x00655AC9, 0x00655ADA, the step `GetObjectById` 0x005D5BE0 takes) answers no object for the module, an
    /// area or the party: either one, first or second, gives -1 though it exists.
    #[test]
    fn get_distance_between_0x00655a50_is_minus_1_for_the_module_an_area_or_the_party() {
        let (mut w, area, a, _) = pair(Vec3::ZERO, Vec3::ZERO);
        let party = w.add(ObjectType::Party, "party", "party", w.module(), Vec3::ZERO);
        for none in [w.module(), area, party] {
            assert_eq!(distance_between(&mut w, a, none), -1.0, "second {none}");
            assert_eq!(distance_between(&mut w, none, a), -1.0, "first {none}");
        }
    }

    /// The trees `o` asked applied or removed, in order.
    fn tree_orders(w: &World, o: u32) -> Vec<crate::world::properties::TreeOrder> {
        w.get(o).unwrap().creature.tree_orders.clone()
    }

    fn survival_rank(w: &World) -> i32 {
        crate::game::combat::perception::survival(w).rank
    }

    /// `AddAbility` 0x0071EB07: `GetAbilityType` (0x00719990) answering 0 returns at once: a type-0 ability is not held
    /// afterwards and asks no tree.
    #[test]
    fn add_ability_0x0071eac0_does_not_add_a_type_0_ability() {
        let mut w = World::default();
        let c = stranger(&mut w);
        add(&mut w, c, 12);
        assert!(held(&w, c).is_empty());
        assert!(tree_orders(&w, c).is_empty());
    }

    /// `AddAbility` 0x0071EB52 (`FindOrAppend` 0x0076B540): an ability not held is appended, after those already held.
    #[test]
    fn add_ability_0x0071eac0_appends_a_new_ability_after_those_held() {
        let mut w = World::default();
        let c = stranger(&mut w);
        add(&mut w, c, 11);
        add(&mut w, c, 10);
        assert_eq!(held(&w, c), [11, 10]);
    }

    /// `AddAbility` 0x0071EB1C: an ability already held (`HasAbility` 0x0071BEC0) is not added again: the list keeps its
    /// length and order.
    #[test]
    fn add_ability_0x0071eac0_does_not_add_a_held_ability_again() {
        let mut w = World::default();
        let c = stranger(&mut w);
        add(&mut w, c, 10);
        add(&mut w, c, 11);
        add(&mut w, c, 10);
        assert_eq!(held(&w, c), [10, 11]);
    }

    /// `AddAbility` 0x0071EB21, 0x0071EB2E: an ability already held, not an item's, returns before everything: no tree
    /// asked again and the party's tracking not worked out again (a rank given behind its back stays unseen).
    #[test]
    fn add_ability_0x0071eac0_a_held_ability_changes_nothing() {
        let mut w = World::default();
        let hero = w.hero();
        add(&mut w, hero, 10);
        let orders = tree_orders(&w, hero);
        add(&mut w, hero, 10);
        assert_eq!(tree_orders(&w, hero), orders);
        assert_eq!(held(&w, hero).iter().filter(|a| **a == 10).count(), 1);
        w.get_mut(hero).unwrap().abilities.add_ability(100_051);
        add(&mut w, hero, 10);
        assert_eq!(survival_rank(&w), 0, "the tracking was not worked out again");
    }

    /// `AddAbility` 0x0071EB71-0x0071EB7F: a new ability on a creature in the party (`CCParty::IsInParty` 0x00631830) works
    /// the party's tracking out again: a Survival rank given to the hero is tracked at once.
    #[test]
    fn add_ability_0x0071eac0_a_party_members_new_ability_works_the_tracking_out_again() {
        let mut w = World::default();
        let hero = w.hero();
        add(&mut w, hero, 100_052);
        assert_eq!(survival_rank(&w), 2);
    }

    /// `AddAbility` 0x0071EB73: a new ability on a creature not in the party skips `CCParty::UpdateSurvival`: a rank the
    /// hero was given behind the tracking's back stays unseen until a party member's add works it out.
    #[test]
    fn add_ability_0x0071eac0_a_new_ability_outside_the_party_leaves_the_tracking() {
        let mut w = World::default();
        let hero = w.hero();
        w.get_mut(hero).unwrap().abilities.add_ability(100_051);
        let s = stranger(&mut w);
        add(&mut w, s, 10);
        assert!(held(&w, s).contains(&10));
        assert_eq!(survival_rank(&w), 0, "not worked out for a stranger's add");
        add(&mut w, hero, 11);
        assert_eq!(survival_rank(&w), 1);
    }

    /// `AddAbility` 0x0071EBCB-0x0071EBFE: a new ability's tree (abi_base GUIType -> guitypes BlendTree) is applied, kind 0,
    /// for the first ability wanting it, and counted.
    #[test]
    fn add_ability_0x0071eac0_applies_a_new_abilitys_tree_for_the_first_that_wants_it() {
        use crate::world::properties::TreeOrder;
        let mut w = World::default();
        let c = stranger(&mut w);
        add(&mut w, c, 10);
        assert_eq!(
            tree_orders(&w, c),
            [TreeOrder::Apply {
                kind: 0,
                name: "tree_a".to_owned()
            }]
        );
        assert_eq!(w.get(c).unwrap().creature.tree_counts.get("tree_a"), Some(&1));
    }

    /// `AddAbility` 0x0071EBDF: a second ability wanting a tree already counted raises the count only; the tree is not
    /// applied again.
    #[test]
    fn add_ability_0x0071eac0_a_second_ability_of_a_tree_only_counts_it() {
        let mut w = World::default();
        let c = stranger(&mut w);
        add(&mut w, c, 10);
        add(&mut w, c, 11);
        assert_eq!(tree_orders(&w, c).len(), 1);
        assert_eq!(w.get(c).unwrap().creature.tree_counts.get("tree_a"), Some(&2));
    }

    /// The script's RemoveAbility (254, the native 0x00669AB0 calling `RemoveAbility` 0x0071EF00 at 0x00669BA2, mode 3) of
    /// `ability` on `o`, with [`AddRows`].
    fn remove(w: &mut World, o: u32, ability: i32) {
        use crate::scripting::machine::{Machine, Op, Script};
        let ops = vec![
            Op::Const(I(ability)),
            Op::Const(O(o)),
            Op::Action {
                command: crate::scripting::commands::names::REMOVE_ABILITY,
                args: 2,
            },
            Op::Retn,
        ];
        let script = std::sync::Arc::new(Script::assemble("t", ops));
        let mut f = crate::scripting::commands::Functions::new(w);
        f.data = Some(&AddRows);
        Machine::default().run(&script, &mut f).unwrap();
    }

    /// A use of `ability` put at the back of `o`'s queue.
    fn queue_use(w: &mut World, o: u32, ability: i32) {
        w.add_command(
            o,
            crate::game::commands::CommandData {
                kind: crate::game::commands::USE_ABILITY,
                ints: vec![ability],
                ..crate::game::commands::CommandData::default()
            },
        );
    }

    /// The abilities of `o`'s queued uses, in order.
    fn queued_uses(w: &World, o: u32) -> Vec<i32> {
        w.get(o)
            .unwrap()
            .commands
            .iter()
            .filter(|c| c.kind == crate::game::commands::USE_ABILITY)
            .filter_map(|c| c.ints.first().copied())
            .collect()
    }

    /// `o` given party data, with `slots` ((bar, slot), ability) on its bars; the current bar's number.
    fn with_slots(w: &mut World, o: u32, slots: &[((i32, i32), i32)]) -> i32 {
        crate::gui::quickbar::ensure_party_data(w, o);
        let bar = w.interface.quickbars.get_mut(&o).unwrap();
        for &(at, ability) in slots {
            bar.slots.insert(at, crate::gui::quickbar::QuickSlot::ability(ability));
        }
        bar.current
    }

    /// The (bar, slot)s of `o`'s quickbars that hold `ability`, sorted.
    fn slots_of(w: &World, o: u32, ability: i32) -> Vec<(i32, i32)> {
        let mut at: Vec<(i32, i32)> = w.interface.quickbars[&o]
            .slots
            .iter()
            .filter(|(_, s)| s.ability == ability)
            .map(|(k, _)| *k)
            .collect();
        at.sort_unstable();
        at
    }

    /// `RemoveAbility` 0x0071EF5B: an ability the creature does not hold returns before everything: the held ones, the
    /// trees, the quickbar's slots and the queued uses are as they were.
    #[test]
    fn remove_ability_0x0071ef00_changes_nothing_for_an_ability_not_held() {
        let mut w = World::default();
        let c = stranger(&mut w);
        add(&mut w, c, 10);
        let current = with_slots(&mut w, c, &[((0, 1), 11)]);
        assert_eq!(current, 0);
        queue_use(&mut w, c, 11);
        let orders = tree_orders(&w, c);
        remove(&mut w, c, 11);
        assert_eq!(held(&w, c), [10]);
        assert_eq!(tree_orders(&w, c), orders);
        assert_eq!(slots_of(&w, c, 11), [(0, 1)]);
        assert_eq!(queued_uses(&w, c), [11]);
    }

    /// `RemoveAbility` 0x0071EFD5 (`VectorRemoveValue` 0x004E9640): a held ability leaves the list, the others keeping
    /// their order.
    #[test]
    fn remove_ability_0x0071ef00_takes_a_held_ability_out_keeping_the_others_order() {
        let mut w = World::default();
        let c = stranger(&mut w);
        for a in [10, 11, 100_051] {
            add(&mut w, c, a);
        }
        remove(&mut w, c, 11);
        assert_eq!(held(&w, c), [10, 100_051]);
    }

    /// `RemoveAbility` mode 3 (the script's): `PartyData::RemoveAbility` 0x0062CF60 runs `RemoveQuickslotsFor` 0x0062BFA0 for
    /// an ability not an item's: the current bar's slots of the ability are emptied; its slots on another bar and the
    /// current bar's slots of other abilities stay.
    #[test]
    fn remove_ability_0x0071ef00_empties_the_current_bars_slots_of_the_ability() {
        let mut w = World::default();
        let c = stranger(&mut w);
        add(&mut w, c, 10);
        add(&mut w, c, 11);
        let current = with_slots(&mut w, c, &[((0, 0), 10), ((0, 2), 10), ((0, 1), 11), ((3, 0), 10)]);
        assert_eq!(current, 0);
        remove(&mut w, c, 10);
        assert_eq!(slots_of(&w, c, 10), [(3, 0)], "another bar's slot stays");
        assert_eq!(slots_of(&w, c, 11), [(0, 1)]);
    }

    /// `RemoveAbility` 0x0071F12C (`RemoveQueuedAbilityCommands` 0x0071E0D0): the queued uses of a held ability go, the
    /// uses of other abilities stay in their order.
    #[test]
    fn remove_ability_0x0071ef00_drops_the_abilitys_queued_uses() {
        let mut w = World::default();
        let c = stranger(&mut w);
        add(&mut w, c, 10);
        add(&mut w, c, 11);
        for a in [10, 11, 10, 100_051] {
            queue_use(&mut w, c, a);
        }
        remove(&mut w, c, 10);
        assert_eq!(queued_uses(&w, c), [11, 100_051]);
    }

    /// `RemoveAbility`'s erase (0x0071EFD5) then `AddAbility`'s append (0x0076B540): an ability given back goes after the
    /// others, not to its old place.
    #[test]
    fn remove_ability_0x0071ef00_an_ability_given_back_goes_last() {
        let mut w = World::default();
        let c = stranger(&mut w);
        add(&mut w, c, 10);
        add(&mut w, c, 11);
        remove(&mut w, c, 10);
        add(&mut w, c, 10);
        assert_eq!(held(&w, c), [11, 10]);
    }

    /// `CCCreature::GetAppearanceHasTurnAttacks` 0x006A8AA0: an appearance row whose `HasTurnAttacks` is set answers true.
    #[test]
    fn get_appearance_has_turn_attacks_0x006a8aa0_a_set_flag_answers_true() {
        assert!(super::appearance_has_turn_attacks(&TurnRows, 10));
        assert!(super::appearance_has_turn_attacks(&TurnRows, 11));
    }

    /// A row whose `HasTurnAttacks` is 0, or that has no such cell, answers false.
    #[test]
    fn get_appearance_has_turn_attacks_0x006a8aa0_a_clear_or_missing_flag_answers_false() {
        assert!(!super::appearance_has_turn_attacks(&TurnRows, 12));
        assert!(!super::appearance_has_turn_attacks(&TurnRows, 99));
    }

    /// The row read is the creature's own appearance (`[+0x7B0]+0x58`, 0x006A8AA6): creatures of different appearances
    /// answer their own rows'.
    #[test]
    fn get_appearance_has_turn_attacks_0x006a8aa0_reads_the_creatures_own_row() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let ogre = world.add(ObjectType::Creature, "ogre", "", area, Vec3::ZERO);
        let man = world.add(ObjectType::Creature, "man", "", area, Vec3::X);
        world.get_mut(ogre).unwrap().appearance = 10;
        world.get_mut(man).unwrap().appearance = 12;
        let has = |c: u32| super::appearance_has_turn_attacks(&TurnRows, world.get(c).unwrap().appearance);
        assert!(has(ogre));
        assert!(!has(man));
    }

    /// A save's group matrix is the whole matrix after a load (`GroupHostility::Load` 0x0064C310 clears it first): a pair
    /// is hostile where the higher group's row lists the lower (`AIMaster::IsCreatureHostileToGroup` 0x0064B9E0), whether
    /// or not the lower group has a row; a lower row's listing of a higher group is never consulted; and what the world
    /// held before, the new matrix's two pairs included, is gone.
    #[test]
    fn a_loaded_group_matrix_is_the_saves_rows() {
        let mut w = World::default();
        w.set_hostile(3, 5, true);
        w.restore_hostility(&[(0, vec![9]), (28, vec![0, 22, 27])]);
        assert!(w.hostile(28, 0) && w.hostile(22, 28) && w.hostile(27, 28));
        assert!(!w.hostile(0, 9), "listed only in the lower group's row");
        assert!(!w.hostile(3, 5) && !w.hostile(0, 1) && !w.hostile(1, 2));
    }

    /// `CCCreature::GetWeaponStyle` (0x006A3C30): a creature's style is its combat data's +0x5C as it was last written
    /// (0x006A3C3A), read raw and never worked out from the hands: with no weapon equipped, a stored 3 is still 3. The
    /// script command (GetObjectProperty 0x00668A20) answers the same.
    #[test]
    fn get_weapon_style_reads_the_stored_style() {
        use super::{WEAPON_STYLE, weapon_style};
        use crate::scripting::commands::names::GET_WEAPON_STYLE;
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        for style in [1, 2, 3] {
            w.get_mut(c).unwrap().state.insert(WEAPON_STYLE, style);
            assert_eq!(weapon_style(w.get(c).unwrap()), style);
            assert_eq!(call(&mut w, c, GET_WEAPON_STYLE, &[O(c)]), [I(style)]);
        }
    }

    /// `CCCreature::GetWeaponStyle` (0x006A3C30): no combat data (+0xC60 null, 0x006A3C38 `JZ`) answers 0 (0x006A3C3E);
    /// so does a creature whose style was never written, and through the script command anything that is not a creature,
    /// even one holding a style.
    #[test]
    fn get_weapon_style_without_one_is_zero() {
        use super::{WEAPON_STYLE, weapon_style};
        use crate::scripting::commands::names::GET_WEAPON_STYLE;
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        w.get_mut(p).unwrap().state.insert(WEAPON_STYLE, 2);
        assert_eq!(weapon_style(w.get(c).unwrap()), 0);
        assert_eq!(call(&mut w, c, GET_WEAPON_STYLE, &[O(c)]), [I(0)]);
        assert_eq!(call(&mut w, c, GET_WEAPON_STYLE, &[O(p)]), [I(0)]);
    }

    /// A world whose hero (the controlled creature) stands in a new area, so GetTeam reads that area's teams; the area.
    fn team_world() -> (World, u32) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let hero = w.hero();
        w.get_mut(hero).unwrap().area = area;
        (w, area)
    }

    /// GetTeam's creature members, by `OBJECT_TYPE_CREATURE`, in join order.
    fn team(w: &mut World, team: i32) -> Vec<Value> {
        let hero = w.hero();
        match call(w, hero, GET_TEAM, &[I(team), I(ObjectType::Creature.bit())]).as_slice() {
            [Value::Array(_, members)] => members.to_vec(),
            other => panic!("GetTeam answers one array, not {other:?}"),
        }
    }

    /// SetTeamID (0x0065BC30): an object in an area has the int stored raw as its team (+0x3C4, 0x0065BCB6), and the
    /// handler pushes nothing.
    #[test]
    fn set_team_id_stores_the_team_raw() {
        let (mut w, area) = team_world();
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        assert!(call(&mut w, c, SET_TEAM_ID, &[O(c), I(-7)]).is_empty());
        assert_eq!(call(&mut w, c, GET_TEAM_ID, &[O(c)]), [I(-7)]);
        assert!(call(&mut w, c, SET_TEAM_ID, &[O(c), I(12)]).is_empty());
        assert_eq!(call(&mut w, c, GET_TEAM_ID, &[O(c)]), [I(12)]);
    }

    /// SetTeamID (0x0065BC30): with no area found (slot 0xA0 null, `JZ` at 0x0065BC94) nothing is removed, added or
    /// stored: the object keeps its team and takes no place in a team's list.
    #[test]
    fn set_team_id_writes_only_in_an_area() {
        let (mut w, area) = team_world();
        let inside = w.add(ObjectType::Creature, "in", "in", area, Vec3::ZERO);
        let outside = w.add(ObjectType::Creature, "out", "out", w.module(), Vec3::ZERO);
        w.get_mut(outside).unwrap().state.insert("team", 3);
        call(&mut w, inside, SET_TEAM_ID, &[O(inside), I(7)]);
        call(&mut w, outside, SET_TEAM_ID, &[O(outside), I(7)]);
        assert_eq!(call(&mut w, inside, GET_TEAM_ID, &[O(inside)]), [I(7)]);
        assert_eq!(call(&mut w, outside, GET_TEAM_ID, &[O(outside)]), [I(3)]);
        assert!(w.get(outside).is_some_and(|o| !o.state.contains_key("team_seq")));
    }

    /// SetTeamID (0x0065BC30) finds its object with `GetObjectById` (CALL 0x005D5BE0 at 0x0065BC78): an area, or an id
    /// naming nothing, is no object and nothing is set (`JZ` at 0x0065BC81).
    #[test]
    fn set_team_id_changes_nothing_for_an_id_get_object_by_id_does_not_find() {
        let (mut w, area) = team_world();
        let hero = w.hero();
        assert!(call(&mut w, hero, SET_TEAM_ID, &[O(area), I(7)]).is_empty());
        assert!(w.get(area).is_some_and(|a| !a.state.contains_key("team")));
        let nothing = w.add(ObjectType::Creature, "gone", "gone", area, Vec3::ZERO);
        w.destroy(nothing);
        assert!(call(&mut w, hero, SET_TEAM_ID, &[O(nothing), I(7)]).is_empty());
        assert!(team(&mut w, 7).is_empty());
    }

    /// SetTeamID (0x0065BC30): `AddObjectToTeam` (CALL 0x00687980 at 0x0065BCAD) pushes the object at the back of the
    /// team's list, so a member set again is listed after those that joined since.
    #[test]
    fn set_team_id_joins_at_the_back_of_the_team() {
        let (mut w, area) = team_world();
        let a = w.add(ObjectType::Creature, "a", "a", area, Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "b", area, Vec3::ZERO);
        call(&mut w, a, SET_TEAM_ID, &[O(a), I(7)]);
        call(&mut w, b, SET_TEAM_ID, &[O(b), I(7)]);
        assert_eq!(team(&mut w, 7), [O(a), O(b)]);
        call(&mut w, a, SET_TEAM_ID, &[O(a), I(7)]);
        assert_eq!(team(&mut w, 7), [O(b), O(a)]);
    }

    /// SetTeamID (0x0065BC30): `RemoveObjectFromTeam` (CALL 0x00687A50 at 0x0065BCA0) takes the object out of its old
    /// team's list, so GetTeam lists it under the new team only.
    #[test]
    fn set_team_id_leaves_the_old_team() {
        let (mut w, area) = team_world();
        let a = w.add(ObjectType::Creature, "a", "a", area, Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "b", area, Vec3::ZERO);
        call(&mut w, a, SET_TEAM_ID, &[O(a), I(7)]);
        call(&mut w, b, SET_TEAM_ID, &[O(b), I(7)]);
        call(&mut w, a, SET_TEAM_ID, &[O(a), I(8)]);
        assert_eq!(team(&mut w, 7), [O(b)]);
        assert_eq!(team(&mut w, 8), [O(a)]);
    }

    /// SetTeamID (0x0065BC30) writes the current team (+0x3C4, 0x0065BCB6) alone: the original (+0x3C8), which a pooled
    /// creature's reset (0x006AB900) puts back, stays the team held before the first change.
    #[test]
    fn set_team_id_keeps_the_original_team() {
        let (mut w, area) = team_world();
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.get_mut(c).unwrap().state.insert("team", 3);
        call(&mut w, c, SET_TEAM_ID, &[O(c), I(7)]);
        call(&mut w, c, SET_TEAM_ID, &[O(c), I(8)]);
        let x = w.get(c).unwrap();
        assert_eq!((x.state["team"], x.state["team_original"]), (8, 3));
    }

    /// GetTeamId (0x0065BCD0): the object's current team (+0x3C4, read at 0x0065BD0F) as it is held, any int.
    #[test]
    fn get_team_id_answers_the_team_held() {
        let (mut w, area) = team_world();
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.get_mut(c).unwrap().state.insert("team", i32::MIN);
        assert_eq!(call(&mut w, c, GET_TEAM_ID, &[O(c)]), [I(i32::MIN)]);
        w.get_mut(c).unwrap().state.insert("team", 0);
        assert_eq!(call(&mut w, c, GET_TEAM_ID, &[O(c)]), [I(0)]);
    }

    /// GetTeamId (0x0065BCD0): an object never given a team answers -1, its constructor's current team, a creature or
    /// any other object.
    #[test]
    fn get_team_id_is_minus_one_for_an_object_never_given_a_team() {
        let (mut w, area) = team_world();
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        assert_eq!(call(&mut w, c, GET_TEAM_ID, &[O(c)]), [I(-1)]);
        assert_eq!(call(&mut w, c, GET_TEAM_ID, &[O(p)]), [I(-1)]);
    }

    /// GetTeamId (0x0065BCD0): an id `GetObjectById` (CALL 0x005D5BE0 at 0x0065BD06) does not find, an area, the module or
    /// one naming nothing, keeps the -1 loaded at 0x0065BCF9 (`JZ` at 0x0065BD0D).
    #[test]
    fn get_team_id_is_minus_one_for_an_id_get_object_by_id_does_not_find() {
        let (mut w, area) = team_world();
        let hero = w.hero();
        let gone = w.add(ObjectType::Creature, "gone", "gone", area, Vec3::ZERO);
        w.get_mut(gone).unwrap().state.insert("team", 7);
        w.destroy(gone);
        let module = w.module();
        for id in [area, module, gone] {
            assert_eq!(call(&mut w, hero, GET_TEAM_ID, &[O(id)]), [I(-1)]);
        }
    }

    /// GetTeamId (0x0065BCD0) reads the current team (+0x3C4), not the original (+0x3C8): after SetTeamID's changes it
    /// answers the last team given.
    #[test]
    fn get_team_id_answers_the_current_team_not_the_original() {
        let (mut w, area) = team_world();
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.get_mut(c).unwrap().state.insert("team", 3);
        call(&mut w, c, SET_TEAM_ID, &[O(c), I(7)]);
        call(&mut w, c, SET_TEAM_ID, &[O(c), I(8)]);
        assert_eq!(call(&mut w, c, GET_TEAM_ID, &[O(c)]), [I(8)]);
    }

    /// GetTeamId (0x0065BCD0) pops the object and pushes one int (StackPushInteger at 0x0065BD1C), nothing else left on
    /// the stack.
    #[test]
    fn get_team_id_pushes_one_int() {
        let (mut w, area) = team_world();
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        call(&mut w, c, SET_TEAM_ID, &[O(c), I(5)]);
        let stack = call(&mut w, c, GET_TEAM_ID, &[O(c)]);
        assert_eq!(stack.len(), 1);
        assert_eq!(stack[0], I(5));
    }

    /// GetActiveWeaponSet (0x0065CD20): a creature's equipment's active set (`ForScript_GetActiveWeaponSet` 0x00797410,
    /// +0x10), the one SwitchWeaponSet made active last.
    #[test]
    fn get_active_weapon_set_answers_the_set_switched_to() {
        let (mut w, area) = team_world();
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        call(&mut w, c, SWITCH_WEAPON_SET, &[O(c), I(1)]);
        assert_eq!(call(&mut w, c, GET_ACTIVE_WEAPON_SET, &[O(c)]), [I(1)]);
        call(&mut w, c, SWITCH_WEAPON_SET, &[O(c), I(0)]);
        assert_eq!(call(&mut w, c, GET_ACTIVE_WEAPON_SET, &[O(c)]), [I(0)]);
    }

    /// GetActiveWeaponSet (0x0065CD20): a creature that never switched answers 0, the answer it starts with
    /// (`XOR EDI, EDI` at 0x0065CD2D).
    #[test]
    fn get_active_weapon_set_is_zero_for_a_creature_never_switched() {
        let (mut w, area) = team_world();
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        assert_eq!(call(&mut w, c, GET_ACTIVE_WEAPON_SET, &[O(c)]), [I(0)]);
    }

    /// GetActiveWeaponSet (0x0065CD20) finds its object with GetCreatureById (CALL 0x005D58C0), null for any other kind:
    /// a placeable answers 0 (`JZ` at 0x0065CD54), even one switched to a set.
    #[test]
    fn get_active_weapon_set_is_zero_for_anything_not_a_creature() {
        let (mut w, area) = team_world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let hero = w.hero();
        call(&mut w, hero, SWITCH_WEAPON_SET, &[O(p), I(1)]);
        assert_eq!(call(&mut w, hero, GET_ACTIVE_WEAPON_SET, &[O(p)]), [I(0)]);
        assert_eq!(call(&mut w, hero, GET_ACTIVE_WEAPON_SET, &[O(area)]), [I(0)]);
    }

    /// GetActiveWeaponSet (0x0065CD20): an id naming nothing answers 0 (`JZ` at 0x0065CD54).
    #[test]
    fn get_active_weapon_set_is_zero_for_no_object() {
        let (mut w, area) = team_world();
        let hero = w.hero();
        let gone = w.add(ObjectType::Creature, "gone", "gone", area, Vec3::ZERO);
        call(&mut w, hero, SWITCH_WEAPON_SET, &[O(gone), I(1)]);
        w.destroy(gone);
        assert_eq!(call(&mut w, hero, GET_ACTIVE_WEAPON_SET, &[O(gone)]), [I(0)]);
    }

    /// GetActiveWeaponSet (0x0065CD20) pops the object and pushes one int (StackPushInteger at 0x0065CD80).
    #[test]
    fn get_active_weapon_set_pushes_one_int() {
        let (mut w, area) = team_world();
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        call(&mut w, c, SWITCH_WEAPON_SET, &[O(c), I(1)]);
        let stack = call(&mut w, c, GET_ACTIVE_WEAPON_SET, &[O(c)]);
        assert_eq!(stack.len(), 1);
        assert_eq!(stack[0], I(1));
    }

    /// `ScriptBackend::ForScript_GetActiveWeaponSet` (0x00797410): a read of the equipment's +0x10 attribute (the tail call
    /// to `SmartData::Attribute::Get` at 0x00797413) stores nothing, so reading twice answers the same set and the set the
    /// last switch stored stays active.
    #[test]
    fn for_script_get_active_weapon_set_0x00797410_a_read_changes_nothing() {
        let (mut w, area) = team_world();
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        call(&mut w, c, SWITCH_WEAPON_SET, &[O(c), I(1)]);
        assert_eq!(call(&mut w, c, GET_ACTIVE_WEAPON_SET, &[O(c)]), [I(1)]);
        assert_eq!(call(&mut w, c, GET_ACTIVE_WEAPON_SET, &[O(c)]), [I(1)]);
        assert_eq!(
            w.get(c)
                .unwrap()
                .state
                .get(crate::world::state::object::WEAPON_SET)
                .copied(),
            Some(1)
        );
    }

    /// SetTeamID (0x0065BC30) with -1: `AddObjectToTeam` returns at once for team -1 (`CMP EBP, -1` at 0x006879AB), so
    /// the object is in no list, while -1 is stored as its team.
    #[test]
    fn set_team_id_minus_one_is_no_team() {
        let (mut w, area) = team_world();
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        call(&mut w, c, SET_TEAM_ID, &[O(c), I(7)]);
        call(&mut w, c, SET_TEAM_ID, &[O(c), I(-1)]);
        assert!(team(&mut w, 7).is_empty());
        assert!(team(&mut w, -1).is_empty());
        assert_eq!(call(&mut w, c, GET_TEAM_ID, &[O(c)]), [I(-1)]);
    }

    /// `ForScript_SetSoundSet` (0x006BD0E0): every assignment of a new, non-empty set hands its project's load to the host
    /// (0x006BD182), each in turn, so a set given and replaced before any bark still has its `Disable2DAProbabilities` read
    /// (0x006BD1EB); the same name again (0x006BD12D) and an empty one (0x006BD173) load nothing.
    #[test]
    fn for_script_set_sound_set_loads_each_set_at_assignment() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        super::set_sound_set(&mut w, c, "ss_first", false);
        super::set_sound_set(&mut w, c, "ss_first", false);
        super::set_sound_set(&mut w, c, "ss_second", true);
        super::set_sound_set(&mut w, c, "", false);
        assert_eq!(
            std::mem::take(&mut w.sound_set_loads),
            [(c, "ss_first".to_owned()), (c, "ss_second".to_owned())]
        );
        assert_eq!(super::sound_set(&w, c), "");
    }

    /// `SoundManager::UnloadProject` 0x005B8630 as the creature calls it: `ForScript_SetSoundSet` unloads the set it
    /// replaces (0x006BD14D) before it loads the new one (0x006BD182), a creature with no set (+0x980 zero, 0x006BD13C)
    /// unloading nothing, and the same name again (0x006BD134) nothing; the destructor unloads the set the creature has
    /// (0x006BB3E4), none where it has none (0x006BB3CD).
    #[test]
    fn unload_project_0x005b8630_the_creature_unloads_the_set_it_leaves_before_the_next_load() {
        use crate::audio::sound_set::{ProjectStep, project_steps};
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let bare = w.add(ObjectType::Creature, "bare", "bare", w.module(), Vec3::ZERO);
        super::set_sound_set(&mut w, c, "ss_a", false);
        assert!(w.sound_set_unloads.is_empty(), "no set before: nothing to unload");
        super::set_sound_set(&mut w, c, "ss_a", true);
        assert!(w.sound_set_unloads.is_empty(), "the same name: nothing done");
        super::set_sound_set(&mut w, c, "ss_b", false);
        w.destroy(bare);
        w.destroy(c);
        let steps = project_steps(
            std::mem::take(&mut w.sound_set_loads),
            std::mem::take(&mut w.sound_set_unloads),
        );
        assert_eq!(
            steps,
            [
                ProjectStep::Load(c, "ss_a".to_owned()),
                ProjectStep::Unload("ss_a".to_owned()),
                ProjectStep::Load(c, "ss_b".to_owned()),
                ProjectStep::Unload("ss_b".to_owned()),
            ]
        );
    }

    /// 0x006BD14D with 0x006BD173: a set replaced by the empty name is unloaded and nothing is loaded; the creature then
    /// has no set, and its destruction unloads nothing more (0x006BB3CD).
    #[test]
    fn unload_project_0x005b8630_a_set_cleared_is_unloaded_once() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        super::set_sound_set(&mut w, c, "ss_a", false);
        super::set_sound_set(&mut w, c, "", false);
        w.destroy(c);
        assert_eq!(w.sound_set_loads, [(c, "ss_a".to_owned())]);
        assert_eq!(w.sound_set_unloads, [(1, "ss_a".to_owned())]);
    }

    /// A creature's default sound set (+0x988), `None` where nothing stored one.
    fn default_set(w: &World, c: u32) -> Option<&str> {
        w.get(c)
            .unwrap()
            .strings
            .get(super::DEFAULT_SOUND_SET)
            .map(String::as_str)
    }

    /// `ForScript_SetSoundSet` (0x006BD0E0): a name equal to the set (0x004C0DE0 at 0x006BD12D, exact) jumps to the end
    /// (0x006BD134): the default is not stored, even with `default`, and nothing is loaded. A name that differs in case only is
    /// another name.
    #[test]
    fn set_sound_set_with_the_set_it_has_changes_nothing() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        super::set_sound_set(&mut w, c, "ss_a", false);
        w.sound_set_loads.clear();
        super::set_sound_set(&mut w, c, "ss_a", true);
        assert_eq!(super::sound_set(&w, c), "ss_a");
        assert_eq!(default_set(&w, c), None, "the default store is inside the branch");
        assert!(w.sound_set_loads.is_empty());
        super::set_sound_set(&mut w, c, "SS_A", false);
        assert_eq!(super::sound_set(&w, c), "SS_A");
        assert_eq!(w.sound_set_loads, [(c, "SS_A".to_owned())]);
    }

    /// 0x006BD155: a new name is the set; without `default` (0x006BD15A) the default (+0x988) stays as it was.
    #[test]
    fn set_sound_set_without_default_leaves_the_default() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        super::set_sound_set(&mut w, c, "ss_own", true);
        super::set_sound_set(&mut w, c, "ss_other", false);
        assert_eq!(super::sound_set(&w, c), "ss_other");
        assert_eq!(default_set(&w, c), Some("ss_own"));
    }

    /// 0x006BD16B: with `default`, the new name is the default (+0x988) too.
    #[test]
    fn set_sound_set_with_default_stores_the_default_too() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        super::set_sound_set(&mut w, c, "ss_first", false);
        super::set_sound_set(&mut w, c, "ss_second", true);
        assert_eq!(super::sound_set(&w, c), "ss_second");
        assert_eq!(default_set(&w, c), Some("ss_second"));
    }

    /// 0x006BD173: an empty name that differs from the set is stored (and as the default with `default`) and loads nothing.
    #[test]
    fn set_sound_set_empty_is_stored_and_loads_nothing() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        super::set_sound_set(&mut w, c, "ss_a", true);
        w.sound_set_loads.clear();
        super::set_sound_set(&mut w, c, "", true);
        assert_eq!(super::sound_set(&w, c), "");
        assert_eq!(default_set(&w, c), Some(""));
        assert!(w.sound_set_loads.is_empty());
    }

    /// 0x006BD182: the project is loaded after both stores (0x006BD155, 0x006BD16B), so the set and default are in place when
    /// the load is asked, whatever it answers; each new set is loaded again, one replaced before any bark too.
    #[test]
    fn set_sound_set_loads_after_storing() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        super::set_sound_set(&mut w, c, "ss_missing", true);
        assert_eq!(w.sound_set_loads, [(c, "ss_missing".to_owned())]);
        assert_eq!(
            super::sound_set(&w, c),
            "ss_missing",
            "stored though no project answers"
        );
        assert_eq!(default_set(&w, c), Some("ss_missing"));
        super::set_sound_set(&mut w, c, "ss_b", false);
        super::set_sound_set(&mut w, c, "ss_missing", false);
        assert_eq!(
            w.sound_set_loads,
            [
                (c, "ss_missing".to_owned()),
                (c, "ss_b".to_owned()),
                (c, "ss_missing".to_owned())
            ]
        );
    }

    /// 0x006BD1ED: the project's Disable2DAProbabilities at 1 raises the flag (+0x969); nothing in the function lowers it, so a
    /// later set, with `default` or without, or an empty one, leaves it raised.
    #[test]
    fn set_sound_set_never_lowers_the_disable_2da_probabilities_flag() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        assert!(!super::ignores_2da_probabilities(&w, c));
        super::set_sound_set(&mut w, c, "ss_a", false);
        super::set_ignores_2da_probabilities(&mut w, c);
        assert!(super::ignores_2da_probabilities(&w, c));
        super::set_sound_set(&mut w, c, "ss_b", false);
        super::set_sound_set(&mut w, c, "ss_c", true);
        super::set_sound_set(&mut w, c, "", false);
        assert!(super::ignores_2da_probabilities(&w, c));
    }

    /// `HandleMessage_SetSoundSetMessage` (0x006BE480): a new name is the set (ForScript_SetSoundSet, CALL 0x006BE48E) and the
    /// default (+0x988, 0x006BE49A).
    #[test]
    fn set_sound_set_message_sets_the_set_and_the_default() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        super::set_sound_set(&mut w, c, "ss_old", true);
        super::handle_message_set_sound_set_message(&mut w, c, "ss_new");
        assert_eq!(super::sound_set(&w, c), "ss_new");
        assert_eq!(default_set(&w, c), Some("ss_new"));
    }

    /// 0x006BE49A is unconditional: a name equal to the set, which ForScript_SetSoundSet leaves (0x006BD134) and does not load,
    /// still becomes the default.
    #[test]
    fn set_sound_set_message_with_the_set_it_has_still_stores_the_default() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        super::set_sound_set(&mut w, c, "ss_own", true);
        super::set_sound_set(&mut w, c, "ss_now", false);
        w.sound_set_loads.clear();
        super::handle_message_set_sound_set_message(&mut w, c, "ss_now");
        assert_eq!(super::sound_set(&w, c), "ss_now");
        assert_eq!(default_set(&w, c), Some("ss_now"));
        assert!(w.sound_set_loads.is_empty());
    }

    /// An empty name, the set being another, is the set and the default, and loads nothing (0x006BD173).
    #[test]
    fn set_sound_set_message_empty_is_stored_and_loads_nothing() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        super::set_sound_set(&mut w, c, "ss_a", true);
        w.sound_set_loads.clear();
        super::handle_message_set_sound_set_message(&mut w, c, "");
        assert_eq!(super::sound_set(&w, c), "");
        assert_eq!(default_set(&w, c), Some(""));
        assert!(w.sound_set_loads.is_empty());
    }

    /// A new non-empty name has its project loaded once, by ForScript_SetSoundSet (0x006BD182); the handler's own store
    /// loads nothing more.
    #[test]
    fn set_sound_set_message_loads_a_new_set_once() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        super::handle_message_set_sound_set_message(&mut w, c, "ss_a");
        assert_eq!(w.sound_set_loads, [(c, "ss_a".to_owned())]);
    }

    /// `MOV AL, 1` (0x006BE4A0): the creature handles the message whatever the name, new, equal or empty. Another object has
    /// no such handler: not handled, nothing stored.
    #[test]
    fn set_sound_set_message_is_handled_by_a_creature() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        assert!(super::handle_message_set_sound_set_message(&mut w, c, "ss_a"));
        assert!(super::handle_message_set_sound_set_message(&mut w, c, "ss_a"));
        assert!(super::handle_message_set_sound_set_message(&mut w, c, ""));
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        assert!(!super::handle_message_set_sound_set_message(&mut w, p, "ss_a"));
        assert!(!w.get(p).unwrap().strings.contains_key(super::DEFAULT_SOUND_SET));
        assert!(!w.get(p).unwrap().strings.contains_key(super::SOUND_SET));
        assert!(w.sound_set_loads.iter().all(|(who, _)| *who != p));
        assert!(!super::handle_message_set_sound_set_message(
            &mut w,
            crate::scripting::value::OBJECT_INVALID,
            "ss_a"
        ));
    }

    /// `Messages::Send` (0x004D20C0): a send to no receiver (`TEST EAX, EAX / JZ` at 0x004D20C4) answers false
    /// (`XOR AL, AL` at 0x004D20DB) and runs no handler: nothing is stored nor loaded.
    #[test]
    fn send_to_no_receiver_answers_false_and_runs_nothing() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let before = w.get(c).unwrap().strings.clone();
        assert!(!super::handle_message_set_sound_set_message(
            &mut w,
            crate::scripting::value::OBJECT_INVALID,
            "ss_a"
        ));
        assert!(w.sound_set_loads.is_empty());
        assert!(w.sound_set_unloads.is_empty());
        assert_eq!(w.get(c).unwrap().strings, before);
    }

    /// `Messages::Send` (0x004D20C0) runs the handler inside the call (`Dispatch` 0x004D8330, its slot +4 call at 0x004D836C):
    /// the sender reads the handler's work as soon as the send returns, and a second send sees the first's.
    #[test]
    fn send_runs_the_handler_before_it_returns() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        super::handle_message_set_sound_set_message(&mut w, c, "ss_a");
        assert_eq!(super::sound_set(&w, c), "ss_a");
        assert_eq!(default_set(&w, c), Some("ss_a"));
        super::handle_message_set_sound_set_message(&mut w, c, "ss_b");
        assert_eq!(super::sound_set(&w, c), "ss_b");
        assert_eq!(w.sound_set_unloads, [(1, "ss_a".to_owned())]);
    }

    /// `Messages::Send` answers the handler's answer (AL from `Dispatch`, returned at 0x004D20DA): true where the receiver's
    /// handler takes the message.
    #[test]
    fn send_answers_what_the_handler_answers() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        assert!(super::handle_message_set_sound_set_message(&mut w, c, "ss_a"));
    }

    /// A receiver whose class files no handler for the message (`Find` 0x004D82A0 null, `XOR AL, AL` at 0x004D8375): the
    /// send answers false and the receiver is left as it was, its sets set before kept.
    #[test]
    fn send_to_a_receiver_without_the_handler_changes_nothing() {
        let mut w = World::default();
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        let before = w.get(p).unwrap().strings.clone();
        assert!(!super::handle_message_set_sound_set_message(&mut w, p, "ss_a"));
        assert_eq!(w.get(p).unwrap().strings, before);
        assert!(w.sound_set_loads.is_empty());
        assert!(w.sound_set_unloads.is_empty());
    }

    /// The function is `CCCreature`'s: for another object, or none, nothing is stored nor loaded.
    #[test]
    fn set_sound_set_on_no_creature_does_nothing() {
        let mut w = World::default();
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        super::set_sound_set(&mut w, p, "ss_a", true);
        super::set_sound_set(&mut w, crate::scripting::value::OBJECT_INVALID, "ss_a", true);
        assert!(w.sound_set_loads.is_empty());
        assert_eq!(super::sound_set(&w, p), "");
        assert!(!w.get(p).unwrap().strings.contains_key(super::DEFAULT_SOUND_SET));
    }

    /// `BuildModel`'s sound set after a changed appearance (0x006BE021, 0x006BE063): the appearance back at its original row
    /// gives the default sound set again; another row takes apr_base's `Default_Sound_Set`, where the table has one.
    #[test]
    fn build_model_resets_the_sound_set_by_the_appearance() {
        struct Sets;
        const OTHER_ROW: i32 = 7;
        const ORIGINAL_ROW: i32 = 3;
        impl crate::world::game::Data for Sets {
            fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
                None
            }
            fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
                None
            }
            fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
                (table == crate::TABLE_APPEARANCE && column == "Default_Sound_Set" && row == OTHER_ROW)
                    .then(|| "ss_other".to_owned())
            }
        }
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        super::set_sound_set(&mut w, c, "ss_own", true);
        super::set_sound_set(&mut w, c, "ss_scripted", false);
        w.get_mut(c).unwrap().appearance = OTHER_ROW;
        super::rebuild_sound_set(&mut w, Some(&Sets), c, ORIGINAL_ROW);
        assert_eq!(super::sound_set(&w, c), "ss_other");
        // A row the table has no set for leaves the set as it is.
        w.get_mut(c).unwrap().appearance = 9;
        super::rebuild_sound_set(&mut w, Some(&Sets), c, ORIGINAL_ROW);
        assert_eq!(super::sound_set(&w, c), "ss_other");
        w.get_mut(c).unwrap().appearance = ORIGINAL_ROW;
        super::rebuild_sound_set(&mut w, Some(&Sets), c, ORIGINAL_ROW);
        assert_eq!(super::sound_set(&w, c), "ss_own");
    }

    /// A creature with a stats object (a property set on it: +0x7C4 not null).
    fn creature_with_stats(w: &mut World) -> u32 {
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        call(
            w,
            c,
            SET_CREATURE_PROPERTY,
            &[O(c), I(crate::game::combat::HEALTH), Value::Float(10.0), I(1)],
        );
        assert!(!w.get(c).unwrap().properties.is_empty());
        c
    }

    /// `CCCreature::GetRacialType` (0x006A7D90): a creature with a stats object (+0x7C4) answers the stats' racial type
    /// (`CCCreatureStats::GetRacialType` 0x00719EA0), the one `SetRacialType` (0x006A7D50 -> 0x00719EB0) wrote.
    #[test]
    fn get_racial_type_answers_the_stats_race() {
        let mut w = World::default();
        let c = creature_with_stats(&mut w);
        call(&mut w, c, SET_CREATURE_RACIAL_TYPE, &[O(c), I(3)]);
        assert_eq!(call(&mut w, c, GET_CREATURE_RACIAL_TYPE, &[O(c)]), [I(3)]);
    }

    /// `CCCreature::GetRacialType` (0x006A7D90): a creature without a stats object answers its appearance record's racial
    /// type (+0x7B0, dword +0x54 at 0x006A7DBF), which `SetRacialType` writes too (0x006A7D84), not -1.
    #[test]
    fn get_racial_type_without_stats_answers_the_appearance_race() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        assert!(w.get(c).unwrap().properties.is_empty());
        call(&mut w, c, SET_CREATURE_RACIAL_TYPE, &[O(c), I(2)]);
        assert_eq!(call(&mut w, c, GET_CREATURE_RACIAL_TYPE, &[O(c)]), [I(2)]);
    }

    /// `SetRacialType` (0x006A7D50) writes both places `GetRacialType` (0x006A7D90) reads, so each value set is the value
    /// read back, with or without stats, a change back to an earlier race included.
    #[test]
    fn get_racial_type_reads_back_each_race_set() {
        let mut w = World::default();
        let with = creature_with_stats(&mut w);
        let without = w.add(ObjectType::Creature, "d", "d", w.module(), Vec3::ZERO);
        for c in [with, without] {
            for race in [1, 4, 0, 1] {
                call(&mut w, c, SET_CREATURE_RACIAL_TYPE, &[O(c), I(race)]);
                assert_eq!(call(&mut w, c, GET_CREATURE_RACIAL_TYPE, &[O(c)]), [I(race)]);
            }
        }
    }

    /// `ScriptCommand::GETCREATURERACIALTYPE` (0x0065A590): the answer starts at -1 (`OR ESI,-1` at 0x0065A59D) and only a
    /// creature (slot +0x10 at 0x0065A5CE non-null) replaces it, so a placeable, an item, an area or the module answers -1,
    /// a race in its state or not.
    #[test]
    fn getcreatureracialtype_0x0065a590_an_object_not_a_creature_answers_minus_one() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
        for o in [p, item, area, w.module()] {
            w.get_mut(o).unwrap().state.insert("race", 3);
            assert_eq!(call(&mut w, c, GET_CREATURE_RACIAL_TYPE, &[O(o)]), [I(-1)], "{o}");
        }
    }

    /// `ScriptCommand::GETCREATURERACIALTYPE` (0x0065A590): an id `GetGameObjectById` (0x005D5840) does not find goes straight
    /// to the push (`JZ` at 0x0065A5C5) with -1: a creature destroyed after its race was set, one never made, the invalid id.
    #[test]
    fn getcreatureracialtype_0x0065a590_an_id_naming_nothing_answers_minus_one() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let gone = w.add(ObjectType::Creature, "g", "g", w.module(), Vec3::ZERO);
        call(&mut w, c, SET_CREATURE_RACIAL_TYPE, &[O(gone), I(2)]);
        w.destroy(gone);
        for o in [gone, gone + 100, crate::scripting::value::OBJECT_INVALID] {
            assert_eq!(call(&mut w, c, GET_CREATURE_RACIAL_TYPE, &[O(o)]), [I(-1)], "{o}");
        }
    }

    /// `ScriptCommand::GETCREATURERACIALTYPE` (0x0065A590) pushes exactly one int (0x0065A5E4) on every path past the pop.
    #[test]
    fn getcreatureracialtype_0x0065a590_pushes_exactly_one_int() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = creature_with_stats(&mut w);
        let bare = w.add(ObjectType::Creature, "b", "b", area, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        for o in [c, bare, p, area, crate::scripting::value::OBJECT_INVALID] {
            let stack = call(&mut w, c, GET_CREATURE_RACIAL_TYPE, &[O(o)]);
            assert_eq!(stack.len(), 1, "{o}");
            assert!(matches!(stack[0], I(_)), "{o}");
        }
    }

    /// `ScriptCommand::GETCREATURERACIALTYPE` (0x0065A590): a failed object pop (`JNZ` at 0x0065A5A7 not taken) fails the
    /// command (-0x27F, 0x0065A5A9).
    #[test]
    fn getcreatureracialtype_0x0065a590_a_failed_pop_fails() {
        use crate::scripting::machine::{Machine, Op, Script};
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        for bad in [I(1), Value::Float(1.0)] {
            let ops = vec![
                Op::Const(bad),
                Op::Action {
                    command: GET_CREATURE_RACIAL_TYPE,
                    args: 1,
                },
                Op::Retn,
            ];
            let script = std::sync::Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = c;
            assert!(
                machine
                    .run(&script, &mut crate::scripting::commands::Functions::new(&mut w))
                    .is_err()
            );
        }
    }

    /// `CCCreature::SetRacialType` (0x006A7D50) passes the race through unchecked (`PUSH EBX` at 0x006A7D6A and 0x006A7D83):
    /// a number no race table has, a negative one included, is what `GetRacialType` (0x006A7D90) reads back.
    #[test]
    fn set_racial_type_stores_any_int_as_given() {
        let mut w = World::default();
        let with = creature_with_stats(&mut w);
        let without = w.add(ObjectType::Creature, "d", "d", w.module(), Vec3::ZERO);
        for c in [with, without] {
            for race in [250, -7, 2] {
                call(&mut w, c, SET_CREATURE_RACIAL_TYPE, &[O(c), I(race)]);
                assert_eq!(call(&mut w, c, GET_CREATURE_RACIAL_TYPE, &[O(c)]), [I(race)]);
            }
        }
    }

    /// `CCCreature::SetRacialType` (0x006A7D50) writes only its own creature's stats (+0x7C4) and appearance (+0x7B0): another
    /// creature's race is as it was.
    #[test]
    fn set_racial_type_leaves_other_creatures_race() {
        let mut w = World::default();
        let a = creature_with_stats(&mut w);
        let b = w.add(ObjectType::Creature, "b", "b", w.module(), Vec3::ZERO);
        call(&mut w, b, SET_CREATURE_RACIAL_TYPE, &[O(b), I(1)]);
        call(&mut w, a, SET_CREATURE_RACIAL_TYPE, &[O(a), I(4)]);
        assert_eq!(call(&mut w, a, GET_CREATURE_RACIAL_TYPE, &[O(b)]), [I(1)]);
        assert_eq!(call(&mut w, a, GET_CREATURE_RACIAL_TYPE, &[O(a)]), [I(4)]);
    }

    /// Fixture: script.ldf's GROUP_PC, the player's group.
    const GROUP_PC: i32 = 0;
    /// Fixture: script.ldf's GROUP_HOSTILE.
    const GROUP_HOSTILE: i32 = 1;
    /// Fixture: script.ldf's GROUP_FRIENDLY.
    const GROUP_FRIENDLY: i32 = 2;

    /// GetGroupHostility as a script calls it: the groups `a` and `b`; what it left on the stack.
    fn group_hostility(w: &mut World, a: i32, b: i32) -> Vec<Value> {
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        call(
            w,
            c,
            crate::scripting::commands::names::GET_GROUP_HOSTILITY,
            &[I(a), I(b)],
        )
    }

    /// SetGroupHostility as a script calls it: groups `a` and `b` made hostile (1) or not (0).
    fn set_group_hostility(w: &mut World, a: i32, b: i32, value: i32) {
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        call(
            w,
            c,
            crate::scripting::commands::names::SET_GROUP_HOSTILITY,
            &[I(a), I(b), I(value)],
        );
    }

    /// `ScriptCommand::GETGROUPHOSTILITY` (0x0065B920) pops two group ints (0x0065B931, 0x0065B951) and pushes exactly one int
    /// (0x0065B982): 1 for a hostile pair, 0 for one that is not.
    #[test]
    fn getgrouphostility_0x0065b920_pushes_one_int_for_the_pair() {
        let mut w = World::default();
        set_group_hostility(&mut w, 7, 9, 1);
        assert_eq!(group_hostility(&mut w, 7, 9), [I(1)]);
        assert_eq!(group_hostility(&mut w, 7, 8), [I(0)]);
    }

    /// `ForScript_GetGroupHostility` (0x0064B9A0) answers false for a group with itself (`CMP`/`JZ` at 0x0064B9AA): the player's
    /// group, a default-hostile one and one a script tried to set hostile to itself all answer 0.
    #[test]
    fn getgrouphostility_0x0065b920_a_group_is_never_hostile_to_itself() {
        let mut w = World::default();
        set_group_hostility(&mut w, 5, 5, 1);
        for g in [GROUP_PC, GROUP_HOSTILE, GROUP_FRIENDLY, 5] {
            assert_eq!(group_hostility(&mut w, g, g), [I(0)], "{g}");
        }
    }

    /// `ForScript_GetGroupHostility` (0x0064B9A0) asks the higher group's row about the lower (0x0064B9AE to 0x0064B9C2), so
    /// the order of the two arguments does not change the answer.
    #[test]
    fn getgrouphostility_0x0065b920_the_order_of_the_groups_does_not_matter() {
        let mut w = World::default();
        set_group_hostility(&mut w, 12, 4, 1);
        assert_eq!(group_hostility(&mut w, 4, 12), [I(1)]);
        assert_eq!(group_hostility(&mut w, 12, 4), [I(1)]);
        assert_eq!(group_hostility(&mut w, GROUP_HOSTILE, GROUP_PC), [I(1)]);
        assert_eq!(group_hostility(&mut w, GROUP_PC, GROUP_HOSTILE), [I(1)]);
    }

    /// `ScriptCommand::GETGROUPHOSTILITY` (0x0065B920) reads what SetGroupHostility last set: hostile answers 1, set back to not
    /// hostile answers 0, a default pair turned off answers 0.
    #[test]
    fn getgrouphostility_0x0065b920_follows_set_group_hostility() {
        let mut w = World::default();
        set_group_hostility(&mut w, 3, 6, 1);
        assert_eq!(group_hostility(&mut w, 3, 6), [I(1)]);
        set_group_hostility(&mut w, 3, 6, 0);
        assert_eq!(group_hostility(&mut w, 3, 6), [I(0)]);
        set_group_hostility(&mut w, GROUP_PC, GROUP_HOSTILE, 0);
        assert_eq!(group_hostility(&mut w, GROUP_PC, GROUP_HOSTILE), [I(0)]);
    }

    /// `ForScript_GetGroupHostility` (0x0064B9A0): a pair no script has set and no default covers answers 0 (no row, `JZ` at
    /// 0x0064B9BC, or a row not listing the lower group): the player's group and GROUP_FRIENDLY, two groups never set, a
    /// group whose row exists for another pair.
    #[test]
    fn getgrouphostility_0x0065b920_a_pair_never_set_answers_zero() {
        let mut w = World::default();
        set_group_hostility(&mut w, 3, 10, 1);
        assert_eq!(group_hostility(&mut w, GROUP_PC, GROUP_FRIENDLY), [I(0)]);
        assert_eq!(group_hostility(&mut w, 20, 21), [I(0)]);
        assert_eq!(group_hostility(&mut w, 4, 10), [I(0)]);
        assert_eq!(group_hostility(&mut w, -1, GROUP_PC), [I(0)]);
    }

    /// The hostilities module_core's MODULE_LOAD sets, GROUP_HOSTILE to GROUP_PC and to GROUP_FRIENDLY, answer 1 until a script
    /// changes them.
    #[test]
    fn getgrouphostility_0x0065b920_the_module_load_pairs_are_hostile() {
        let mut w = World::default();
        assert_eq!(group_hostility(&mut w, GROUP_HOSTILE, GROUP_PC), [I(1)]);
        assert_eq!(group_hostility(&mut w, GROUP_HOSTILE, GROUP_FRIENDLY), [I(1)]);
    }

    /// `ScriptCommand::GETGROUPHOSTILITY` (0x0065B920) only reads: asking files no row (the save's groups are as before) and
    /// asking again answers the same.
    #[test]
    fn getgrouphostility_0x0065b920_reads_without_changing() {
        let mut w = World::default();
        set_group_hostility(&mut w, 3, 6, 1);
        let before = w.groups_set();
        for _ in 0..2 {
            assert_eq!(group_hostility(&mut w, 3, 6), [I(1)]);
            assert_eq!(group_hostility(&mut w, 30, 40), [I(0)]);
        }
        assert_eq!(w.groups_set(), before);
    }

    /// `ScriptCommand::GETGROUPHOSTILITY` (0x0065B920): a failed pop of the first group (`JNZ` 0x0065B938 not taken) or of the
    /// second (`JZ` 0x0065B958) fails the command (-0x27F, 0x0065B93A).
    #[test]
    fn getgrouphostility_0x0065b920_a_failed_pop_fails() {
        use crate::scripting::machine::{Machine, Op, Script};
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        for args in [[O(c), I(1)], [I(1), Value::Float(1.0)]] {
            let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
            ops.push(Op::Action {
                command: crate::scripting::commands::names::GET_GROUP_HOSTILITY,
                args: 2,
            });
            ops.push(Op::Retn);
            let script = std::sync::Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = c;
            assert!(
                machine
                    .run(&script, &mut crate::scripting::commands::Functions::new(&mut w))
                    .is_err()
            );
        }
    }

    /// An area the controlled hero stands in (inactive: it perceives no one), and two creatures in it, `me` of the player's
    /// group and `other` of `group`, each perceiving the other.
    fn hostility_fixture(group: i32) -> (World, u32, u32) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let hero = w.hero();
        w.get_mut(hero).unwrap().area = area;
        w.get_mut(hero).unwrap().active = false;
        let me = w.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
        w.get_mut(me).unwrap().state.insert("group", GROUP_PC);
        let other = w.add(ObjectType::Creature, "o", "o", area, Vec3::new(5.0, 0.0, 0.0));
        w.get_mut(other).unwrap().state.insert("group", group);
        w.get_mut(me).unwrap().creature.perceived = vec![other];
        w.get_mut(other).unwrap().creature.perceived = vec![me];
        (w, me, other)
    }

    fn pending_of(w: &World, id: u32) -> Vec<u32> {
        w.get(id).unwrap().creature.pending.clone()
    }

    /// `ScriptCommand::SETGROUPHOSTILITY` (0x0065B9A0) pops the first group (0x0065B9AE), the second (0x0065B9CD), then the
    /// value (0x0065B9E0), and hands them on in that order (0x0065B9FF..0x0065BA05); nothing is pushed.
    #[test]
    fn setgrouphostility_0x0065b9a0_pops_the_groups_then_the_value() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let left = call(
            &mut w,
            c,
            crate::scripting::commands::names::SET_GROUP_HOSTILITY,
            &[I(4), I(9), I(1)],
        );
        assert!(left.is_empty(), "{left:?}");
        assert!(w.hostile(4, 9));
        assert!(!w.hostile(9, 1));
        assert!(!w.hostile(4, 1));
    }

    /// `ForScript_SetGroupHostility` (0x0064C060): a value of 1 files the lower group as hostile (`AddHostileGroup` at
    /// 0x0064C0D3), and GetGroupHostility answers 1 in either order.
    #[test]
    fn setgrouphostility_0x0065b9a0_one_makes_the_groups_hostile() {
        let mut w = World::default();
        set_group_hostility(&mut w, 3, 6, 1);
        assert_eq!(group_hostility(&mut w, 3, 6), [I(1)]);
        assert_eq!(group_hostility(&mut w, 6, 3), [I(1)]);
    }

    /// `ForScript_SetGroupHostility` (0x0064C060): any value but 1 takes the group out (`RemoveHostileGroup` at 0x0064C0DA),
    /// the module load's GROUP_HOSTILE to GROUP_PC pair included.
    #[test]
    fn setgrouphostility_0x0065b9a0_any_other_value_makes_them_not_hostile() {
        for value in [0, 2, -1] {
            let mut w = World::default();
            set_group_hostility(&mut w, 3, 6, 1);
            set_group_hostility(&mut w, 3, 6, value);
            assert_eq!(group_hostility(&mut w, 3, 6), [I(0)], "{value}");
            set_group_hostility(&mut w, GROUP_HOSTILE, GROUP_PC, value);
            assert_eq!(group_hostility(&mut w, GROUP_PC, GROUP_HOSTILE), [I(0)], "{value}");
        }
    }

    /// `ForScript_SetGroupHostility` (0x0064C060) files a pair in the row of the higher group whichever comes first
    /// (0x0064C092..0x0064C0C9): (b, a) undoes what (a, b) set.
    #[test]
    fn setgrouphostility_0x0065b9a0_the_order_of_the_groups_does_not_matter() {
        let mut w = World::default();
        set_group_hostility(&mut w, 9, 4, 1);
        assert_eq!(group_hostility(&mut w, 4, 9), [I(1)]);
        set_group_hostility(&mut w, 4, 9, 0);
        assert_eq!(group_hostility(&mut w, 9, 4), [I(0)]);
    }

    /// `ForScript_SetGroupHostility` (0x0064C060) files the pair in the row of the higher group (0x0064C092..0x0064C0CB),
    /// made at the first set (`FindOrCreateHostilityRow` 0x0064BF00) whether hostile or not, so the save lists that row,
    /// with no row for the lower group, and keeps it, empty, once the pair is set not hostile again.
    #[test]
    fn setgrouphostility_0x0065b9a0_files_the_pair_in_the_higher_groups_row() {
        let mut w = World::default();
        set_group_hostility(&mut w, 4, 9, 1);
        assert_eq!(w.groups_set(), [9]);
        assert!(w.saved_hostility_rows().contains(&(9, vec![4])));
        assert!(!w.saved_hostility_rows().iter().any(|(g, _)| *g == 4));
        set_group_hostility(&mut w, 9, 4, 0);
        assert_eq!(w.groups_set(), [9]);
        assert!(w.saved_hostility_rows().contains(&(9, Vec::new())));
        // A not-hostile set of a default pair makes its higher group's row too.
        set_group_hostility(&mut w, GROUP_HOSTILE, GROUP_PC, 0);
        assert_eq!(w.groups_set(), [GROUP_HOSTILE, 9]);
        assert!(w.saved_hostility_rows().contains(&(GROUP_HOSTILE, Vec::new())));
    }

    /// `ForScript_SetGroupHostility` (0x0064C060) leaves at 0x0064C087 where the raw value is the hostility held, before
    /// any row is looked up: no row is made. A value no hostility equals (2) on a pair not hostile goes on: the higher
    /// group's row is made, the pair stays not hostile (`RemoveHostileGroup` 0x0064C0DA).
    #[test]
    fn setgrouphostility_0x0065b9a0_the_value_held_makes_no_row() {
        let mut w = World::default();
        set_group_hostility(&mut w, 4, 9, 0);
        assert!(w.groups_set().is_empty());
        set_group_hostility(&mut w, GROUP_HOSTILE, GROUP_PC, 1);
        assert!(w.groups_set().is_empty());
        set_group_hostility(&mut w, 4, 9, 2);
        assert_eq!(w.groups_set(), [9]);
        assert_eq!(group_hostility(&mut w, 4, 9), [I(0)]);
    }

    /// `ForScript_SetGroupHostility` (0x0064C060) returns at once for a group with itself (`CMP`/`JNZ` at 0x0064C06B): no
    /// hostility filed and no perception refresh, which for (0, 0) would queue the group's own members.
    #[test]
    fn setgrouphostility_0x0065b9a0_a_group_with_itself_changes_nothing() {
        let (mut w, me, other) = hostility_fixture(GROUP_PC);
        let before = w.groups_set();
        set_group_hostility(&mut w, GROUP_PC, GROUP_PC, 1);
        assert_eq!(group_hostility(&mut w, GROUP_PC, GROUP_PC), [I(0)]);
        assert_eq!(w.groups_set(), before);
        assert!(pending_of(&w, me).is_empty());
        assert!(pending_of(&w, other).is_empty());
    }

    /// `ForScript_SetGroupHostility` (0x0064C060) compares the raw value with GetGroupHostility's 0 or 1 (0x0064C085): the
    /// hostility held changes nothing and refreshes nothing, while 2 on a pair not hostile still refreshes.
    #[test]
    fn setgrouphostility_0x0065b9a0_the_value_held_changes_nothing() {
        let (mut w, me, other) = hostility_fixture(GROUP_FRIENDLY);
        set_group_hostility(&mut w, GROUP_PC, GROUP_FRIENDLY, 0);
        assert!(pending_of(&w, me).is_empty());
        let (mut w, me, _) = hostility_fixture(GROUP_HOSTILE);
        set_group_hostility(&mut w, GROUP_PC, GROUP_HOSTILE, 1);
        assert!(pending_of(&w, me).is_empty());
        let (mut w, me, _) = hostility_fixture(GROUP_FRIENDLY);
        set_group_hostility(&mut w, GROUP_PC, GROUP_FRIENDLY, 2);
        assert_eq!(group_hostility(&mut w, GROUP_PC, GROUP_FRIENDLY), [I(0)]);
        assert_eq!(pending_of(&w, me), [other]);
    }

    /// A change refreshes perception (`RefreshPerceptionForGroupChange` at 0x0064C0E3): each creature of either group in the
    /// controlled creature's area queues those it perceives of the other, and one whose other group is the party's has its
    /// cached IsHostile rewritten.
    #[test]
    fn setgrouphostility_0x0065b9a0_a_change_refreshes_perception() {
        let (mut w, me, other) = hostility_fixture(GROUP_FRIENDLY);
        set_group_hostility(&mut w, GROUP_PC, GROUP_FRIENDLY, 1);
        assert_eq!(pending_of(&w, me), [other]);
        assert_eq!(pending_of(&w, other), [me]);
        assert_eq!(
            w.get(other)
                .unwrap()
                .state
                .get(crate::game::combat::perception::IS_HOSTILE),
            Some(&1)
        );
        set_group_hostility(&mut w, GROUP_FRIENDLY, GROUP_PC, 0);
        assert_eq!(pending_of(&w, me), [other, other]);
        assert_eq!(
            w.get(other)
                .unwrap()
                .state
                .get(crate::game::combat::perception::IS_HOSTILE),
            Some(&0)
        );
    }

    /// `ScriptCommand::SETGROUPHOSTILITY` (0x0065B9A0): a failed pop of the first group, the second or the value fails the
    /// command (-0x27F, 0x0065B9B7) and sets nothing.
    #[test]
    fn setgrouphostility_0x0065b9a0_a_failed_pop_fails_and_sets_nothing() {
        use crate::scripting::machine::{Machine, Op, Script};
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let before = w.groups_set();
        for args in [
            [Value::Float(3.0), I(6), I(1)],
            [I(3), Value::Float(6.0), I(1)],
            [I(3), I(6), Value::Float(1.0)],
        ] {
            let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
            ops.push(Op::Action {
                command: crate::scripting::commands::names::SET_GROUP_HOSTILITY,
                args: 3,
            });
            ops.push(Op::Retn);
            let script = std::sync::Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = c;
            assert!(
                machine
                    .run(&script, &mut crate::scripting::commands::Functions::new(&mut w))
                    .is_err()
            );
            assert!(!w.hostile(3, 6));
            assert_eq!(w.groups_set(), before);
        }
    }

    /// `ScriptCommand::GETGROUPID` (0x0065BAA0) pops one object (0x0065BAAB) and pushes one int (0x0065BAE1): the group
    /// SetGroupId last gave the creature named, not the caller's.
    #[test]
    fn getgroupid_0x0065baa0_pushes_the_named_creatures_group() {
        let mut w = World::default();
        let caller = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let named = w.add(ObjectType::Creature, "n", "n", w.module(), Vec3::ZERO);
        call(&mut w, caller, SET_GROUP_ID, &[O(caller), I(3)]);
        call(&mut w, caller, SET_GROUP_ID, &[O(named), I(7)]);
        assert_eq!(call(&mut w, caller, GET_GROUP_ID, &[O(named)]), [I(7)]);
        call(&mut w, caller, SET_GROUP_ID, &[O(named), I(8)]);
        assert_eq!(call(&mut w, caller, GET_GROUP_ID, &[O(named)]), [I(8)]);
    }

    /// `ScriptCommand::GETGROUPID` (0x0065BAA0) reads +0x3C0 of whatever `GetObjectById` finds (0x0065BAD4): a placeable or an
    /// item answers its group as a creature does.
    #[test]
    fn getgroupid_0x0065baa0_any_object_answers_its_group() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        let i = w.add(ObjectType::Item, "i", "i", w.module(), Vec3::ZERO);
        w.get_mut(p).unwrap().state.insert("group", 4);
        w.get_mut(i).unwrap().state.insert("group", 6);
        assert_eq!(call(&mut w, c, GET_GROUP_ID, &[O(p)]), [I(4)]);
        assert_eq!(call(&mut w, c, GET_GROUP_ID, &[O(i)]), [I(6)]);
    }

    /// An object never given a group answers the constructor's -1 at +0x3C0 (0x00699670).
    #[test]
    fn getgroupid_0x0065baa0_an_object_without_a_group_answers_minus_one() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let t = w.add(ObjectType::Trigger, "t", "t", w.module(), Vec3::ZERO);
        assert_eq!(call(&mut w, c, GET_GROUP_ID, &[O(c)]), [I(-1)]);
        assert_eq!(call(&mut w, c, GET_GROUP_ID, &[O(t)]), [I(-1)]);
    }

    /// An id naming nothing answers -1 (`OR ESI, -1` at 0x0065BAC8, the `JZ` at 0x0065BAD2), OBJECT_INVALID included.
    #[test]
    fn getgroupid_0x0065baa0_an_id_naming_nothing_answers_minus_one() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        assert_eq!(call(&mut w, c, GET_GROUP_ID, &[O(0x7777_7777)]), [I(-1)]);
        assert_eq!(
            call(&mut w, c, GET_GROUP_ID, &[O(crate::scripting::value::OBJECT_INVALID)]),
            [I(-1)]
        );
    }

    /// `GetObjectById` (0x005D5BE0) finds no area, module or party: each answers -1 though a group is stored on it.
    #[test]
    fn getgroupid_0x0065baa0_an_area_the_module_or_the_party_answers_minus_one() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        for id in [area, w.module(), w.party()] {
            w.get_mut(id).unwrap().state.insert("group", 5);
            assert_eq!(call(&mut w, c, GET_GROUP_ID, &[O(id)]), [I(-1)], "{id}");
        }
    }

    /// `ScriptCommand::GETGROUPID` (0x0065BAA0) only reads: asking twice answers the same and the group stays.
    #[test]
    fn getgroupid_0x0065baa0_reads_without_changing() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        call(&mut w, c, SET_GROUP_ID, &[O(c), I(9)]);
        for _ in 0..2 {
            assert_eq!(call(&mut w, c, GET_GROUP_ID, &[O(c)]), [I(9)]);
        }
        assert_eq!(w.get(c).unwrap().state.get("group"), Some(&9));
    }

    /// `ScriptCommand::SETGROUPID` (0x0065BB00) pops the object (0x0065BB0D), then the group (0x0065BB2C): the group goes to
    /// the object named, not to the caller, and nothing is pushed.
    #[test]
    fn setgroupid_0x0065bb00_pops_the_object_then_the_group() {
        let mut w = World::default();
        let caller = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let named = w.add(ObjectType::Creature, "n", "n", w.module(), Vec3::ZERO);
        let left = call(&mut w, caller, SET_GROUP_ID, &[O(named), I(6)]);
        assert!(left.is_empty(), "{left:?}");
        assert_eq!(w.get(named).unwrap().state.get("group"), Some(&6));
        assert_eq!(w.get(caller).unwrap().state.get("group"), None);
    }

    /// `CCCreature::ForScript_SetGroupId` (0x006B8450) stores a different group (+0x3C0, 0x006B8460), which GetGroupId reads.
    #[test]
    fn setgroupid_0x0065bb00_a_creature_takes_a_new_group() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        call(&mut w, c, SET_GROUP_ID, &[O(c), I(4)]);
        assert_eq!(call(&mut w, c, GET_GROUP_ID, &[O(c)]), [I(4)]);
        call(&mut w, c, SET_GROUP_ID, &[O(c), I(GROUP_FRIENDLY)]);
        assert_eq!(call(&mut w, c, GET_GROUP_ID, &[O(c)]), [I(GROUP_FRIENDLY)]);
    }

    /// A creature's change runs `OnGroupChanged` (CALL 0x006B8250 at 0x006B8466): its cached IsHostile is the party group's
    /// hostility to the new group, and the creature it perceives whose hostility to it changes is queued.
    #[test]
    fn setgroupid_0x0065bb00_a_change_runs_on_group_changed() {
        let (mut w, me, other) = hostility_fixture(GROUP_FRIENDLY);
        call(&mut w, other, SET_GROUP_ID, &[O(other), I(GROUP_HOSTILE)]);
        assert_eq!(
            w.get(other)
                .unwrap()
                .state
                .get(crate::game::combat::perception::IS_HOSTILE),
            Some(&1)
        );
        assert_eq!(pending_of(&w, other), [me]);
        call(&mut w, other, SET_GROUP_ID, &[O(other), I(GROUP_FRIENDLY)]);
        assert_eq!(
            w.get(other)
                .unwrap()
                .state
                .get(crate::game::combat::perception::IS_HOSTILE),
            Some(&0)
        );
    }

    /// `CCCreature::ForScript_SetGroupId` (0x006B8450) returns for the group held (`CMP`/`JZ` at 0x006B845A): no
    /// `OnGroupChanged`, so no cache written and nothing queued; a creature never grouped holds -1.
    #[test]
    fn setgroupid_0x0065bb00_the_group_held_changes_nothing() {
        let (mut w, me, other) = hostility_fixture(GROUP_FRIENDLY);
        call(&mut w, other, SET_GROUP_ID, &[O(other), I(GROUP_FRIENDLY)]);
        assert_eq!(
            w.get(other)
                .unwrap()
                .state
                .get(crate::game::combat::perception::IS_HOSTILE),
            None
        );
        assert!(pending_of(&w, other).is_empty());
        assert!(pending_of(&w, me).is_empty());
        let fresh = w.add(ObjectType::Creature, "f", "f", w.module(), Vec3::ZERO);
        call(&mut w, fresh, SET_GROUP_ID, &[O(fresh), I(-1)]);
        assert_eq!(
            w.get(fresh)
                .unwrap()
                .state
                .get(crate::game::combat::perception::IS_HOSTILE),
            None
        );
        assert_eq!(call(&mut w, fresh, GET_GROUP_ID, &[O(fresh)]), [I(-1)]);
    }

    /// Any other object takes the group as a plain write (`CCObject::ForScript_SetGroupId` 0x00699FF0): no cache, no queue.
    #[test]
    fn setgroupid_0x0065bb00_another_object_is_a_plain_write() {
        let (mut w, me, _) = hostility_fixture(GROUP_FRIENDLY);
        let area = w.get(me).unwrap().area;
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.get_mut(me).unwrap().creature.perceived.push(p);
        for g in [GROUP_HOSTILE, GROUP_HOSTILE] {
            call(&mut w, me, SET_GROUP_ID, &[O(p), I(g)]);
            assert_eq!(call(&mut w, me, GET_GROUP_ID, &[O(p)]), [I(g)]);
        }
        assert_eq!(
            w.get(p).unwrap().state.get(crate::game::combat::perception::IS_HOSTILE),
            None
        );
        assert!(pending_of(&w, me).is_empty());
    }

    /// An id naming nothing, an area, the module or the party (none an object to `GetObjectById` 0x005D5BE0) is left be
    /// (`JZ` at 0x0065BB46), and the command succeeds.
    #[test]
    fn setgroupid_0x0065bb00_no_object_found_changes_nothing() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        for id in [area, w.module(), w.party()] {
            assert!(call(&mut w, c, SET_GROUP_ID, &[O(id), I(5)]).is_empty());
            assert_eq!(w.get(id).unwrap().state.get("group"), None, "{id}");
        }
        assert!(call(&mut w, c, SET_GROUP_ID, &[O(0x7777_7777), I(5)]).is_empty());
        assert_eq!(w.get(c).unwrap().state.get("group"), None);
    }

    /// `ScriptCommand::SETGROUPID` (0x0065BB00): a failed pop of the object or of the group fails the command (-0x27F,
    /// 0x0065BB16) and writes nothing.
    #[test]
    fn setgroupid_0x0065bb00_a_failed_pop_fails_and_writes_nothing() {
        use crate::scripting::machine::{Machine, Op, Script};
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        for args in [[I(1), I(5)], [O(c), Value::Float(5.0)]] {
            let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
            ops.push(Op::Action {
                command: SET_GROUP_ID,
                args: 2,
            });
            ops.push(Op::Retn);
            let script = std::sync::Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = c;
            assert!(
                machine
                    .run(&script, &mut crate::scripting::commands::Functions::new(&mut w))
                    .is_err()
            );
            assert_eq!(w.get(c).unwrap().state.get("group"), None);
        }
    }

    /// `ScriptCommand::SETREACTIONOVERRIDE` (0x0065BB70) pops the object (0x0065BB7D), then the int (0x0065BB9C): the override
    /// goes to the object named, not the caller, and nothing is pushed.
    #[test]
    fn setreactionoverride_0x0065bb70_pops_the_object_then_the_int() {
        let (mut w, me, other) = hostility_fixture(GROUP_FRIENDLY);
        let left = call(&mut w, me, SET_REACTION_OVERRIDE, &[O(other), I(1)]);
        assert!(left.is_empty(), "{left:?}");
        assert_eq!(w.get(other).unwrap().state.get("reaction_override"), Some(&1));
        assert_eq!(w.get(me).unwrap().state.get("reaction_override"), None);
    }

    /// An override of 1 (+0x3B8 = 1, +0x3BC = 1) makes a creature of another group hostile though the groups are not
    /// (`IsObjectHostile` 0x0064B900).
    #[test]
    fn setreactionoverride_0x0065bb70_one_makes_it_hostile() {
        let (mut w, me, other) = hostility_fixture(GROUP_FRIENDLY);
        assert!(
            !crate::game::combat::hostile_to(&w, me, other),
            "fixture: groups not hostile"
        );
        call(&mut w, me, SET_REACTION_OVERRIDE, &[O(other), I(1)]);
        assert!(crate::game::combat::hostile_to(&w, me, other));
        assert!(crate::game::combat::hostile_to(&w, other, me));
    }

    /// The flag is set whatever the value (0x0065BBB8): an override of 0 makes a creature of a hostile group not hostile.
    #[test]
    fn setreactionoverride_0x0065bb70_zero_makes_it_not_hostile() {
        let (mut w, me, other) = hostility_fixture(GROUP_HOSTILE);
        assert!(
            crate::game::combat::hostile_to(&w, me, other),
            "fixture: groups hostile"
        );
        call(&mut w, me, SET_REACTION_OVERRIDE, &[O(other), I(0)]);
        assert!(!crate::game::combat::hostile_to(&w, me, other));
    }

    /// The value is stored raw (`MOV [EAX+0x3BC], ECX` at 0x0065BBC6): 2 is kept as 2, and not being 1 is not hostile.
    #[test]
    fn setreactionoverride_0x0065bb70_the_value_is_stored_raw() {
        let (mut w, me, other) = hostility_fixture(GROUP_HOSTILE);
        call(&mut w, me, SET_REACTION_OVERRIDE, &[O(other), I(2)]);
        assert_eq!(w.get(other).unwrap().state.get("reaction_override"), Some(&2));
        assert!(!crate::game::combat::hostile_to(&w, me, other));
        assert!(!crate::game::combat::hostile_to_group(&w, GROUP_PC, other));
    }

    /// Each call overwrites +0x3BC: the last override stands.
    #[test]
    fn setreactionoverride_0x0065bb70_the_last_override_stands() {
        let (mut w, me, other) = hostility_fixture(GROUP_FRIENDLY);
        call(&mut w, me, SET_REACTION_OVERRIDE, &[O(other), I(1)]);
        call(&mut w, me, SET_REACTION_OVERRIDE, &[O(other), I(0)]);
        assert!(!crate::game::combat::hostile_to(&w, me, other));
        call(&mut w, me, SET_REACTION_OVERRIDE, &[O(other), I(1)]);
        assert!(crate::game::combat::hostile_to(&w, me, other));
    }

    /// Whatever `GetObjectById` finds takes the override, a placeable as a creature.
    #[test]
    fn setreactionoverride_0x0065bb70_any_object_takes_it() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        call(&mut w, c, SET_REACTION_OVERRIDE, &[O(p), I(3)]);
        assert_eq!(w.get(p).unwrap().state.get("reaction_override"), Some(&3));
    }

    /// Nothing is called after the two stores (0x0065BBCC): no one is queued and no cached IsHostile is written.
    #[test]
    fn setreactionoverride_0x0065bb70_tells_no_one() {
        let (mut w, me, other) = hostility_fixture(GROUP_FRIENDLY);
        call(&mut w, me, SET_REACTION_OVERRIDE, &[O(other), I(1)]);
        assert!(pending_of(&w, me).is_empty());
        assert!(pending_of(&w, other).is_empty());
        for id in [me, other] {
            assert_eq!(
                w.get(id)
                    .unwrap()
                    .state
                    .get(crate::game::combat::perception::IS_HOSTILE),
                None
            );
        }
    }

    /// An id naming nothing, an area, the module or the party (no object to `GetObjectById` 0x005D5BE0) is left be (`JZ` at
    /// 0x0065BBB6), and the command succeeds.
    #[test]
    fn setreactionoverride_0x0065bb70_no_object_found_changes_nothing() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        for id in [area, w.module(), w.party()] {
            assert!(call(&mut w, c, SET_REACTION_OVERRIDE, &[O(id), I(1)]).is_empty());
            assert_eq!(w.get(id).unwrap().state.get("reaction_override"), None, "{id}");
        }
        assert!(call(&mut w, c, SET_REACTION_OVERRIDE, &[O(0x7777_7777), I(1)]).is_empty());
        assert_eq!(w.get(c).unwrap().state.get("reaction_override"), None);
    }

    /// `ScriptCommand::SETREACTIONOVERRIDE` (0x0065BB70): a failed pop of the object or of the int fails the command (-0x27F,
    /// 0x0065BB86) and stores nothing.
    #[test]
    fn setreactionoverride_0x0065bb70_a_failed_pop_fails_and_stores_nothing() {
        use crate::scripting::machine::{Machine, Op, Script};
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        for args in [[I(1), I(1)], [O(c), Value::Float(1.0)]] {
            let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
            ops.push(Op::Action {
                command: SET_REACTION_OVERRIDE,
                args: 2,
            });
            ops.push(Op::Retn);
            let script = std::sync::Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = c;
            assert!(
                machine
                    .run(&script, &mut crate::scripting::commands::Functions::new(&mut w))
                    .is_err()
            );
            assert_eq!(w.get(c).unwrap().state.get("reaction_override"), None);
        }
    }

    /// `ScriptCommand::RESETREACTION` (0x0065BBE0) pops one object (0x0065BBEB) and pushes nothing: the override cleared is
    /// the named object's, not the caller's.
    #[test]
    fn resetreaction_0x0065bbe0_resets_the_named_object() {
        let (mut w, me, other) = hostility_fixture(GROUP_FRIENDLY);
        call(&mut w, me, SET_REACTION_OVERRIDE, &[O(me), I(1)]);
        call(&mut w, me, SET_REACTION_OVERRIDE, &[O(other), I(1)]);
        let left = call(&mut w, me, RESET_REACTION, &[O(other)]);
        assert!(left.is_empty(), "{left:?}");
        assert_eq!(w.get(other).unwrap().state.get("reaction_override"), None);
        assert_eq!(w.get(me).unwrap().state.get("reaction_override"), Some(&1));
    }

    /// The flag cleared (+0x3B8 = 0 at 0x0065BC12): a creature of a group not hostile, overridden hostile, is not hostile.
    #[test]
    fn resetreaction_0x0065bbe0_an_override_of_one_is_undone() {
        let (mut w, me, other) = hostility_fixture(GROUP_FRIENDLY);
        call(&mut w, me, SET_REACTION_OVERRIDE, &[O(other), I(1)]);
        call(&mut w, me, RESET_REACTION, &[O(other)]);
        assert!(!crate::game::combat::hostile_to(&w, me, other));
        assert!(!crate::game::combat::hostile_to_group(&w, GROUP_PC, other));
    }

    /// A creature of a hostile group, overridden not hostile, is hostile again: to the creature and to the group.
    #[test]
    fn resetreaction_0x0065bbe0_an_override_of_zero_is_undone() {
        let (mut w, me, other) = hostility_fixture(GROUP_HOSTILE);
        call(&mut w, me, SET_REACTION_OVERRIDE, &[O(other), I(0)]);
        assert!(!crate::game::combat::hostile_to(&w, me, other), "fixture: overridden");
        call(&mut w, me, RESET_REACTION, &[O(other)]);
        assert!(crate::game::combat::hostile_to(&w, me, other));
        assert!(crate::game::combat::hostile_to_group(&w, GROUP_PC, other));
    }

    /// Both the flag and the value go (0x0065BC12, 0x0065BC18): a later override is set afresh, and a reset of an object with
    /// none changes nothing.
    #[test]
    fn resetreaction_0x0065bbe0_clears_flag_and_value() {
        let (mut w, me, other) = hostility_fixture(GROUP_FRIENDLY);
        call(&mut w, me, RESET_REACTION, &[O(other)]);
        assert_eq!(w.get(other).unwrap().state.get("reaction_override"), None);
        assert!(!crate::game::combat::hostile_to(&w, me, other));
        call(&mut w, me, SET_REACTION_OVERRIDE, &[O(other), I(1)]);
        call(&mut w, me, RESET_REACTION, &[O(other)]);
        call(&mut w, me, SET_REACTION_OVERRIDE, &[O(other), I(1)]);
        assert!(crate::game::combat::hostile_to(&w, me, other));
        call(&mut w, me, RESET_REACTION, &[O(other)]);
        assert_eq!(w.get(other).unwrap().state.get("reaction_override"), None);
    }

    /// Whatever `GetObjectById` finds is reset, a placeable as a creature.
    #[test]
    fn resetreaction_0x0065bbe0_any_object_is_reset() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        call(&mut w, c, SET_REACTION_OVERRIDE, &[O(p), I(1)]);
        call(&mut w, c, RESET_REACTION, &[O(p)]);
        assert_eq!(w.get(p).unwrap().state.get("reaction_override"), None);
    }

    /// Nothing is called after the stores (0x0065BC1E): no one is queued and no cached IsHostile is written.
    #[test]
    fn resetreaction_0x0065bbe0_tells_no_one() {
        let (mut w, me, other) = hostility_fixture(GROUP_HOSTILE);
        call(&mut w, me, SET_REACTION_OVERRIDE, &[O(other), I(0)]);
        call(&mut w, me, RESET_REACTION, &[O(other)]);
        assert!(pending_of(&w, me).is_empty());
        assert!(pending_of(&w, other).is_empty());
        for id in [me, other] {
            assert_eq!(
                w.get(id)
                    .unwrap()
                    .state
                    .get(crate::game::combat::perception::IS_HOSTILE),
                None
            );
        }
    }

    /// An id naming nothing, an area, the module or the party is left be (`JZ` at 0x0065BC10) and the command succeeds;
    /// an object's override elsewhere stays.
    #[test]
    fn resetreaction_0x0065bbe0_no_object_found_changes_nothing() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        call(&mut w, c, SET_REACTION_OVERRIDE, &[O(c), I(1)]);
        for id in [area, w.module(), w.party(), 0x7777_7777] {
            assert!(call(&mut w, c, RESET_REACTION, &[O(id)]).is_empty(), "{id}");
        }
        assert_eq!(w.get(c).unwrap().state.get("reaction_override"), Some(&1));
    }

    /// `ScriptCommand::RESETREACTION` (0x0065BBE0): a failed object pop fails the command (-0x27F, 0x0065BBF4) and clears
    /// nothing.
    #[test]
    fn resetreaction_0x0065bbe0_a_failed_pop_fails_and_clears_nothing() {
        use crate::scripting::machine::{Machine, Op, Script};
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        call(&mut w, c, SET_REACTION_OVERRIDE, &[O(c), I(1)]);
        let ops = vec![
            Op::Const(I(1)),
            Op::Action {
                command: RESET_REACTION,
                args: 1,
            },
            Op::Retn,
        ];
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = c;
        assert!(
            machine
                .run(&script, &mut crate::scripting::commands::Functions::new(&mut w))
                .is_err()
        );
        assert_eq!(w.get(c).unwrap().state.get("reaction_override"), Some(&1));
    }

    /// `ScriptCommand::GETGROUPID` (0x0065BAA0): a failed object pop (`JNZ` 0x0065BAB2 not taken) fails the command (-0x27F,
    /// 0x0065BAB4).
    #[test]
    fn getgroupid_0x0065baa0_a_failed_pop_fails() {
        use crate::scripting::machine::{Machine, Op, Script};
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let ops = vec![
            Op::Const(Value::Float(1.0)),
            Op::Action {
                command: GET_GROUP_ID,
                args: 1,
            },
            Op::Retn,
        ];
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = c;
        assert!(
            machine
                .run(&script, &mut crate::scripting::commands::Functions::new(&mut w))
                .is_err()
        );
    }

    /// `ScriptCommand::SETCREATURERACIALTYPE` (0x0065A600) pops the object first (0x0065A60D) and the int second (0x0065A62C):
    /// the race goes to the creature named by the first argument, not to the caller.
    #[test]
    fn setcreatureracialtype_0x0065a600_pops_the_object_then_the_int() {
        let mut w = World::default();
        let caller = w.add(ObjectType::Creature, "a", "a", w.module(), Vec3::ZERO);
        let c = creature_with_stats(&mut w);
        call(&mut w, caller, SET_CREATURE_RACIAL_TYPE, &[O(c), I(3)]);
        assert_eq!(call(&mut w, caller, GET_CREATURE_RACIAL_TYPE, &[O(c)]), [I(3)]);
        assert_eq!(call(&mut w, caller, GET_CREATURE_RACIAL_TYPE, &[O(caller)]), [I(0)]);
    }

    /// `ScriptCommand::SETCREATURERACIALTYPE` (0x0065A600): a race other than the creature's runs `SetAppearance` (0x006C1400
    /// at 0x0065A67E), which files the creature under LOD class 1 (+0x240 at 0x006C1551).
    #[test]
    fn setcreatureracialtype_0x0065a600_a_new_race_rebuilds_the_model() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        w.get_mut(c).unwrap().lod_class = crate::rendering::model_lod_level::LOD_CLASS_PARTY;
        call(&mut w, c, SET_CREATURE_RACIAL_TYPE, &[O(c), I(3)]);
        assert_eq!(
            w.get(c).unwrap().lod_class,
            crate::rendering::model_lod_level::LOD_CLASS_LEFT
        );
    }

    /// `ScriptCommand::SETCREATURERACIALTYPE` (0x0065A600) hands `SetAppearance` the creature's own appearance (+0x7B0 at
    /// 0x0065A66F), whose row and gender are its own: an unchanged rebuild, so no stuck projectile is let go (0x006C15AA) and
    /// the scripted sound set stays. A new gender, by contrast, is a change and lets them go.
    #[test]
    fn setcreatureracialtype_0x0065a600_the_rebuild_is_unchanged() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        super::set_sound_set(&mut w, c, "ss_scripted", false);
        call(&mut w, c, SET_CREATURE_RACIAL_TYPE, &[O(c), I(3)]);
        assert!(!w.unstuck.contains(&c));
        assert_eq!(super::sound_set(&w, c), "ss_scripted");
        call(
            &mut w,
            c,
            crate::scripting::commands::names::SET_CREATURE_GENDER,
            &[O(c), I(2)],
        );
        assert!(w.unstuck.contains(&c));
    }

    /// `ScriptCommand::SETCREATURERACIALTYPE` (0x0065A600): the race the creature already has (`CMP` at 0x0065A663, `JZ`
    /// 0x0065A665) skips both `SetRacialType` and `SetAppearance`: the LOD class is not touched.
    #[test]
    fn setcreatureracialtype_0x0065a600_the_same_race_does_nothing() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        call(&mut w, c, SET_CREATURE_RACIAL_TYPE, &[O(c), I(3)]);
        w.get_mut(c).unwrap().lod_class = crate::rendering::model_lod_level::LOD_CLASS_PARTY;
        call(&mut w, c, SET_CREATURE_RACIAL_TYPE, &[O(c), I(3)]);
        assert_eq!(
            w.get(c).unwrap().lod_class,
            crate::rendering::model_lod_level::LOD_CLASS_PARTY
        );
        assert_eq!(call(&mut w, c, GET_CREATURE_RACIAL_TYPE, &[O(c)]), [I(3)]);
        // A creature never given a race answers 0 (`GetCreatureRacialType`), so 0 is no change either.
        let d = w.add(ObjectType::Creature, "d", "d", w.module(), Vec3::ZERO);
        w.get_mut(d).unwrap().lod_class = crate::rendering::model_lod_level::LOD_CLASS_PARTY;
        call(&mut w, c, SET_CREATURE_RACIAL_TYPE, &[O(d), I(0)]);
        assert_eq!(
            w.get(d).unwrap().lod_class,
            crate::rendering::model_lod_level::LOD_CLASS_PARTY
        );
    }

    /// `ScriptCommand::SETCREATURERACIALTYPE` (0x0065A600): for a found object that is not a creature, slot +0x10 (0x0065A650)
    /// gives null (`JZ` 0x0065A656): no race is stored on a placeable, an item, an area or the module.
    #[test]
    fn setcreatureracialtype_0x0065a600_an_object_not_a_creature_is_untouched() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
        for o in [p, item, area, w.module()] {
            call(&mut w, c, SET_CREATURE_RACIAL_TYPE, &[O(o), I(3)]);
            assert!(!w.get(o).unwrap().state.contains_key("race"), "{o}");
        }
    }

    /// `ScriptCommand::SETCREATURERACIALTYPE` (0x0065A600): an id `GetGameObjectById` (0x005D5840) does not find (`JZ` at
    /// 0x0065A646) does nothing: a creature destroyed, an id never made, the invalid id; the caller's race is as it was.
    #[test]
    fn setcreatureracialtype_0x0065a600_an_id_naming_nothing_does_nothing() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let gone = w.add(ObjectType::Creature, "g", "g", w.module(), Vec3::ZERO);
        w.destroy(gone);
        for o in [gone, gone + 100, crate::scripting::value::OBJECT_INVALID] {
            assert!(
                call(&mut w, c, SET_CREATURE_RACIAL_TYPE, &[O(o), I(3)]).is_empty(),
                "{o}"
            );
        }
        assert_eq!(call(&mut w, c, GET_CREATURE_RACIAL_TYPE, &[O(c)]), [I(0)]);
    }

    /// `ScriptCommand::SETCREATURERACIALTYPE` (0x0065A600) returns 0 with nothing pushed (0x0065A684): a change, the same race,
    /// an object not a creature and nothing found all leave the stack empty.
    #[test]
    fn setcreatureracialtype_0x0065a600_pushes_nothing() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        for (o, race) in [(c, 3), (c, 3), (p, 3), (crate::scripting::value::OBJECT_INVALID, 3)] {
            assert!(
                call(&mut w, c, SET_CREATURE_RACIAL_TYPE, &[O(o), I(race)]).is_empty(),
                "{o}"
            );
        }
    }

    /// `ScriptCommand::SETCREATURERACIALTYPE` (0x0065A600): a failed pop of the object (`JNZ` 0x0065A614 not taken) or of the int
    /// (`JZ` 0x0065A633) fails the command (-0x27F, 0x0065A616) before anything is found: no race is stored.
    #[test]
    fn setcreatureracialtype_0x0065a600_a_failed_pop_fails_and_stores_nothing() {
        use crate::scripting::machine::{Machine, Op, Script};
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        for args in [[I(1), I(3)], [O(c), Value::Float(3.0)]] {
            let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
            ops.push(Op::Action {
                command: SET_CREATURE_RACIAL_TYPE,
                args: 2,
            });
            ops.push(Op::Retn);
            let script = std::sync::Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = c;
            assert!(
                machine
                    .run(&script, &mut crate::scripting::commands::Functions::new(&mut w))
                    .is_err()
            );
        }
        assert!(!w.get(c).unwrap().state.contains_key("race"));
    }

    /// SetModalAbility (0x00669E80, into `Engine_SetModalAbilityGUI` 0x0071DA90 at 0x00669F0A): on a creature, switch 1 adds
    /// the ability to its modal list and 0 takes it out, as IsModalAbilityActive then reads (the Rage demon's MONSTER_AURA_FIRE).
    #[test]
    fn a_modal_ability_switched_on_and_off() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        assert_eq!(call(&mut w, c, IS_MODAL_ABILITY_ACTIVE, &[O(c), I(90151)]), [I(0)]);
        call(&mut w, c, ENGINE_SET_MODAL_ABILITY_GUI, &[O(c), I(90151), I(1)]);
        assert_eq!(call(&mut w, c, IS_MODAL_ABILITY_ACTIVE, &[O(c), I(90151)]), [I(1)]);
        assert_eq!(call(&mut w, c, IS_MODAL_ABILITY_ACTIVE, &[O(c), I(90152)]), [I(0)]);
        call(&mut w, c, ENGINE_SET_MODAL_ABILITY_GUI, &[O(c), I(90151), I(0)]);
        assert_eq!(call(&mut w, c, IS_MODAL_ABILITY_ACTIVE, &[O(c), I(90151)]), [I(0)]);
    }

    /// SetModalAbility (0x00669E80) hands the switch on to `Engine_SetModalAbilityGUI` (0x0071DA90) as given, which removes
    /// only for 0: any other int, 2 among them, switches the mode on.
    #[test]
    fn set_modal_ability_0x00669e80_any_switch_but_0_is_on() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        call(&mut w, c, ENGINE_SET_MODAL_ABILITY_GUI, &[O(c), I(7), I(2)]);
        assert_eq!(w.get(c).unwrap().creature.modal, [7]);
        call(&mut w, c, ENGINE_SET_MODAL_ABILITY_GUI, &[O(c), I(9), I(-1)]);
        assert_eq!(w.get(c).unwrap().creature.modal, [7, 9]);
    }

    /// The first int popped (into [ESP+8], 0x00669EB6) is the ability and the second ([ESP+4], 0x00669ED0) the switch, pushed
    /// as the callee's first and second arguments (0x00669EFB..0x00669EFC).
    #[test]
    fn set_modal_ability_0x00669e80_pops_the_ability_then_the_switch() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        call(&mut w, c, ENGINE_SET_MODAL_ABILITY_GUI, &[O(c), I(5), I(1)]);
        assert_eq!(w.get(c).unwrap().creature.modal, [5]);
        // Switch 0 for ability 1: ability 1 is not listed, so nothing changes; were the two swapped, the first call would
        // have listed ability 1 and this one would add ability 0.
        call(&mut w, c, ENGINE_SET_MODAL_ABILITY_GUI, &[O(c), I(1), I(0)]);
        assert_eq!(w.get(c).unwrap().creature.modal, [5]);
    }

    /// The object is found by `GetCreatureById` (CALL 0x005D58C0 at 0x00669EE8): a placeable, or an id with no object, is
    /// none and nothing is done (`JZ` at 0x00669EEF): no mode listed and no ability GUI change recorded.
    #[test]
    fn set_modal_ability_0x00669e80_does_nothing_for_an_object_not_a_creature() {
        let mut w = World::default();
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        assert!(call(&mut w, p, ENGINE_SET_MODAL_ABILITY_GUI, &[O(p), I(7), I(1)]).is_empty());
        let o = w.get(p).unwrap();
        assert!(o.creature.modal.is_empty());
        assert!(o.creature.ability_gui.is_empty());
        let none = p + 1000;
        assert!(call(&mut w, p, ENGINE_SET_MODAL_ABILITY_GUI, &[O(none), I(7), I(1)]).is_empty());
        assert!(w.get(none).is_none());
    }

    /// The handler returns 0 with nothing pushed (`XOR EAX, EAX` at 0x00669F0F): the script's stack is left empty, on as off.
    #[test]
    fn set_modal_ability_0x00669e80_pushes_nothing() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        assert!(call(&mut w, c, ENGINE_SET_MODAL_ABILITY_GUI, &[O(c), I(7), I(1)]).is_empty());
        assert!(call(&mut w, c, ENGINE_SET_MODAL_ABILITY_GUI, &[O(c), I(7), I(0)]).is_empty());
    }

    /// IsModalAbilityActive (0x0066DD80) pops the object first (0x0066DDA1), then the ability (0x0066DDC1): a creature whose
    /// stats' list holds the ability answers 1, one whose list does not answers 0.
    #[test]
    fn is_modal_ability_active_pops_the_object_then_the_ability() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        w.get_mut(c).unwrap().creature.modal = vec![7, 9];
        assert_eq!(call(&mut w, c, IS_MODAL_ABILITY_ACTIVE, &[O(c), I(9)]), [I(1)]);
        assert_eq!(call(&mut w, c, IS_MODAL_ABILITY_ACTIVE, &[O(c), I(8)]), [I(0)]);
    }

    /// A creature whose modal list does not hold the ability answers 0 (`VectorContains` 0x008663A0 at 0x0066DDFC answering
    /// 0), with other abilities in the list or with none.
    #[test]
    fn is_modal_ability_active_is_0_for_an_ability_not_in_the_list() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        assert_eq!(call(&mut w, c, IS_MODAL_ABILITY_ACTIVE, &[O(c), I(9)]), [I(0)]);
        w.get_mut(c).unwrap().creature.modal = vec![7, 10];
        assert_eq!(call(&mut w, c, IS_MODAL_ABILITY_ACTIVE, &[O(c), I(9)]), [I(0)]);
    }

    /// The object is found by `GetCreatureById` (CALL 0x005D58C0 at 0x0066DDD5): an object not a creature answers 0
    /// (`JZ` at 0x0066DDDC) whatever its list holds.
    #[test]
    fn is_modal_ability_active_is_0_for_an_object_not_a_creature() {
        let mut w = World::default();
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        w.get_mut(p).unwrap().creature.modal = vec![9];
        assert_eq!(call(&mut w, p, IS_MODAL_ABILITY_ACTIVE, &[O(p), I(9)]), [I(0)]);
    }

    /// An id naming no object answers 0, the answer the handler starts with (`XOR ESI, ESI` at 0x0066DD9F).
    #[test]
    fn is_modal_ability_active_is_0_for_no_object() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        assert_eq!(call(&mut w, c, IS_MODAL_ABILITY_ACTIVE, &[O(c + 1000), I(9)]), [I(0)]);
    }

    /// IsImmortal, Engine_SetImmortal, IsPlot, SetPlot and SetObjectAlwaysVisible (DAOLib
    /// dev/script_commands/objects.md): a placeable's immortal int as stored, a creature's 0 or 1
    /// and 1 in a deathblow; the flags kept as 0 or 1; nothing for an area.
    #[test]
    fn immortal_plot_and_always_visible_flags() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(p), I(5)]);
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(p)]), [I(5)]);
        call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(c), I(5)]);
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(1)]);
        call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(c), I(0)]);
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(0)]);
        w.get_mut(c).unwrap().current = Some(crate::game::commands::CommandData {
            kind: crate::game::commands::DEATHBLOW,
            ..Default::default()
        });
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(1)]);
        for o in [area, w.module()] {
            call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(o), I(1)]);
            call(&mut w, c, SET_PLOT, &[O(o), I(1)]);
            call(&mut w, c, SET_OBJECT_ALWAYS_VISIBLE, &[O(o), I(1)]);
            assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(o)]), [I(0)]);
            assert_eq!(call(&mut w, c, IS_PLOT, &[O(o)]), [I(0)]);
            assert!(w.get(o).unwrap().state.is_empty());
        }
        call(&mut w, c, SET_PLOT, &[O(p), I(9)]);
        assert_eq!(call(&mut w, c, IS_PLOT, &[O(p)]), [I(1)]);
        call(&mut w, c, SET_OBJECT_ALWAYS_VISIBLE, &[O(p), I(9)]);
        assert_eq!(w.get(p).unwrap().state["always_visible"], 1);
    }

    /// SetObjectAlwaysVisible (0x00661C00): on any object `GetObjectById` finds, the int is stored as a flag, any value
    /// other than 0 as 1 (`SETNZ` at 0x00661C55).
    #[test]
    fn setforcevisible_0x00661c00_stores_the_int_as_a_flag_on_any_object() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        for kind in [
            ObjectType::Creature,
            ObjectType::Placeable,
            ObjectType::Item,
            ObjectType::Trigger,
        ] {
            let o = w.add(kind, "o", "o", area, Vec3::ZERO);
            for (v, flag) in [(9, 1), (-1, 1), (1, 1), (0, 0)] {
                call(&mut w, c, SET_OBJECT_ALWAYS_VISIBLE, &[O(o), I(v)]);
                assert_eq!(w.get(o).unwrap().state["always_visible"], flag, "{kind:?} {v}");
            }
        }
    }

    /// SetObjectAlwaysVisible (0x00661C00): each call writes the byte again, so a 0 after a 1 clears it.
    #[test]
    fn setforcevisible_0x00661c00_a_later_call_overwrites_the_flag() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        call(&mut w, c, SET_OBJECT_ALWAYS_VISIBLE, &[O(p), I(1)]);
        assert_eq!(w.get(p).unwrap().state["always_visible"], 1);
        call(&mut w, c, SET_OBJECT_ALWAYS_VISIBLE, &[O(p), I(0)]);
        assert_eq!(w.get(p).unwrap().state["always_visible"], 0);
        call(&mut w, c, SET_OBJECT_ALWAYS_VISIBLE, &[O(p), I(5)]);
        assert_eq!(w.get(p).unwrap().state["always_visible"], 1);
    }

    /// SetObjectAlwaysVisible (0x00661C00): `GetObjectById` (0x005D5BE0) answers null for the module, an area and the party,
    /// and the `JZ` at 0x00661C4F writes nothing.
    #[test]
    fn setforcevisible_0x00661c00_writes_nothing_on_the_module_an_area_or_the_party() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let party = w.add(ObjectType::Party, "party", "party", w.module(), Vec3::ZERO);
        for o in [area, w.module(), party] {
            call(&mut w, c, SET_OBJECT_ALWAYS_VISIBLE, &[O(o), I(1)]);
            assert!(!w.get(o).unwrap().state.contains_key("always_visible"), "{o}");
        }
    }

    /// SetObjectAlwaysVisible (0x00661C00): an id naming nothing writes nothing (`JZ` at 0x00661C4F) and still succeeds
    /// (`XOR EAX, EAX` at 0x00661C5E).
    #[test]
    fn setforcevisible_0x00661c00_an_id_naming_nothing_is_no_error() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let gone = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.destroy(gone);
        for o in [gone, gone + 100, crate::scripting::value::OBJECT_INVALID] {
            assert!(
                call(&mut w, c, SET_OBJECT_ALWAYS_VISIBLE, &[O(o), I(1)]).is_empty(),
                "{o}"
            );
        }
        assert!(!w.get(c).unwrap().state.contains_key("always_visible"));
    }

    /// SetObjectAlwaysVisible (0x00661C00) pops the object first (0x00661C16) and the int after it (0x00661C34), and pushes
    /// nothing.
    #[test]
    fn setforcevisible_0x00661c00_pops_object_then_int_and_pushes_nothing() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        assert!(call(&mut w, c, SET_OBJECT_ALWAYS_VISIBLE, &[O(p), I(1)]).is_empty());
        assert_eq!(w.get(p).unwrap().state["always_visible"], 1);
        assert!(!w.get(c).unwrap().state.contains_key("always_visible"));
    }

    /// A command of the given type, for a creature's list.
    fn command(kind: i32) -> crate::game::commands::CommandData {
        crate::game::commands::CommandData {
            kind,
            ..Default::default()
        }
    }

    /// IsImmortal (0x00659BE0, slot +0x168 at 0x00659C20) on an object not a creature answers the immortal int as stored:
    /// 0 never set, then whatever Engine_SetImmortal gave, not cut to 0 or 1, and a deathblow has no part in it.
    #[test]
    fn is_immortal_0x00659be0_an_object_answers_its_stored_int() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        for kind in [ObjectType::Placeable, ObjectType::Item, ObjectType::Trigger] {
            let o = w.add(kind, "o", "o", area, Vec3::ZERO);
            assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(o)]), [I(0)]);
            for v in [5, -3, 1, 0] {
                call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(o), I(v)]);
                assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(o)]), [I(v)], "{v}");
            }
        }
    }

    /// IsImmortal (0x00659BED, 0x00659C14): an id naming no object pushes 0: one never made, one destroyed after being set
    /// immortal, the invalid id.
    #[test]
    fn is_immortal_0x00659be0_is_0_for_an_id_naming_nothing() {
        let mut w = World::default();
        let c = creature_immortal(&mut w, 1);
        let gone = creature_immortal(&mut w, 1);
        w.destroy(gone);
        for o in [gone, gone + 100, crate::scripting::value::OBJECT_INVALID] {
            assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(o)]), [I(0)], "{o}");
        }
    }

    /// IsImmortal finds its object with `GetObjectById` (0x005D5BE0), null for the module, an area and the party: each pushes
    /// 0 even with an immortal int in its state.
    #[test]
    fn is_immortal_0x00659be0_is_0_for_the_module_an_area_or_the_party() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let party = w.add(ObjectType::Party, "party", "party", w.module(), Vec3::ZERO);
        for o in [w.module(), area, party] {
            w.get_mut(o).unwrap().state.insert("immortal", 5);
            assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(o)]), [I(0)], "{o}");
        }
    }

    /// IsImmortal reads what Engine_SetImmortal last stored (+0x2C0): a creature set immortal and then set to 0 again, with
    /// no deathblow, answers 0; set again, 1.
    #[test]
    fn is_immortal_0x00659be0_follows_the_last_set() {
        let mut w = World::default();
        let c = creature_immortal(&mut w, 7);
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(1)]);
        call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(c), I(0)]);
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(0)]);
        call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(c), I(-1)]);
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(1)]);
    }

    /// A creature in an area, its immortal int set to `immortal` by Engine_SetImmortal.
    fn creature_immortal(w: &mut World, immortal: i32) -> u32 {
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        call(w, c, ENGINE_SET_IMMORTAL, &[O(c), I(immortal)]);
        c
    }

    /// A creature in an area with Health's base 50 (so its total is 50) and its current 30.
    fn health_thirty_of_fifty(w: &mut World) -> u32 {
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let mut f = crate::scripting::commands::Functions::new(w);
        f.set_property(c, crate::game::combat::HEALTH, crate::world::properties::BASE, 50.0);
        f.set_property(c, crate::game::combat::HEALTH, crate::world::properties::CURRENT, 30.0);
        c
    }

    /// Sets the creature's Health current as `SetCreatureProperty` does, and reads it back.
    fn set_health_current(w: &mut World, c: u32, value: f32) -> f32 {
        crate::scripting::commands::Functions::new(w).set_property(
            c,
            crate::game::combat::HEALTH,
            crate::world::properties::CURRENT,
            value,
        );
        crate::world::properties::property_current(w, c, crate::game::combat::HEALTH)
    }

    /// `CCCreature::ForScript_Engine_SetImmortal` (0x006AD130): the int is stored as given (+0x2C0, 0x006AD136). A placeable's
    /// IsImmortal reads back exactly that value; a creature's answers 1 for any non-zero value and 0 for zero.
    #[test]
    fn engine_set_immortal_0x006ad130_stores_the_int_as_given() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        for v in [5, -3, 1, 0] {
            crate::world::creature::set_immortal(&mut w, p, v);
            assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(p)]), [I(v)], "{v}");
            crate::world::creature::set_immortal(&mut w, c, v);
            assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(i32::from(v != 0))], "{v}");
        }
    }

    /// `CCCreature::ForScript_Engine_SetImmortal` (0x006AD130): a non-zero int pushes 1.0 (FLD1 at 0x006AD13E) to Health's
    /// slot +0x30 (`SetMinimumCurrent` 0x0079C490, +0x78), so a later set of its current below 1, zero or negative, leaves it
    /// at 1 (`CreaturePropertyDepletable::SetCurrent` 0x0079C8D0 clamps to the minimum). Any non-zero int counts, not only 1.
    #[test]
    fn engine_set_immortal_0x006ad130_non_zero_keeps_health_at_one_or_more() {
        for v in [1, 7, -1] {
            let mut w = World::default();
            let c = health_thirty_of_fifty(&mut w);
            call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(c), I(v)]);
            assert_eq!(set_health_current(&mut w, c, 0.0), 1.0, "{v}");
            assert_eq!(set_health_current(&mut w, c, -20.0), 1.0, "{v}");
            assert_eq!(set_health_current(&mut w, c, 12.0), 12.0, "{v}");
            assert_eq!(w.health_of(c), 12, "{v}");
        }
    }

    /// `CCCreature::ForScript_Engine_SetImmortal` (0x006AD130): a zero int pushes 0.0 (FLDZ at 0x006AD142) as Health's minimum,
    /// so a creature made immortal and then not immortal again goes down to 0 on a later set.
    #[test]
    fn engine_set_immortal_0x006ad130_zero_puts_health_minimum_back_to_zero() {
        let mut w = World::default();
        let c = health_thirty_of_fifty(&mut w);
        call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(c), I(1)]);
        assert_eq!(set_health_current(&mut w, c, -5.0), 1.0);
        call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(c), I(0)]);
        assert_eq!(set_health_current(&mut w, c, -5.0), 0.0);
        assert_eq!(w.health_of(c), 0);
    }

    /// `CCCreature::ForScript_Engine_SetImmortal` (0x006AD130): `SetMinimumCurrent` (0x0079C490) only stores the minimum
    /// (FSTP [ECX+0x78]); nothing re-clamps the current, so it stays as it was until a later set brings it within the minimum.
    #[test]
    fn engine_set_immortal_0x006ad130_leaves_the_current_health_as_it_is() {
        let mut w = World::default();
        let c = health_thirty_of_fifty(&mut w);
        call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(c), I(1)]);
        assert_eq!(
            crate::world::properties::property_current(&w, c, crate::game::combat::HEALTH),
            30.0
        );
        call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(c), I(0)]);
        assert_eq!(
            crate::world::properties::property_current(&w, c, crate::game::combat::HEALTH),
            30.0
        );
        assert_eq!(w.health_of(c), 30);
    }

    /// `CreaturePropertyDepletable::SetMinimumCurrent` (0x0079C490): only the minimum is stored (`FSTP [ECX + 0x78]` at
    /// 0x0079C494), so a current already below the new minimum of 1 stays below it; only a later set of the current is
    /// clamped up to it.
    #[test]
    fn set_minimum_current_0x0079c490_a_current_below_the_new_minimum_stays_until_set() {
        let mut w = World::default();
        let c = health_thirty_of_fifty(&mut w);
        assert_eq!(set_health_current(&mut w, c, 0.0), 0.0);
        call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(c), I(1)]);
        assert_eq!(
            crate::world::properties::property_current(&w, c, crate::game::combat::HEALTH),
            0.0
        );
        assert_eq!(set_health_current(&mut w, c, 0.0), 1.0);
    }

    /// Runs Engine_SetImmortal with `args` as a script's ACTION does; whether the run failed.
    fn set_immortal_fails(w: &mut World, caller: u32, args: &[Value]) -> bool {
        use crate::scripting::machine::{Machine, Op, Script};
        let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: ENGINE_SET_IMMORTAL,
            args: args.len() as u8,
        });
        ops.push(Op::Retn);
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = caller;
        machine
            .run(&script, &mut crate::scripting::commands::Functions::new(w))
            .is_err()
    }

    /// The immortal int an object holds, 0 where none was stored.
    fn stored_immortal(w: &World, o: u32) -> i32 {
        w.get(o).unwrap().state.get("immortal").copied().unwrap_or(0)
    }

    /// `ScriptCommand::SETIMMORTAL` (0x00659C50) pops the object first (0x00659C5D) and the int second (0x00659C7C), so the
    /// value goes to the object named by the first argument, not to the caller running the script.
    #[test]
    fn setimmortal_0x00659c50_pops_the_object_then_the_int() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(p), I(5)]);
        assert_eq!(stored_immortal(&w, p), 5);
        assert_eq!(stored_immortal(&w, c), 0);
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(0)]);
    }

    /// `ScriptCommand::SETIMMORTAL` (0x00659C50): on a found object that is not a creature, slot +0x16C (0x00659CAF) stores the
    /// int as given, so IsImmortal reads back exactly that value, not cut to 0 or 1.
    #[test]
    fn setimmortal_0x00659c50_an_object_stores_the_int_as_given() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        for kind in [ObjectType::Placeable, ObjectType::Item] {
            let o = w.add(kind, "o", "o", area, Vec3::ZERO);
            for v in [5, -3, 1] {
                call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(o), I(v)]);
                assert_eq!(stored_immortal(&w, o), v, "{v}");
                assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(o)]), [I(v)], "{v}");
            }
        }
    }

    /// `ScriptCommand::SETIMMORTAL` (0x00659C50) on a creature (slot +0x16C, 0x006AD130): a non-zero int makes it immortal
    /// (IsImmortal 1) and its Health's minimum 1, so a set of its current to 0 stops at 1; zero clears both, and the same set
    /// then takes it to 0.
    #[test]
    fn setimmortal_0x00659c50_a_creature_is_made_immortal_or_mortal() {
        let mut w = World::default();
        let c = health_thirty_of_fifty(&mut w);
        call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(c), I(3)]);
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(1)]);
        assert_eq!(set_health_current(&mut w, c, 0.0), 1.0);
        call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(c), I(0)]);
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(0)]);
        assert_eq!(set_health_current(&mut w, c, 0.0), 0.0);
    }

    /// `ScriptCommand::SETIMMORTAL` (0x00659C50): an id `GetObjectById` (0x005D5BE0) does not find skips the call (`JZ` at
    /// 0x00659C99): the module, an area and the party keep no state, and an id naming nothing (destroyed, never made, the
    /// invalid id) changes no other object.
    #[test]
    fn setimmortal_0x00659c50_an_id_not_found_stores_nothing() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let party = w.add(ObjectType::Party, "party", "party", w.module(), Vec3::ZERO);
        for o in [w.module(), area, party] {
            call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(o), I(1)]);
            assert!(w.get(o).unwrap().state.is_empty(), "{o}");
        }
        let gone = w.add(ObjectType::Placeable, "g", "g", area, Vec3::ZERO);
        w.destroy(gone);
        for o in [gone, gone + 100, crate::scripting::value::OBJECT_INVALID] {
            assert!(call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(o), I(1)]).is_empty(), "{o}");
        }
        assert_eq!(stored_immortal(&w, c), 0);
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(0)]);
    }

    /// `ScriptCommand::SETIMMORTAL` (0x00659C50) returns 0 with nothing pushed (0x00659CB1), whether the object is found or
    /// not: the stack is left empty.
    #[test]
    fn setimmortal_0x00659c50_pushes_nothing() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        for o in [c, p, area, crate::scripting::value::OBJECT_INVALID] {
            assert!(call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(o), I(1)]).is_empty(), "{o}");
        }
    }

    /// `ScriptCommand::SETIMMORTAL` (0x00659C50): a failed pop of the object (0x00659C64) or of the int (0x00659C83) fails the
    /// command (-639, 0x00659C66) before anything is found, so nothing is stored.
    #[test]
    fn setimmortal_0x00659c50_a_failed_pop_fails_and_stores_nothing() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        assert!(set_immortal_fails(&mut w, c, &[I(1), I(1)]));
        assert!(set_immortal_fails(&mut w, c, &[O(p), Value::Float(1.0)]));
        assert!(set_immortal_fails(&mut w, c, &[O(c), Value::Float(1.0)]));
        assert_eq!(stored_immortal(&w, p), 0);
        assert_eq!(stored_immortal(&w, c), 0);
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(0)]);
    }

    /// `ScriptCommand::SETIMMORTAL` (0x00659C50): each call stores over the last, so 5 then 0 leaves a placeable 0, and a
    /// creature set 1 then 0 is mortal again.
    #[test]
    fn setimmortal_0x00659c50_a_later_call_replaces_the_earlier() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(p), I(5)]);
        call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(p), I(0)]);
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(p)]), [I(0)]);
        call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(c), I(1)]);
        call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(c), I(0)]);
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(0)]);
    }

    /// Health's minimum (+0x78) is 0 until `CCCreature::ForScript_Engine_SetImmortal` (0x006AD130) sets it: a creature never
    /// made immortal goes down to 0, not below, on a set of a negative current.
    #[test]
    fn engine_set_immortal_0x006ad130_never_called_leaves_the_minimum_zero() {
        let mut w = World::default();
        let c = health_thirty_of_fifty(&mut w);
        assert_eq!(set_health_current(&mut w, c, -8.0), 0.0);
        assert_eq!(w.health_of(c), 0);
    }

    /// Fixture: the attribute Health regenerates by out of combat (properties.gda's NonCombatEffect).
    const HEALTH_REGEN: i32 = 14;
    /// Fixture: the attribute mana or stamina regenerates by out of combat.
    const MANA_REGEN: i32 = 15;

    /// A world whose properties table has Health and mana or stamina as depletables (0 to 1000, no engine link) regenerating
    /// out of combat by HEALTH_REGEN and MANA_REGEN, and a creature in the hero's area with Health 10 of 50, mana 5 of 30,
    /// HEALTH_REGEN 4 and MANA_REGEN 2.
    fn regenerating_creature() -> (World, u32) {
        use crate::world::properties::{BASE, CURRENT, Kind, Row, Rows};
        let row = |kind, regen| Row {
            kind,
            min: 0.0,
            max: 1000.0,
            link: 0,
            regen,
            regen_combat: 0,
        };
        let mut rows = Rows::new();
        rows.insert(crate::game::combat::HEALTH, row(Kind::Depletable, HEALTH_REGEN));
        rows.insert(crate::game::combat::MANA_STAMINA, row(Kind::Depletable, MANA_REGEN));
        rows.insert(HEALTH_REGEN, row(Kind::Attribute, 0));
        rows.insert(MANA_REGEN, row(Kind::Attribute, 0));
        let mut w = World {
            property_rows: Some(std::sync::Arc::new(rows)),
            ..Default::default()
        };
        // The hero in the same area: a creature in no AI level list is not updated (creature_update.rs).
        let (hero, module) = (w.hero(), w.module());
        w.get_mut(hero).unwrap().area = module;
        let c = w.add(ObjectType::Creature, "c", "c", module, Vec3::ZERO);
        let mut f = crate::scripting::commands::Functions::new(&mut w);
        f.set_property(c, crate::game::combat::HEALTH, BASE, 50.0);
        f.set_property(c, crate::game::combat::HEALTH, CURRENT, 10.0);
        f.set_property(c, crate::game::combat::MANA_STAMINA, BASE, 30.0);
        f.set_property(c, crate::game::combat::MANA_STAMINA, CURRENT, 5.0);
        f.set_property(c, HEALTH_REGEN, BASE, 4.0);
        f.set_property(c, MANA_REGEN, BASE, 2.0);
        (w, c)
    }

    /// One regeneration pass of 3.1 s, past the 3 s period out of combat, so one step runs.
    fn regenerate_step(w: &mut World) {
        crate::world::properties::regenerate(&mut crate::scripting::commands::Functions::new(w), 3.1);
    }

    fn current(w: &World, c: u32, property: i32) -> f32 {
        crate::world::properties::property_current(w, c, property)
    }

    /// `CCCreature::ForScript_SetPlot` (0x006AD1A0): the flag `ScriptCommand::SETPLOT` (0x00659B70) hands it, the int != 0
    /// (SETNZ at 0x00659BC5), is stored (+0x2C4, 0x006AD1A5): IsPlot answers 1 after any non-zero int and 0 after 0.
    #[test]
    fn set_plot_0x006ad1a0_stores_the_flag() {
        let (mut w, c) = regenerating_creature();
        for (v, plot) in [(3, 1), (0, 0), (1, 1), (-2, 1), (0, 0)] {
            call(&mut w, c, SET_PLOT, &[O(c), I(v)]);
            assert_eq!(call(&mut w, c, IS_PLOT, &[O(c)]), [I(plot)], "{v}");
        }
    }

    /// `CCCreature::ForScript_SetPlot` (0x006AD1A0): a true flag calls Health's slot +0x38, `SetRegenerationParameter(2, 1)`
    /// (0x0079C4D0, kind 2 storing +0x74), and the regeneration step (`CreaturePropertyDepletable::Regenerate` 0x0079CAD0,
    /// CMP [ESI+0x74] at 0x0079CADA) leaves Health's current where it is, step after step.
    #[test]
    fn set_plot_0x006ad1a0_true_holds_health_regeneration() {
        let (mut w, c) = regenerating_creature();
        call(&mut w, c, SET_PLOT, &[O(c), I(1)]);
        for _ in 0..3 {
            regenerate_step(&mut w);
            assert_eq!(current(&w, c, crate::game::combat::HEALTH), 10.0);
        }
    }

    /// `SetRegenerationParameter` (0x0079C4D0) kind 2 stores `value != 0` (CMP/SETNZ at 0x0079C4F6-0x0079C4FE): a plot flag
    /// set from any non-zero int, not only 1, holds Health's regeneration.
    #[test]
    fn set_regeneration_parameter_0x0079c4d0_any_non_zero_flag_holds_health() {
        for v in [3, -2] {
            let (mut w, c) = regenerating_creature();
            call(&mut w, c, SET_PLOT, &[O(c), I(v)]);
            regenerate_step(&mut w);
            assert_eq!(current(&w, c, crate::game::combat::HEALTH), 10.0, "{v}");
        }
    }

    /// `CCCreature::ForScript_SetPlot` (0x006AD1A0): a false flag calls `SetRegenerationParameter(2, 0)` (0x0079C4D0 stores
    /// 0 at +0x74), so a creature made plot and then not plot regenerates Health again, by its regeneration property's total.
    #[test]
    fn set_plot_0x006ad1a0_false_lets_health_regenerate_again() {
        let (mut w, c) = regenerating_creature();
        call(&mut w, c, SET_PLOT, &[O(c), I(1)]);
        regenerate_step(&mut w);
        assert_eq!(current(&w, c, crate::game::combat::HEALTH), 10.0);
        call(&mut w, c, SET_PLOT, &[O(c), I(0)]);
        regenerate_step(&mut w);
        assert_eq!(current(&w, c, crate::game::combat::HEALTH), 14.0);
    }

    /// `CCCreature::ForScript_SetPlot` (0x006AD1A0) flags Health alone (`GetProperty(7)`, PUSH 0x7 at 0x006AD1E3): on a plot
    /// creature mana or stamina keeps regenerating while Health holds.
    #[test]
    fn set_plot_0x006ad1a0_holds_only_health() {
        let (mut w, c) = regenerating_creature();
        call(&mut w, c, SET_PLOT, &[O(c), I(1)]);
        regenerate_step(&mut w);
        assert_eq!(current(&w, c, crate::game::combat::HEALTH), 10.0);
        assert_eq!(current(&w, c, crate::game::combat::MANA_STAMINA), 7.0);
    }

    /// `CCCreature::IsImmortal` (0x006A3750): a non-zero immortal int (+0x2C0, 0x006A375E) makes a creature immortal,
    /// answered 1 (0x006A376F), not the stored value, whatever its list holds: empty, another command under way or queued.
    #[test]
    fn is_immortal_a_creature_set_immortal_answers_one_whatever_its_commands() {
        let mut w = World::default();
        let c = creature_immortal(&mut w, 5);
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(1)]);
        w.get_mut(c)
            .unwrap()
            .commands
            .push_back(command(crate::game::commands::WAIT));
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(1)]);
        w.get_mut(c).unwrap().current = Some(command(crate::game::commands::ATTACK));
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(1)]);
    }

    /// `CCCreature::IsImmortal` (0x006A3750): a creature with immortal 0 whose command under way is a deathblow
    /// (COMMAND_TYPE_DEATHBLOW, 0x006A3758) is immortal.
    #[test]
    fn is_immortal_a_creature_in_a_deathblow_is_immortal() {
        let mut w = World::default();
        let c = creature_immortal(&mut w, 0);
        w.get_mut(c).unwrap().current = Some(command(crate::game::commands::DEATHBLOW));
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(1)]);
    }

    /// `CCCreature::IsImmortal` (0x006A3750) reads `GetCurrentCommandType` (0x0073C600), the command under way alone (the
    /// `CurrentActionQueue`'s first word, +0x2DC): with no command begun, a deathblow queued next leaves an immortal-0
    /// creature mortal.
    #[test]
    fn is_immortal_a_deathblow_queued_next_does_not_count() {
        let mut w = World::default();
        let c = creature_immortal(&mut w, 0);
        w.get_mut(c)
            .unwrap()
            .commands
            .push_back(command(crate::game::commands::DEATHBLOW));
        w.get_mut(c)
            .unwrap()
            .commands
            .push_back(command(crate::game::commands::WAIT));
        assert!(w.get(c).unwrap().current.is_none());
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(0)]);
    }

    /// `CCCreature::IsImmortal` (0x006A3750): immortal 0 and a head command that is no deathblow, or an empty list
    /// (`GetCurrentCommandType` 0 at 0x0073C611), answer 0 (0x006A376C).
    #[test]
    fn is_immortal_a_mortal_creature_without_a_deathblow_answers_zero() {
        let mut w = World::default();
        let c = creature_immortal(&mut w, 0);
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(0)]);
        w.get_mut(c)
            .unwrap()
            .commands
            .push_back(command(crate::game::commands::WAIT));
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(0)]);
        w.get_mut(c).unwrap().current = Some(command(crate::game::commands::ATTACK));
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(0)]);
    }

    /// `CCCreature::IsImmortal` (0x006A3750): only the head of the list counts, so a deathblow queued behind a command
    /// under way, or behind another queued one, leaves an immortal-0 creature mortal.
    #[test]
    fn is_immortal_a_deathblow_behind_the_head_does_not_count() {
        let mut w = World::default();
        let c = creature_immortal(&mut w, 0);
        w.get_mut(c)
            .unwrap()
            .commands
            .push_back(command(crate::game::commands::WAIT));
        w.get_mut(c)
            .unwrap()
            .commands
            .push_back(command(crate::game::commands::DEATHBLOW));
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(0)]);
        w.get_mut(c).unwrap().commands.pop_front();
        w.get_mut(c).unwrap().current = Some(command(crate::game::commands::ATTACK));
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(0)]);
    }

    /// `CCObject::ForScript_SetPlot` (0x00699FD0): the flag goes into the object's plot byte (+0x2C4), which IsPlot
    /// (0x00659B10) reads back: a placeable, a trigger and an item set plot answer 1.
    #[test]
    fn for_script_set_plot_is_read_back_by_is_plot() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        for kind in [ObjectType::Placeable, ObjectType::Trigger, ObjectType::Item] {
            let o = w.add(kind, "o", "o", area, Vec3::ZERO);
            assert_eq!(call(&mut w, c, IS_PLOT, &[O(o)]), [I(0)]);
            call(&mut w, c, SET_PLOT, &[O(o), I(1)]);
            assert_eq!(call(&mut w, c, IS_PLOT, &[O(o)]), [I(1)]);
        }
    }

    /// `CCObject::ForScript_SetPlot` (0x00699FD0) is a single byte store: setting 0 on a plot object makes IsPlot answer
    /// 0 again, and nothing else of the object changes.
    #[test]
    fn for_script_set_plot_replaces_the_flag_and_nothing_else() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        call(&mut w, c, SET_PLOT, &[O(p), I(1)]);
        let mut before = w.get(p).unwrap().state.clone();
        call(&mut w, c, SET_PLOT, &[O(p), I(0)]);
        assert_eq!(call(&mut w, c, IS_PLOT, &[O(p)]), [I(0)]);
        before.insert("plot", 0);
        assert_eq!(w.get(p).unwrap().state, before);
        call(&mut w, c, SET_PLOT, &[O(p), I(1)]);
        assert_eq!(call(&mut w, c, IS_PLOT, &[O(p)]), [I(1)]);
    }

    /// SetPlot (0x00659B70) hands slot +0x164 the int != 0 (SETNZ at 0x00659BC5): on a placeable or an item any non-zero
    /// int, negative or large, stores 1, and 0 stores 0.
    #[test]
    fn set_plot_0x00659b70_takes_the_int_as_a_flag() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        for kind in [ObjectType::Placeable, ObjectType::Item] {
            let o = w.add(kind, "o", "o", area, Vec3::ZERO);
            for (v, plot) in [(7, 1), (0, 0), (-1, 1), (256, 1), (0, 0)] {
                call(&mut w, c, SET_PLOT, &[O(o), I(v)]);
                assert_eq!(w.get(o).unwrap().state.get("plot"), Some(&plot), "{v}");
                assert_eq!(call(&mut w, c, IS_PLOT, &[O(o)]), [I(plot)], "{v}");
            }
        }
    }

    /// SetPlot finds its object with `GetObjectById` (0x005D5BE0, null for the module, an area and the party; the JZ at
    /// 0x00659BB6): none of the three is set, its state left empty, and IsPlot answers 0.
    #[test]
    fn set_plot_0x00659b70_sets_nothing_on_the_module_an_area_or_the_party() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let party = w.add(ObjectType::Party, "party", "party", w.module(), Vec3::ZERO);
        for o in [w.module(), area, party] {
            let before = w.get(o).unwrap().state.clone();
            call(&mut w, c, SET_PLOT, &[O(o), I(1)]);
            assert_eq!(w.get(o).unwrap().state, before, "{o}");
            assert_eq!(call(&mut w, c, IS_PLOT, &[O(o)]), [I(0)], "{o}");
        }
    }

    /// SetPlot on an id naming no object does nothing and the command succeeds (0x00659BCD): no object is touched, and
    /// like any call it pushes nothing.
    #[test]
    fn set_plot_0x00659b70_on_an_id_naming_nothing_does_nothing_and_pushes_nothing() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let states = |w: &World| [c, p].map(|o| w.get(o).unwrap().state.clone());
        let before = states(&w);
        for o in [p + 100, crate::scripting::value::OBJECT_INVALID] {
            assert!(call(&mut w, c, SET_PLOT, &[O(o), I(1)]).is_empty(), "{o}");
        }
        assert_eq!(states(&w), before);
        assert!(
            call(&mut w, c, SET_PLOT, &[O(p), I(1)]).is_empty(),
            "a found object: nothing pushed either"
        );
    }

    /// IsPlot (0x00659B10, 0x00659B43): the plot byte as it stands, whoever set it: a template's Plot loaded into the state
    /// answers 1 without SetPlot, and an object with none answers 0.
    #[test]
    fn is_plot_0x00659b10_reads_the_objects_plot_byte() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let loaded = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.get_mut(loaded).unwrap().state.insert("plot", 1);
        let plain = w.add(ObjectType::Placeable, "q", "q", area, Vec3::ZERO);
        assert_eq!(call(&mut w, c, IS_PLOT, &[O(loaded)]), [I(1)]);
        assert_eq!(call(&mut w, c, IS_PLOT, &[O(plain)]), [I(0)]);
    }

    /// IsPlot (0x00659B10): a creature's plot byte is read as any object's, 1 set and 0 not, and only its own.
    #[test]
    fn is_plot_0x00659b10_reads_a_creatures_byte_too() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let other = w.add(ObjectType::Creature, "d", "d", area, Vec3::ZERO);
        assert_eq!(call(&mut w, c, IS_PLOT, &[O(c)]), [I(0)]);
        call(&mut w, c, SET_PLOT, &[O(c), I(1)]);
        assert_eq!(call(&mut w, c, IS_PLOT, &[O(c)]), [I(1)]);
        assert_eq!(call(&mut w, c, IS_PLOT, &[O(other)]), [I(0)], "another creature's byte");
    }

    /// IsPlot (0x00659B38, 0x00659B41): an id naming no object pushes 0: one never made, one destroyed, the invalid id.
    #[test]
    fn is_plot_0x00659b10_is_0_for_an_id_naming_nothing() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let gone = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        call(&mut w, c, SET_PLOT, &[O(gone), I(1)]);
        w.destroy(gone);
        for o in [gone, gone + 100, crate::scripting::value::OBJECT_INVALID] {
            assert_eq!(call(&mut w, c, IS_PLOT, &[O(o)]), [I(0)], "{o}");
        }
    }

    /// IsPlot finds its object with `GetObjectById` (0x005D5BE0, CALL at 0x00659B3A), null for the module, an area and the
    /// party: each pushes 0 even with a plot flag in its state.
    #[test]
    fn is_plot_0x00659b10_is_0_for_the_module_an_area_or_the_party() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let party = w.add(ObjectType::Party, "party", "party", w.module(), Vec3::ZERO);
        for o in [w.module(), area, party] {
            w.get_mut(o).unwrap().state.insert("plot", 1);
            assert_eq!(call(&mut w, c, IS_PLOT, &[O(o)]), [I(0)], "{o}");
        }
    }

    /// A save's immortal flag is put back without Health's minimum (seen in the original): a health set to 0 stays 0,
    /// where after `Engine_SetImmortal(1)` it stops at 1.
    #[test]
    fn a_restored_immortal_keeps_no_health_minimum() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        super::restore_immortal(&mut w, c, 1);
        assert_eq!(call(&mut w, c, IS_IMMORTAL, &[O(c)]), [I(1)]);
        call(
            &mut w,
            c,
            SET_CREATURE_PROPERTY,
            &[O(c), I(crate::game::combat::HEALTH), Value::Float(0.0), I(3)],
        );
        assert_eq!(crate::world::properties::health_of(&w, c), 0);
        call(&mut w, c, ENGINE_SET_IMMORTAL, &[O(c), I(1)]);
        call(
            &mut w,
            c,
            SET_CREATURE_PROPERTY,
            &[O(c), I(crate::game::combat::HEALTH), Value::Float(0.0), I(3)],
        );
        assert_eq!(crate::world::properties::health_of(&w, c), 1);
    }

    #[test]
    fn an_inactive_object_found_by_its_tag_only() {
        // GetNearestObjectByTag (435) finds an inactive object with the tag (the exe's filter:
        // bhm000pt_tranquility shows the inactive bookcase_2 it finds); GetNearestObject (433)
        // finds active ones only.
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let me = w.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
        let case = w.add(ObjectType::Placeable, "bookcase_2", "b", area, Vec3::new(3.0, 0.0, 0.0));
        w.get_mut(case).unwrap().active = false;
        let by_tag = |w: &mut World| {
            let args = [O(me), Value::String("bookcase_2".into()), I(-1), I(1), I(0), I(0), I(0)];
            call(w, me, GET_NEAREST_OBJECT_BY_TAG, &args)
        };
        assert_eq!(by_tag(&mut w), [Value::array(0x43, vec![O(case)])]);
        let any = call(&mut w, me, GET_NEAREST_OBJECT, &[O(me), I(-1), I(5), I(0), I(0), I(0)]);
        assert_eq!(any, [Value::array(0x43, vec![])]);
    }

    #[test]
    fn class_ranks_reaction_and_tracking() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let hero = w.hero();
        // Ranks by class.
        call(&mut w, c, SET_CLASS_RANK, &[O(c), I(2), I(5)]);
        assert_eq!(call(&mut w, c, GET_CLASS_RANK, &[O(c), I(2)]), [I(5)]);
        assert_eq!(call(&mut w, c, GET_CLASS_RANK, &[O(c), I(1)]), [I(0)]);
        // A rank of 0 takes the class off; a placeable keeps no classes.
        call(&mut w, c, SET_CLASS_RANK, &[O(c), I(2), I(0)]);
        assert!(w.get(c).unwrap().creature.class_ranks.is_empty());
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        call(&mut w, c, SET_CLASS_RANK, &[O(p), I(2), I(5)]);
        assert_eq!(call(&mut w, c, GET_CLASS_RANK, &[O(p), I(2)]), [I(0)]);
        // Of another group (2, friendly: not hostile to the player's), overridden hostile, then
        // reset to its group's. Within the hero's own group an override counts for nothing.
        call(&mut w, c, SET_GROUP_ID, &[O(c), I(2)]);
        call(&mut w, c, SET_REACTION_OVERRIDE, &[O(c), I(1)]);
        assert!(crate::game::combat::hostile_to(&w, hero, c));
        call(&mut w, c, RESET_REACTION, &[O(c)]);
        assert!(!crate::game::combat::hostile_to(&w, hero, c));
        call(&mut w, c, SET_GROUP_ID, &[O(c), I(0)]);
        call(&mut w, c, SET_REACTION_OVERRIDE, &[O(c), I(1)]);
        assert!(!crate::game::combat::hostile_to(&w, hero, c));
        // Trackable until a script says not.
        assert_eq!(call(&mut w, c, GET_CREATURE_CAN_BE_TRACKED, &[O(c)]), [I(1)]);
        call(&mut w, c, SET_CREATURE_CAN_BE_TRACKED, &[O(c), I(0)]);
        assert_eq!(call(&mut w, c, GET_CREATURE_CAN_BE_TRACKED, &[O(c)]), [I(0)]);
    }

    /// `CCObject::GetObjectInteractive` (0x0069A020) answers the object's interactive byte (+0x42C) as it stands: the
    /// constructor's 1 (0x00699670) on any object not yet set, a creature or a placeable alike, then what was last set.
    #[test]
    fn get_object_interactive_0x0069a020_answers_the_flag_last_set_default_1() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        for o in [c, p] {
            assert_eq!(call(&mut w, c, GET_OBJECT_INTERACTIVE, &[O(o)]), [I(1)]);
            call(&mut w, c, SET_OBJECT_INTERACTIVE, &[O(o), I(0)]);
            assert_eq!(call(&mut w, c, GET_OBJECT_INTERACTIVE, &[O(o)]), [I(0)]);
            call(&mut w, c, SET_OBJECT_INTERACTIVE, &[O(o), I(1)]);
            assert_eq!(call(&mut w, c, GET_OBJECT_INTERACTIVE, &[O(o)]), [I(1)]);
        }
        // Setting one object's flag leaves another's at its own.
        call(&mut w, c, SET_OBJECT_INTERACTIVE, &[O(p), I(0)]);
        assert_eq!(call(&mut w, c, GET_OBJECT_INTERACTIVE, &[O(c)]), [I(1)]);
    }

    /// `ScriptCommand::SetObjectProperty` (0x0066BE50), case 0x2A4: the byte is whether the int is not 0 (`SETNZ` at
    /// 0x0066C172), so any non-zero reads back as 1.
    #[test]
    fn set_object_property_0x0066be50_set_object_interactive_stores_a_flag() {
        let mut w = World::default();
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        call(&mut w, p, SET_OBJECT_INTERACTIVE, &[O(p), I(5)]);
        assert_eq!(call(&mut w, p, GET_OBJECT_INTERACTIVE, &[O(p)]), [I(1)]);
        call(&mut w, p, SET_OBJECT_INTERACTIVE, &[O(p), I(-3)]);
        assert_eq!(w.get(p).unwrap().state.get("interactive"), Some(&1));
    }

    /// An id `GetObjectById` (0x005D5BE0, `JZ` at 0x0066BEA9) does not answer, an area, the module or the party, is
    /// given nothing by any case.
    #[test]
    fn set_object_property_0x0066be50_an_area_the_module_or_the_party_is_set_nothing() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        for o in [area, w.module(), w.party()] {
            call(&mut w, c, SET_OBJECT_INTERACTIVE, &[O(o), I(0)]);
            call(&mut w, c, SET_CREATURE_CAN_BE_TRACKED, &[O(o), I(0)]);
            let held = |key: &str| w.get(o).and_then(|x| x.state.get(key).copied());
            assert_eq!(held("interactive"), None, "{o}");
            assert_eq!(held("can_be_tracked"), None, "{o}");
        }
    }

    /// Cases 0x282 (statue), 0x283 (ghost), 0x2F6 (stealth), 0x2FC (tracked) and 0x32D (can use item) are the creature cast's
    /// alone (slot 0x10 at 0x0066BEB8): on a placeable or an item they fall through to cases that do not take them, store
    /// nothing, and the script goes on.
    #[test]
    fn set_object_property_0x0066be50_creature_cases_store_nothing_on_another_object() {
        use crate::scripting::commands::names::{SET_CAN_USE_ITEM, SET_CREATURE_IS_GHOST, SET_STEALTH_ENABLED};
        let mut w = World::default();
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        let i = w.add(ObjectType::Item, "i", "i", w.module(), Vec3::ZERO);
        for o in [p, i] {
            for (command, key) in [
                (SET_CREATURE_IS_STATUE, "statue"),
                (SET_CREATURE_IS_GHOST, "ghost"),
                (SET_STEALTH_ENABLED, "stealth"),
                (SET_CREATURE_CAN_BE_TRACKED, "can_be_tracked"),
                (SET_CAN_USE_ITEM, "can_use_item"),
            ] {
                assert!(call(&mut w, p, command, &[O(o), I(5)]).is_empty(), "{key}");
                assert_eq!(w.get(o).unwrap().state.get(key), None, "{key}");
            }
        }
    }

    /// On a creature, the ghost (0x283, `PUSH EDX` at 0x0066BF76), the stealth (0x2F6, 0x0066BFA8), the tracked int (0x2FC,
    /// +0xB94 at 0x0066BFF7) and the can-use int (0x32D, +0xC70 at 0x0066C00C) are kept whole; the statue (0x282) as whether
    /// the int is not 0 (`SETNZ` at 0x0066BF90).
    #[test]
    fn set_object_property_0x0066be50_a_creatures_ints_are_kept_whole_and_the_statue_as_a_flag() {
        use crate::scripting::commands::names::{SET_CAN_USE_ITEM, SET_CREATURE_IS_GHOST, SET_STEALTH_ENABLED};
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        for (command, key, kept) in [
            (SET_CREATURE_IS_GHOST, "ghost", 5),
            (SET_STEALTH_ENABLED, "stealth", 5),
            (SET_CREATURE_CAN_BE_TRACKED, "can_be_tracked", 5),
            (SET_CAN_USE_ITEM, "can_use_item", 5),
            (SET_CREATURE_IS_STATUE, "statue", 1),
        ] {
            call(&mut w, c, command, &[O(c), I(5)]);
            assert_eq!(w.get(c).unwrap().state.get(key), Some(&kept), "{key}");
        }
    }

    /// `CCObject::SetObjectInteractive` (0x0069BA70): after the byte, a living creature's slot 0x94
    /// (`ShouldShowInteractiveEffect` 0x006BA840: dead, interactive and with loot) answers no, so its innate type 2 effects
    /// are removed (0x0069B830 at 0x0069BA96), even when it is made interactive.
    #[test]
    fn set_object_interactive_0x0069ba70_strips_the_sparkle_where_none_is_shown() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        crate::test_support::set_health(&mut w, c, 10.0);
        w.set_money(c, 10);
        for on in [1, 0] {
            w.get_mut(c).unwrap().effects = vec![crate::game::effects::EffectData {
                id: 1,
                kind: crate::game::combat::INTERACTIVE_EFFECT_TYPE,
                duration_type: crate::game::effects::DURATION_INNATE,
                ..Default::default()
            }]
            .into();
            call(&mut w, c, SET_OBJECT_INTERACTIVE, &[O(c), I(on)]);
            assert!(w.get(c).unwrap().effects.iter().all(|e| e.invalid), "{on}");
        }
    }

    /// A dead creature with loot shows the sparkle while interactive: made interactive it is given one innate type 2 effect
    /// (`AddInteractiveEffect` 0x0069B900 at 0x0069BA8D), made not interactive it loses it.
    #[test]
    fn set_object_interactive_0x0069ba70_adds_the_sparkle_to_a_lootable_corpse() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        crate::test_support::set_health(&mut w, c, 0.0);
        w.set_money(c, 10);
        let sparkles = |w: &World| {
            w.get(c)
                .unwrap()
                .effects
                .iter()
                .filter(|e| {
                    e.kind == crate::game::combat::INTERACTIVE_EFFECT_TYPE
                        && e.duration_type == crate::game::effects::DURATION_INNATE
                        && !e.invalid
                })
                .count()
        };
        call(&mut w, c, SET_OBJECT_INTERACTIVE, &[O(c), I(1)]);
        assert_eq!(sparkles(&w), 1);
        call(&mut w, c, SET_OBJECT_INTERACTIVE, &[O(c), I(0)]);
        assert_eq!(sparkles(&w), 0);
    }

    /// `ForScript_SetClassRank` (0x006B6120) keeps the list's order: a rank set on a class there changes it in place, a 0 takes
    /// the entry out where it stands, a new class goes at the end; `ForScript_GetClassRank` (0x006B1560) answers the first entry
    /// of the class. A loaded list (a save's) is read the same way.
    #[test]
    fn set_class_rank_0x006b6120_keeps_the_lists_order() {
        /// Fixture: class ids and ranks a script or a save gives.
        const ROGUE: i32 = 4;
        /// Fixture: a second class.
        const WARRIOR: i32 = 5;
        /// Fixture: a third class.
        const MAGE: i32 = 6;
        /// Fixture: a rank.
        const RANK: i32 = 3;
        /// Fixture: another rank.
        const OTHER_RANK: i32 = 7;
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        w.get_mut(c).unwrap().creature.class_ranks = vec![(ROGUE, RANK), (WARRIOR, RANK), (MAGE, RANK)];
        call(&mut w, c, SET_CLASS_RANK, &[O(c), I(WARRIOR), I(OTHER_RANK)]);
        call(&mut w, c, SET_CLASS_RANK, &[O(c), I(ROGUE), I(0)]);
        call(&mut w, c, SET_CLASS_RANK, &[O(c), I(ROGUE), I(OTHER_RANK)]);
        assert_eq!(
            w.get(c).unwrap().creature.class_ranks,
            [(WARRIOR, OTHER_RANK), (MAGE, RANK), (ROGUE, OTHER_RANK)]
        );
        assert_eq!(call(&mut w, c, GET_CLASS_RANK, &[O(c), I(MAGE)]), [I(RANK)]);
    }

    /// A creature holding `ranks` as its class list (+0x544), as a save loads it.
    fn creature_with_ranks(w: &mut World, ranks: &[(i32, i32)]) -> u32 {
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        w.get_mut(c).unwrap().creature.class_ranks = ranks.to_vec();
        c
    }

    /// `ForScript_GetClassRank` (0x006B1560) answers the rank (+0x68) of the entry whose class (+0x58) is the one asked for
    /// (0x006B15BE, 0x006B15E3), wherever it stands in the list.
    #[test]
    fn get_class_rank_0x006b1560_answers_the_rank_of_the_class() {
        let mut w = World::default();
        let c = creature_with_ranks(&mut w, &[(4, 3), (5, 7), (6, 9)]);
        assert_eq!(call(&mut w, c, GET_CLASS_RANK, &[O(c), I(4)]), [I(3)]);
        assert_eq!(call(&mut w, c, GET_CLASS_RANK, &[O(c), I(5)]), [I(7)]);
        assert_eq!(call(&mut w, c, GET_CLASS_RANK, &[O(c), I(6)]), [I(9)]);
    }

    /// `ForScript_GetClassRank` (0x006B1560) walks the list from its start and returns at the first match (0x006B15C2): of two
    /// entries of one class, the first's rank.
    #[test]
    fn get_class_rank_0x006b1560_answers_the_first_entry_of_the_class() {
        let mut w = World::default();
        let c = creature_with_ranks(&mut w, &[(5, 2), (4, 3), (4, 8)]);
        assert_eq!(call(&mut w, c, GET_CLASS_RANK, &[O(c), I(4)]), [I(3)]);
    }

    /// `ForScript_GetClassRank` (0x006B1560) answers 0 for a class no entry has (0x006B15D7), an empty list included
    /// (`JBE` at 0x006B1595).
    #[test]
    fn get_class_rank_0x006b1560_answers_0_for_a_class_not_held() {
        let mut w = World::default();
        let c = creature_with_ranks(&mut w, &[(4, 3)]);
        assert_eq!(call(&mut w, c, GET_CLASS_RANK, &[O(c), I(5)]), [I(0)]);
        let empty = creature_with_ranks(&mut w, &[]);
        assert_eq!(call(&mut w, empty, GET_CLASS_RANK, &[O(empty), I(4)]), [I(0)]);
    }

    /// `ForScript_GetClassRank` (0x006B1560) reads a copy of the list (0x006B1577) and writes nothing: the list keeps its
    /// entries and order.
    #[test]
    fn get_class_rank_0x006b1560_leaves_the_list_as_it_was() {
        let ranks = [(5, 2), (4, 3), (4, 8)];
        let mut w = World::default();
        let c = creature_with_ranks(&mut w, &ranks);
        call(&mut w, c, GET_CLASS_RANK, &[O(c), I(4)]);
        call(&mut w, c, GET_CLASS_RANK, &[O(c), I(9)]);
        assert_eq!(w.get(c).unwrap().creature.class_ranks, ranks);
    }

    /// `GetClassRank` (0x0065F510): the int popped after the object is the class (pushed to `ForScript_GetClassRank` at
    /// 0x0065F55F), not a rank: asking for the number a rank holds answers 0.
    #[test]
    fn getclassrank_0x0065f510_the_int_is_the_class_asked() {
        let mut w = World::default();
        let c = creature_with_ranks(&mut w, &[(4, 9)]);
        assert_eq!(call(&mut w, c, GET_CLASS_RANK, &[O(c), I(4)]), [I(9)]);
        assert_eq!(call(&mut w, c, GET_CLASS_RANK, &[O(c), I(9)]), [I(0)]);
    }

    /// `GetClassRank` (0x0065F510): `GetCreatureById` answers null for anything not a creature and for an id naming nothing;
    /// the `JZ` at 0x0065F559 pushes the 0 set at 0x0065F550.
    #[test]
    fn getclassrank_0x0065f510_answers_0_for_a_non_creature_or_no_object() {
        let mut w = World::default();
        let c = creature_with_ranks(&mut w, &[(4, 3)]);
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        call(&mut w, c, SET_CLASS_RANK, &[O(p), I(4), I(3)]);
        assert_eq!(call(&mut w, c, GET_CLASS_RANK, &[O(p), I(4)]), [I(0)]);
        let gone = creature_with_ranks(&mut w, &[(4, 3)]);
        w.destroy(gone);
        for o in [gone, gone + 100, crate::scripting::value::OBJECT_INVALID] {
            assert_eq!(call(&mut w, c, GET_CLASS_RANK, &[O(o), I(4)]), [I(0)], "{o}");
        }
    }

    /// `GetClassRank` (0x0065F510) reads the list `SetClassRank` (0x0065F490) writes: the rank set, a changed rank, and 0 once a
    /// rank of 0 has taken the class out.
    #[test]
    fn getclassrank_0x0065f510_reads_what_setclassrank_wrote() {
        let mut w = World::default();
        let c = creature_with_ranks(&mut w, &[]);
        call(&mut w, c, SET_CLASS_RANK, &[O(c), I(2), I(5)]);
        assert_eq!(call(&mut w, c, GET_CLASS_RANK, &[O(c), I(2)]), [I(5)]);
        call(&mut w, c, SET_CLASS_RANK, &[O(c), I(2), I(6)]);
        assert_eq!(call(&mut w, c, GET_CLASS_RANK, &[O(c), I(2)]), [I(6)]);
        call(&mut w, c, SET_CLASS_RANK, &[O(c), I(2), I(0)]);
        assert_eq!(call(&mut w, c, GET_CLASS_RANK, &[O(c), I(2)]), [I(0)]);
    }

    /// `IsControlled` (0x00660C90 into `ForScript_IsControlled` 0x006316D0) of `o`, asked by the hero.
    fn is_controlled(w: &mut World, o: u32) -> Vec<Value> {
        let hero = w.hero();
        call(w, hero, crate::scripting::commands::names::IS_CONTROLLED, &[O(o)])
    }

    /// `IsControlled` (0x00660C90): the creature the player controls, the selection's first, is in the party's selection set
    /// (+0x184, 0x006316E2): 1.
    #[test]
    fn iscontrolled_0x00660c90_answers_1_for_the_controlled_creature() {
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        crate::game::party::selection::set_selection(&mut w, c, false);
        assert_eq!(crate::game::party::selection::controlled(&w), c);
        assert_eq!(is_controlled(&mut w, c), [I(1)]);
    }

    /// `IsControlled` (0x00660C90): every creature in the selection answers 1, not the first alone (the set's lookup at
    /// 0x006316E2).
    #[test]
    fn iscontrolled_0x00660c90_answers_1_for_each_selected_creature() {
        let (mut w, area) = crate::test_support::world();
        let a = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        let b = crate::test_support::creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        assert!(crate::game::party::selection::set_selection_list(&mut w, &[a, b], true));
        assert_eq!(crate::game::party::selection::controlled(&w), a);
        assert_eq!(is_controlled(&mut w, a), [I(1)]);
        assert_eq!(is_controlled(&mut w, b), [I(1)]);
    }

    /// `IsControlled` (0x00660C90): a creature outside the selection answers 0, the hero included when another is selected.
    #[test]
    fn iscontrolled_0x00660c90_answers_0_for_a_creature_not_selected() {
        let (mut w, area) = crate::test_support::world();
        let hero = w.hero();
        let a = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        let b = crate::test_support::creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        crate::game::party::selection::set_selection(&mut w, a, false);
        assert_eq!(is_controlled(&mut w, b), [I(0)]);
        assert_eq!(is_controlled(&mut w, hero), [I(0)]);
    }

    /// `ForScript_IsControlled` (0x006316D0): OBJECT_INVALID (-1) answers 0 without the lookup (`CMP -1` / `JZ` at 0x006316D5),
    /// with a selection or none.
    #[test]
    fn iscontrolled_0x00660c90_answers_0_for_object_invalid() {
        let (mut w, area) = crate::test_support::world();
        assert_eq!(is_controlled(&mut w, crate::scripting::value::OBJECT_INVALID), [I(0)]);
        let a = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        crate::game::party::selection::set_selection(&mut w, a, false);
        assert_eq!(is_controlled(&mut w, crate::scripting::value::OBJECT_INVALID), [I(0)]);
    }

    /// `IsControlled` (0x00660C90) pushes the byte answer zero-extended (`MOVZX` at 0x00660CC9): exactly 0 or 1.
    #[test]
    fn iscontrolled_0x00660c90_answers_exactly_0_or_1() {
        let (mut w, area) = crate::test_support::world();
        let a = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        let b = crate::test_support::creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        crate::game::party::selection::set_selection(&mut w, a, false);
        for o in [a, b, crate::scripting::value::OBJECT_INVALID] {
            let v = is_controlled(&mut w, o);
            assert!(v == [I(0)] || v == [I(1)], "{o}: {v:?}");
        }
    }

    /// `IsControlled` (0x00660C90) reads the selection as it stands: a creature taken out of it answers 0 after.
    #[test]
    fn iscontrolled_0x00660c90_follows_the_selection() {
        let (mut w, area) = crate::test_support::world();
        let a = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        let b = crate::test_support::creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        assert!(crate::game::party::selection::set_selection_list(&mut w, &[a, b], true));
        assert_eq!(is_controlled(&mut w, b), [I(1)]);
        crate::game::party::selection::set_selection(&mut w, a, false);
        assert_eq!(is_controlled(&mut w, a), [I(1)]);
        assert_eq!(is_controlled(&mut w, b), [I(0)]);
    }

    /// `ForScript_IsControlled` (0x006316D0): with nobody selected the set's lookup (0x006316E2) finds nothing, and every
    /// creature, the hero included, answers 0.
    #[test]
    fn iscontrolled_0x006316d0_answers_0_for_all_with_an_empty_selection() {
        let (mut w, area) = crate::test_support::world();
        let hero = w.hero();
        let a = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        w.party_state.selection.clear();
        assert_eq!(
            crate::game::party::selection::controlled(&w),
            crate::scripting::value::OBJECT_INVALID
        );
        assert_eq!(is_controlled(&mut w, a), [I(0)]);
        assert_eq!(is_controlled(&mut w, hero), [I(0)]);
    }

    /// `ForScript_IsControlled` (0x006316D0): an object that is no creature is never in the selection, and answers 0 while a
    /// creature is selected.
    #[test]
    fn iscontrolled_0x006316d0_answers_0_for_a_non_creature() {
        let (mut w, area) = crate::test_support::world();
        let a = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        crate::game::party::selection::set_selection(&mut w, a, false);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        assert_eq!(is_controlled(&mut w, p), [I(0)]);
        assert_eq!(is_controlled(&mut w, area), [I(0)]);
        assert_eq!(is_controlled(&mut w, a), [I(1)]);
    }

    /// `GetPackage` (0x00661430, command 317) of `o`, asked by the hero.
    fn get_package(w: &mut World, o: u32) -> Vec<Value> {
        let hero = w.hero();
        call(w, hero, crate::scripting::commands::names::GET_PACKAGE, &[O(o)])
    }

    /// `GetPackage` (0x00661430): a creature answers the package it holds (+0x7E8, read at 0x00661466).
    #[test]
    fn getpackage_0x00661430_a_creature_answers_its_package() {
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(c).unwrap().state.insert("package", 7);
        assert_eq!(get_package(&mut w, c), [I(7)]);
        w.get_mut(c).unwrap().state.insert("package", 12);
        assert_eq!(get_package(&mut w, c), [I(12)]);
    }

    /// `GetPackage` (0x00661430): `GetCreatureById` answers null for any other kind, and the `JZ` at 0x00661464 pushes the 0 it
    /// starts with (0x0066143D), whatever package value the object holds.
    #[test]
    fn getpackage_0x00661430_answers_0_for_a_non_creature() {
        let (mut w, area) = crate::test_support::world();
        for kind in [ObjectType::Placeable, ObjectType::Item, ObjectType::Trigger] {
            let o = w.add(kind, "o", "o", area, Vec3::ZERO);
            w.get_mut(o).unwrap().state.insert("package", 7);
            assert_eq!(get_package(&mut w, o), [I(0)], "{kind:?}");
        }
        w.get_mut(area).unwrap().state.insert("package", 7);
        assert_eq!(get_package(&mut w, area), [I(0)]);
    }

    /// `GetPackage` (0x00661430): an id naming nothing (destroyed, never made, the invalid id) answers 0 (`JZ` at 0x00661464).
    #[test]
    fn getpackage_0x00661430_an_id_naming_nothing_answers_0() {
        let (mut w, area) = crate::test_support::world();
        let gone = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(gone).unwrap().state.insert("package", 7);
        w.destroy(gone);
        for o in [gone, gone + 100, crate::scripting::value::OBJECT_INVALID] {
            assert_eq!(get_package(&mut w, o), [I(0)], "{o}");
        }
    }

    /// `GetPackage` (0x00661430) reads the package (+0x7E8), not the AI package beside it (+0x7EC, GetPackageAI 0x00661490).
    #[test]
    fn getpackage_0x00661430_reads_the_package_not_the_ai_package() {
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(c).unwrap().state.insert("package", 3);
        w.get_mut(c).unwrap().state.insert("package_ai", 9);
        assert_eq!(get_package(&mut w, c), [I(3)]);
        w.get_mut(c).unwrap().state.insert("package_ai", 4);
        assert_eq!(get_package(&mut w, c), [I(3)]);
    }

    /// `GetPackageAI` (0x00661490, command 318) of `o`, asked by the hero.
    fn get_package_ai(w: &mut World, o: u32) -> Vec<Value> {
        let hero = w.hero();
        call(w, hero, crate::scripting::commands::names::GET_PACKAGE_AI, &[O(o)])
    }

    /// `GetPackageAI` (0x00661490): a creature answers its AI package (+0x7EC, read at 0x006614C6), not its package
    /// beside it (+0x7E8).
    #[test]
    fn getpackageai_0x00661490_a_creature_answers_its_ai_package_not_its_package() {
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(c).unwrap().state.insert("package_ai", 9);
        w.get_mut(c).unwrap().state.insert("package", 3);
        assert_eq!(get_package_ai(&mut w, c), [I(9)]);
        w.get_mut(c).unwrap().state.insert("package_ai", 4);
        assert_eq!(get_package_ai(&mut w, c), [I(4)]);
        w.get_mut(c).unwrap().state.insert("package", 11);
        assert_eq!(get_package_ai(&mut w, c), [I(4)]);
    }

    /// `GetPackageAI` (0x00661490): `GetCreatureById` answers null for any other kind, and the `JZ` at 0x006614C4 pushes
    /// the 0 it starts with (0x0066149D), whatever AI package value the object holds.
    #[test]
    fn getpackageai_0x00661490_answers_0_for_a_non_creature() {
        let (mut w, area) = crate::test_support::world();
        for kind in [ObjectType::Placeable, ObjectType::Item, ObjectType::Trigger] {
            let o = w.add(kind, "o", "o", area, Vec3::ZERO);
            w.get_mut(o).unwrap().state.insert("package_ai", 7);
            assert_eq!(get_package_ai(&mut w, o), [I(0)], "{kind:?}");
        }
        w.get_mut(area).unwrap().state.insert("package_ai", 7);
        assert_eq!(get_package_ai(&mut w, area), [I(0)]);
    }

    /// `GetPackageAI` (0x00661490): an id naming nothing (destroyed, never made, the invalid id) answers 0 (`JZ` at 0x006614C4).
    #[test]
    fn getpackageai_0x00661490_an_id_naming_nothing_answers_0() {
        let (mut w, area) = crate::test_support::world();
        let gone = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(gone).unwrap().state.insert("package_ai", 7);
        w.destroy(gone);
        for o in [gone, gone + 100, crate::scripting::value::OBJECT_INVALID] {
            assert_eq!(get_package_ai(&mut w, o), [I(0)], "{o}");
        }
    }

    /// `GetPackageAI` (0x00661490): a creature never given an AI package answers the 0 it holds.
    #[test]
    fn getpackageai_0x00661490_a_creature_with_no_ai_package_answers_0() {
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(c).unwrap().state.remove("package_ai");
        w.get_mut(c).unwrap().state.insert("package", 5);
        assert_eq!(get_package_ai(&mut w, c), [I(0)]);
    }

    /// `GetPackageAI` (0x00661490): one object popped (0x0066149F) and one int pushed (0x006614D3) whatever the object
    /// is, so the cell under its argument stays where it was, under the answer.
    #[test]
    fn getpackageai_0x00661490_pops_one_object_and_pushes_one_int() {
        let (mut w, area) = crate::test_support::world();
        let hero = w.hero();
        let c = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(c).unwrap().state.insert("package_ai", 9);
        let door = w.add(ObjectType::Placeable, "d", "d", area, Vec3::ZERO);
        for (o, answer) in [(c, 9), (door, 0), (crate::scripting::value::OBJECT_INVALID, 0)] {
            let stack = crate::test_support::call_counted(
                &mut w,
                hero,
                crate::scripting::commands::names::GET_PACKAGE_AI,
                &[O(o), I(77)],
                1,
            );
            assert_eq!(stack, [I(77), I(answer)], "{o}");
        }
    }

    /// `GetCombatantType` (0x00664640, command 763) of `o`, asked by the hero.
    fn get_combatant_type(w: &mut World, o: u32) -> Vec<Value> {
        let hero = w.hero();
        call(w, hero, crate::scripting::commands::names::GET_COMBATANT_TYPE, &[O(o)])
    }

    /// `GetCombatantType` (0x00664640): a creature answers its `Combatant` (+0xBD4, read at 0x0066467E) as stored, any int.
    #[test]
    fn getcombatanttype_0x00664640_a_creature_answers_its_combatant_as_stored() {
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        for v in [1, 0, 2, -1, 7] {
            w.get_mut(c).unwrap().state.insert("combatant", v);
            assert_eq!(get_combatant_type(&mut w, c), [I(v)], "{v}");
        }
    }

    /// `GetCombatantType` (0x00664640): a creature never given a `Combatant` answers 0.
    #[test]
    fn getcombatanttype_0x00664640_a_creature_with_none_answers_0() {
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(c).unwrap().state.remove("combatant");
        assert_eq!(get_combatant_type(&mut w, c), [I(0)]);
    }

    /// `GetCombatantType` (0x00664640): `GetCreatureById` answers null for any other kind, and the `JZ` at 0x0066467C pushes
    /// the 0 it starts with (0x00664655), whatever value the object holds.
    #[test]
    fn getcombatanttype_0x00664640_answers_0_for_a_non_creature() {
        let (mut w, area) = crate::test_support::world();
        for kind in [ObjectType::Placeable, ObjectType::Item, ObjectType::Trigger] {
            let o = w.add(kind, "o", "o", area, Vec3::ZERO);
            w.get_mut(o).unwrap().state.insert("combatant", 1);
            assert_eq!(get_combatant_type(&mut w, o), [I(0)], "{kind:?}");
        }
        w.get_mut(area).unwrap().state.insert("combatant", 1);
        assert_eq!(get_combatant_type(&mut w, area), [I(0)]);
    }

    /// `GetCombatantType` (0x00664640): an id naming nothing (destroyed, never made, the invalid id) answers 0.
    #[test]
    fn getcombatanttype_0x00664640_an_id_naming_nothing_answers_0() {
        let (mut w, area) = crate::test_support::world();
        let gone = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(gone).unwrap().state.insert("combatant", 1);
        w.destroy(gone);
        for o in [gone, gone + 100, crate::scripting::value::OBJECT_INVALID] {
            assert_eq!(get_combatant_type(&mut w, o), [I(0)], "{o}");
        }
    }

    /// `GetCombatantType` (0x00664640): one object popped (0x00664657) and one int pushed (0x0066468B) whatever the object
    /// is, so the cell under its argument stays where it was, under the answer.
    #[test]
    fn getcombatanttype_0x00664640_pops_one_object_and_pushes_one_int() {
        let (mut w, area) = crate::test_support::world();
        let hero = w.hero();
        let c = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(c).unwrap().state.insert("combatant", 1);
        let door = w.add(ObjectType::Placeable, "d", "d", area, Vec3::ZERO);
        for (o, answer) in [(c, 1), (door, 0), (crate::scripting::value::OBJECT_INVALID, 0)] {
            let stack = crate::test_support::call_counted(
                &mut w,
                hero,
                crate::scripting::commands::names::GET_COMBATANT_TYPE,
                &[O(o), I(77)],
                1,
            );
            assert_eq!(stack, [I(77), I(answer)], "{o}");
        }
    }

    /// A creature holding `effects`.
    fn creature_with_effects(w: &mut World, effects: Vec<crate::game::effects::EffectData>) -> u32 {
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        w.get_mut(c).unwrap().effects = effects.into();
        c
    }

    /// An effect of `kind`, valid, with no creator, ability, id or duration type to speak of.
    fn effect_of(kind: i32) -> crate::game::effects::EffectData {
        crate::game::effects::EffectData {
            kind,
            ..Default::default()
        }
    }

    /// `CCCreature::HasParalyzeEffect` (0x006B9050): true for a creature holding a valid EFFECT_TYPE_PARALYZE (8, pushed at
    /// 0x006B9089), false for one holding no effect.
    #[test]
    fn has_paralyze_effect_0x006b9050_answers_whether_a_paralysis_is_held() {
        use crate::game::effects::animation::EFFECT_PARALYZE;
        let mut w = World::default();
        let held = creature_with_effects(&mut w, vec![effect_of(EFFECT_PARALYZE)]);
        let none = creature_with_effects(&mut w, vec![]);
        assert!(super::has_paralyze_effect(&w, held));
        assert!(!super::has_paralyze_effect(&w, none));
    }

    /// `CCCreature::HasParalyzeEffect` (0x006B9050) asks with the creator -1, the ability 0, the id -1 and the duration type 0,
    /// each "any" (0x006B9081-0x006B9087): a paralysis of any creator, ability, id and duration type counts.
    #[test]
    fn has_paralyze_effect_0x006b9050_takes_a_paralysis_of_any_creator_ability_id_or_duration() {
        use crate::game::effects::animation::EFFECT_PARALYZE;
        let mut w = World::default();
        let paralysis = crate::game::effects::EffectData {
            kind: EFFECT_PARALYZE,
            creator: 41,
            ability: 300,
            id: 12,
            duration_type: 2,
            ..Default::default()
        };
        let c = creature_with_effects(&mut w, vec![paralysis]);
        assert!(super::has_paralyze_effect(&w, c));
    }

    /// `CCCreature::HasParalyzeEffect` (0x006B9050) matches the type 8 alone: effects of other types, the poison (1025) among
    /// them, are not a paralysis.
    #[test]
    fn has_paralyze_effect_0x006b9050_passes_over_other_types() {
        let mut w = World::default();
        let c = creature_with_effects(&mut w, vec![effect_of(1025), effect_of(7), effect_of(1014)]);
        assert!(!super::has_paralyze_effect(&w, c));
    }

    /// `CCCreature::HasParalyzeEffect` (0x006B9050) collects through 0x00A64D10, which asks with includeInvalid 0: a paralysis
    /// listed invalid is not held, though a valid one beside it is.
    #[test]
    fn has_paralyze_effect_0x006b9050_passes_over_an_invalid_paralysis() {
        use crate::game::effects::animation::EFFECT_PARALYZE;
        let mut w = World::default();
        let mut gone = effect_of(EFFECT_PARALYZE);
        gone.invalid = true;
        let c = creature_with_effects(&mut w, vec![gone.clone()]);
        assert!(!super::has_paralyze_effect(&w, c));
        let both = creature_with_effects(&mut w, vec![gone, effect_of(EFFECT_PARALYZE)]);
        assert!(super::has_paralyze_effect(&w, both));
    }

    /// `CCCreature::HasParalyzeEffect` (0x006B9050) answers the count compared as at least 1 (`SETNC` at 0x006B90C1): two
    /// paralyses held are true, not only one.
    #[test]
    fn has_paralyze_effect_0x006b9050_is_true_for_more_than_one_paralysis() {
        use crate::game::effects::animation::EFFECT_PARALYZE;
        let mut w = World::default();
        let c = creature_with_effects(&mut w, vec![effect_of(EFFECT_PARALYZE), effect_of(EFFECT_PARALYZE)]);
        assert!(super::has_paralyze_effect(&w, c));
    }

    /// `CCCreature::HasPoisonEffect` (0x006B90E0): true for a creature holding a valid effect of type 0x401 (pushed at
    /// 0x006B9119), false for one holding no effect.
    #[test]
    fn has_poison_effect_0x006b90e0_answers_whether_a_poison_is_held() {
        let mut w = World::default();
        let held = creature_with_effects(&mut w, vec![effect_of(0x401)]);
        let none = creature_with_effects(&mut w, vec![]);
        assert!(super::has_poison_effect(&w, held));
        assert!(!super::has_poison_effect(&w, none));
    }

    /// `CCCreature::HasPoisonEffect` (0x006B90E0) asks with the creator -1, the ability 0, the id -1 and the duration type 0,
    /// each "any" (0x006B9111-0x006B9117): a poison of any creator, ability, id and duration type counts.
    #[test]
    fn has_poison_effect_0x006b90e0_takes_a_poison_of_any_creator_ability_id_or_duration() {
        let mut w = World::default();
        let poison = crate::game::effects::EffectData {
            kind: 0x401,
            creator: 41,
            ability: 300,
            id: 12,
            duration_type: 2,
            ..Default::default()
        };
        let c = creature_with_effects(&mut w, vec![poison]);
        assert!(super::has_poison_effect(&w, c));
    }

    /// `CCCreature::HasPoisonEffect` (0x006B90E0) matches the type 0x401 alone: other types, the paralysis among them, are not
    /// a poison.
    #[test]
    fn has_poison_effect_0x006b90e0_passes_over_other_types() {
        use crate::game::effects::animation::EFFECT_PARALYZE;
        let mut w = World::default();
        let c = creature_with_effects(
            &mut w,
            vec![effect_of(EFFECT_PARALYZE), effect_of(0x400), effect_of(0x402)],
        );
        assert!(!super::has_poison_effect(&w, c));
    }

    /// `CCCreature::HasPoisonEffect` (0x006B90E0) collects through 0x00A64D10, which asks with includeInvalid 0: a poison listed
    /// invalid is not held, though a valid one beside it is.
    #[test]
    fn has_poison_effect_0x006b90e0_passes_over_an_invalid_poison() {
        let mut w = World::default();
        let mut gone = effect_of(0x401);
        gone.invalid = true;
        let c = creature_with_effects(&mut w, vec![gone.clone()]);
        assert!(!super::has_poison_effect(&w, c));
        let both = creature_with_effects(&mut w, vec![gone, effect_of(0x401)]);
        assert!(super::has_poison_effect(&w, both));
    }

    /// `CCCreature::HasPoisonEffect` (0x006B90E0) answers the count compared as at least 1 (`SETNC` at 0x006B9154): two poisons
    /// held are true.
    #[test]
    fn has_poison_effect_0x006b90e0_is_true_for_more_than_one_poison() {
        let mut w = World::default();
        let c = creature_with_effects(&mut w, vec![effect_of(0x401), effect_of(0x401)]);
        assert!(super::has_poison_effect(&w, c));
    }

    /// The creature's class list as it stands.
    fn ranks_of(w: &World, c: u32) -> Vec<(i32, i32)> {
        w.get(c).unwrap().creature.class_ranks.clone()
    }

    /// `ForScript_SetClassRank` (0x006B6120): a rank other than 0 on a class held is set on its entry in place (0x006B6247),
    /// the list's length and order kept.
    #[test]
    fn set_class_rank_0x006b6120_sets_a_held_classs_rank_in_place() {
        let mut w = World::default();
        let c = creature_with_ranks(&mut w, &[(4, 3), (5, 2), (6, 9)]);
        super::set_class_rank(&mut w, c, 5, 7);
        assert_eq!(ranks_of(&w, c), [(4, 3), (5, 7), (6, 9)]);
    }

    /// `ForScript_SetClassRank` (0x006B6120): a rank of 0 on a class held takes its entry out where it stands (`RemoveAt` at
    /// 0x006B627A), the others kept in order.
    #[test]
    fn set_class_rank_0x006b6120_removes_a_held_class_for_a_0() {
        let mut w = World::default();
        let c = creature_with_ranks(&mut w, &[(4, 3), (5, 2), (6, 9)]);
        super::set_class_rank(&mut w, c, 5, 0);
        assert_eq!(ranks_of(&w, c), [(4, 3), (6, 9)]);
    }

    /// `ForScript_SetClassRank` (0x006B6120): a class not held, with a rank other than 0, is added at the end (`push_back` at
    /// 0x006B620F).
    #[test]
    fn set_class_rank_0x006b6120_adds_a_new_class_at_the_end() {
        let mut w = World::default();
        let c = creature_with_ranks(&mut w, &[(4, 3), (5, 2)]);
        super::set_class_rank(&mut w, c, 1, 6);
        assert_eq!(ranks_of(&w, c), [(4, 3), (5, 2), (1, 6)]);
        let empty = creature_with_ranks(&mut w, &[]);
        super::set_class_rank(&mut w, empty, 1, -2);
        assert_eq!(ranks_of(&w, empty), [(1, -2)]);
    }

    /// `ForScript_SetClassRank` (0x006B6120): a rank of 0 for a class not held does nothing (`JZ` at 0x006B61BF).
    #[test]
    fn set_class_rank_0x006b6120_does_nothing_for_a_0_on_a_class_not_held() {
        let mut w = World::default();
        let c = creature_with_ranks(&mut w, &[(4, 3), (5, 2)]);
        super::set_class_rank(&mut w, c, 1, 0);
        assert_eq!(ranks_of(&w, c), [(4, 3), (5, 2)]);
    }

    /// `ForScript_SetClassRank` (0x006B6120) acts on the first entry of the class alone (it leaves the walk at 0x006B61A8): a
    /// later entry of the same class is neither set nor removed.
    #[test]
    fn set_class_rank_0x006b6120_acts_on_the_first_entry_of_the_class_only() {
        let mut w = World::default();
        let c = creature_with_ranks(&mut w, &[(4, 3), (5, 2), (4, 8)]);
        super::set_class_rank(&mut w, c, 4, 7);
        assert_eq!(ranks_of(&w, c), [(4, 7), (5, 2), (4, 8)]);
        super::set_class_rank(&mut w, c, 4, 0);
        assert_eq!(ranks_of(&w, c), [(5, 2), (4, 8)]);
    }

    /// `SetClassRank` (0x0065F490) reaches `ForScript_SetClassRank` (0x006B6120) only for a creature: a placeable's list is not
    /// written; a creature's, through the command, is.
    #[test]
    fn set_class_rank_0x006b6120_is_reached_for_a_creature_alone() {
        let mut w = World::default();
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        call(&mut w, p, SET_CLASS_RANK, &[O(p), I(4), I(3)]);
        assert!(ranks_of(&w, p).is_empty());
        super::set_class_rank(&mut w, p, 4, 3);
        assert!(ranks_of(&w, p).is_empty());
        let c = creature_with_ranks(&mut w, &[]);
        call(&mut w, c, SET_CLASS_RANK, &[O(c), I(4), I(3)]);
        assert_eq!(ranks_of(&w, c), [(4, 3)]);
    }

    /// `SetClassRank` (0x0065F490): the first int popped is the class and the second the rank (pushed to
    /// `ForScript_SetClassRank` at 0x0065F4F5 and 0x0065F4F4), not the two swapped.
    #[test]
    fn setclassrank_0x0065f490_takes_the_class_then_the_rank() {
        let mut w = World::default();
        let c = creature_with_ranks(&mut w, &[]);
        call(&mut w, c, SET_CLASS_RANK, &[O(c), I(2), I(7)]);
        assert_eq!(ranks_of(&w, c), [(2, 7)]);
    }

    /// `SetClassRank` (0x0065F490 into 0x006B6120): a class the creature lacks is added at the end, one it has is given the new
    /// rank where it stands.
    #[test]
    fn setclassrank_0x0065f490_adds_a_new_class_last_and_sets_a_held_one_in_place() {
        let mut w = World::default();
        let c = creature_with_ranks(&mut w, &[(1, 2), (3, 4)]);
        call(&mut w, c, SET_CLASS_RANK, &[O(c), I(5), I(6)]);
        assert_eq!(ranks_of(&w, c), [(1, 2), (3, 4), (5, 6)]);
        call(&mut w, c, SET_CLASS_RANK, &[O(c), I(1), I(9)]);
        assert_eq!(ranks_of(&w, c), [(1, 9), (3, 4), (5, 6)]);
    }

    /// `SetClassRank` (0x0065F490 into 0x006B6120): a rank of 0 takes the class's entry out, the others kept in order; 0 for a
    /// class not held adds nothing.
    #[test]
    fn setclassrank_0x0065f490_a_rank_of_0_removes_the_class() {
        let mut w = World::default();
        let c = creature_with_ranks(&mut w, &[(1, 2), (3, 4), (5, 6)]);
        call(&mut w, c, SET_CLASS_RANK, &[O(c), I(3), I(0)]);
        assert_eq!(ranks_of(&w, c), [(1, 2), (5, 6)]);
        call(&mut w, c, SET_CLASS_RANK, &[O(c), I(8), I(0)]);
        assert_eq!(ranks_of(&w, c), [(1, 2), (5, 6)]);
    }

    /// `SetClassRank` (0x0065F490): `GetCreatureById` answers null for anything not a creature and for an id naming nothing,
    /// and the `JZ` at 0x0065F4EA skips the call: no creature's list is touched.
    #[test]
    fn setclassrank_0x0065f490_writes_nothing_for_a_non_creature_or_no_object() {
        let mut w = World::default();
        let c = creature_with_ranks(&mut w, &[(1, 2)]);
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        call(&mut w, c, SET_CLASS_RANK, &[O(p), I(4), I(3)]);
        assert!(ranks_of(&w, p).is_empty());
        let gone = creature_with_ranks(&mut w, &[]);
        w.destroy(gone);
        for o in [gone, gone + 100, crate::scripting::value::OBJECT_INVALID] {
            call(&mut w, c, SET_CLASS_RANK, &[O(o), I(4), I(3)]);
        }
        assert_eq!(ranks_of(&w, c), [(1, 2)]);
        assert!(w.get(gone).is_none());
    }

    /// `SetClassRank` (0x0065F490) returns 0 at 0x0065F4FD with nothing pushed.
    #[test]
    fn setclassrank_0x0065f490_pushes_nothing() {
        let mut w = World::default();
        let c = creature_with_ranks(&mut w, &[]);
        assert!(call(&mut w, c, SET_CLASS_RANK, &[O(c), I(2), I(3)]).is_empty());
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        assert!(call(&mut w, c, SET_CLASS_RANK, &[O(p), I(2), I(3)]).is_empty());
    }

    #[test]
    fn stealth_tracking_and_rank_are_a_creatures_alone() {
        // The shared getter answers 0 and the setter does nothing for a placeable (Party.md,
        // spells_combat.md); a creature's are kept as given, raw.
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        assert_eq!(call(&mut w, c, GET_CREATURE_CAN_BE_TRACKED, &[O(p)]), [I(0)]);
        for (set, get) in [(758, 759), (764, 765)] {
            call(&mut w, c, set, &[O(p), I(3)]);
            assert_eq!(call(&mut w, c, get, &[O(p)]), [I(0)]);
            call(&mut w, c, set, &[O(c), I(3)]);
            assert_eq!(call(&mut w, c, get, &[O(c)]), [I(3)]);
        }
        call(&mut w, c, SET_CREATURE_RANK, &[O(p), I(4)]);
        assert!(!w.get(p).unwrap().state.contains_key("rank"));
        call(&mut w, c, SET_CREATURE_RANK, &[O(c), I(4)]);
        assert_eq!(call(&mut w, c, GET_CREATURE_RANK, &[O(c)]), [I(4)]);
        // SetGroupId writes any object's group.
        call(&mut w, c, SET_GROUP_ID, &[O(p), I(5)]);
        assert_eq!(call(&mut w, c, GET_GROUP_ID, &[O(p)]), [I(5)]);
    }

    /// SetCreatureRank (0x00664520): a creature's rank attribute (+0x4B0) takes the int as given through its setter (slot
    /// +0x54, CALL at 0x00664588), no flag and no clamp; GetCreatureRank (0x0066BB30) reads it back.
    #[test]
    fn setcreaturerank_0x00664520_stores_the_int_raw_on_a_creature() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        for v in [0, 1, 2, 5, -3, 1000] {
            call(&mut w, c, SET_CREATURE_RANK, &[O(c), I(v)]);
            assert_eq!(call(&mut w, c, GET_CREATURE_RANK, &[O(c)]), [I(v)], "{v}");
            assert_eq!(w.get(c).unwrap().state["rank"], v);
        }
    }

    /// GetCreatureRank (0x0066BB30): a creature's rank attribute (+0x4B0, read at 0x0066BB74) is pushed as it stands
    /// (`MOV ESI, EAX` at 0x0066BB79, `PUSH ESI` at 0x0066BB81), whoever wrote it and with no clamp: one int, and the
    /// attribute is left as it was.
    #[test]
    fn getcreaturerank_0x0066bb30_answers_a_creatures_rank_as_stored() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let other = w.add(ObjectType::Creature, "d", "d", w.module(), Vec3::ZERO);
        w.get_mut(other).unwrap().state.insert("rank", 2);
        for v in [3, 0, -7, 1000] {
            w.get_mut(c).unwrap().state.insert("rank", v);
            assert_eq!(call(&mut w, other, GET_CREATURE_RANK, &[O(c)]), [I(v)], "{v}");
            assert_eq!(w.get(c).unwrap().state["rank"], v);
        }
        // The object popped is the one read, not the caller.
        assert_eq!(call(&mut w, c, GET_CREATURE_RANK, &[O(other)]), [I(2)]);
    }

    /// GetCreatureRank (0x0066BB30): a creature whose rank was never set answers 0, and the answer is one int.
    #[test]
    fn getcreaturerank_0x0066bb30_is_0_for_a_creature_never_ranked() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        assert_eq!(call(&mut w, c, GET_CREATURE_RANK, &[O(c)]), [I(0)]);
    }

    /// GetCreatureRank (0x0066BB30): `GetCreatureById` (CALL 0x005D58C0 at 0x0066BB65) answers null for anything not a
    /// creature, and the `JZ` at 0x0066BB6C pushes the 0 ESI holds (0x0066BB45): a placeable or an item holding a rank
    /// answers 0, not it.
    #[test]
    fn getcreaturerank_0x0066bb30_is_0_for_a_non_creature_holding_a_rank() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        for kind in [ObjectType::Placeable, ObjectType::Item] {
            let o = w.add(kind, "o", "o", w.module(), Vec3::ZERO);
            w.get_mut(o).unwrap().state.insert("rank", 3);
            assert_eq!(call(&mut w, c, GET_CREATURE_RANK, &[O(o)]), [I(0)], "{kind:?}");
        }
    }

    /// GetCreatureRank (0x0066BB30): an id naming no object is no creature (`JZ` at 0x0066BB6C): 0 is pushed.
    #[test]
    fn getcreaturerank_0x0066bb30_is_0_for_an_id_naming_nothing() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let none = c + 1000;
        assert!(w.get(none).is_none());
        assert_eq!(call(&mut w, c, GET_CREATURE_RANK, &[O(none)]), [I(0)]);
    }

    /// SetCreatureRank (0x00664520): each call writes the attribute again, the last value kept.
    #[test]
    fn setcreaturerank_0x00664520_a_later_call_replaces_the_rank() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        call(&mut w, c, SET_CREATURE_RANK, &[O(c), I(4)]);
        call(&mut w, c, SET_CREATURE_RANK, &[O(c), I(2)]);
        assert_eq!(call(&mut w, c, GET_CREATURE_RANK, &[O(c)]), [I(2)]);
        call(&mut w, c, SET_CREATURE_RANK, &[O(c), I(0)]);
        assert_eq!(call(&mut w, c, GET_CREATURE_RANK, &[O(c)]), [I(0)]);
    }

    /// SetCreatureRank (0x00664520): `GetCreatureById` (0x005D58C0) answers null for anything not a creature, and the `JZ`
    /// at 0x00664576 writes nothing; GetCreatureRank answers 0 for it.
    #[test]
    fn setcreaturerank_0x00664520_writes_nothing_on_a_non_creature() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let mut others: Vec<u32> = [ObjectType::Placeable, ObjectType::Item, ObjectType::Trigger]
            .into_iter()
            .map(|k| w.add(k, "o", "o", area, Vec3::ZERO))
            .collect();
        others.extend([area, w.module()]);
        for o in others {
            call(&mut w, c, SET_CREATURE_RANK, &[O(o), I(4)]);
            assert!(!w.get(o).unwrap().state.contains_key("rank"), "{o}");
            assert_eq!(call(&mut w, c, GET_CREATURE_RANK, &[O(o)]), [I(0)], "{o}");
        }
    }

    /// SetCreatureRank (0x00664520): an id naming nothing writes nothing (`JZ` at 0x00664576) and succeeds (`XOR EAX, EAX`
    /// at 0x0066458A).
    #[test]
    fn setcreaturerank_0x00664520_an_id_naming_nothing_is_no_error() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let gone = w.add(ObjectType::Creature, "g", "g", w.module(), Vec3::ZERO);
        w.destroy(gone);
        for o in [gone, gone + 100, crate::scripting::value::OBJECT_INVALID] {
            assert!(call(&mut w, c, SET_CREATURE_RANK, &[O(o), I(4)]).is_empty(), "{o}");
        }
        assert!(!w.get(c).unwrap().state.contains_key("rank"));
    }

    /// SetCanChangeEquipment (0x00665C80): a creature's `CanChangeEquipment` (+0x5F4) takes the int as a flag, any value other
    /// than 0 as 1 (`SETNZ DL` at 0x00665CE0), through the attribute's setter (slot +0x54, CALL at 0x00665CE4).
    #[test]
    fn setcanchangeequipment_0x00665c80_stores_the_int_as_a_flag_on_a_creature() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        for (v, flag) in [(0, 0), (1, 1), (5, 1), (-1, 1), (0, 0)] {
            call(&mut w, c, SET_CAN_CHANGE_EQUIPMENT, &[O(c), I(v)]);
            assert_eq!(w.get(c).unwrap().state["can_change_equipment"], flag, "{v}");
        }
    }

    /// SetCanChangeEquipment (0x00665C80): each call writes the attribute again, so a 1 after a 0 turns changes back on.
    #[test]
    fn setcanchangeequipment_0x00665c80_a_later_call_overwrites_the_flag() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        call(&mut w, c, SET_CAN_CHANGE_EQUIPMENT, &[O(c), I(0)]);
        assert_eq!(w.get(c).unwrap().state["can_change_equipment"], 0);
        call(&mut w, c, SET_CAN_CHANGE_EQUIPMENT, &[O(c), I(1)]);
        assert_eq!(w.get(c).unwrap().state["can_change_equipment"], 1);
    }

    /// SetCanChangeEquipment (0x00665C80): `GetCreatureById` (0x005D58C0) answers null for anything not a creature, and the
    /// `JZ` at 0x00665CCF writes nothing.
    #[test]
    fn setcanchangeequipment_0x00665c80_writes_nothing_on_a_non_creature() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let mut others: Vec<u32> = [ObjectType::Placeable, ObjectType::Item, ObjectType::Trigger]
            .into_iter()
            .map(|k| w.add(k, "o", "o", area, Vec3::ZERO))
            .collect();
        others.extend([area, w.module()]);
        for o in others {
            call(&mut w, c, SET_CAN_CHANGE_EQUIPMENT, &[O(o), I(0)]);
            assert!(!w.get(o).unwrap().state.contains_key("can_change_equipment"), "{o}");
        }
    }

    /// SetCanChangeEquipment (0x00665C80): an id naming nothing writes nothing (`JZ` at 0x00665CCF) and succeeds (`XOR EAX,
    /// EAX` at 0x00665CE6).
    #[test]
    fn setcanchangeequipment_0x00665c80_an_id_naming_nothing_is_no_error() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let gone = w.add(ObjectType::Creature, "g", "g", w.module(), Vec3::ZERO);
        w.destroy(gone);
        for o in [gone, gone + 100, crate::scripting::value::OBJECT_INVALID] {
            assert!(
                call(&mut w, c, SET_CAN_CHANGE_EQUIPMENT, &[O(o), I(0)]).is_empty(),
                "{o}"
            );
        }
        assert!(!w.get(c).unwrap().state.contains_key("can_change_equipment"));
    }

    /// SetCanChangeEquipment (0x00665C80) pops the object first (0x00665C8E) and the int after it (0x00665CB4), and pushes
    /// nothing.
    #[test]
    fn setcanchangeequipment_0x00665c80_pops_object_then_int_and_pushes_nothing() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let d = w.add(ObjectType::Creature, "d", "d", w.module(), Vec3::ZERO);
        assert!(call(&mut w, c, SET_CAN_CHANGE_EQUIPMENT, &[O(d), I(0)]).is_empty());
        assert_eq!(w.get(d).unwrap().state["can_change_equipment"], 0);
        assert!(!w.get(c).unwrap().state.contains_key("can_change_equipment"));
    }

    /// SetCanChangeEquipment (0x00665C80): the flag it stores (+0x5F4) is the one the quickbar lock's test reads (0x006AE93B):
    /// a creature with a locked bar is kept from an item's ability after a 0, and free again after a value other than 0.
    #[test]
    fn setcanchangeequipment_0x00665c80_the_flag_is_the_one_the_quickbar_lock_reads() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        w.interface.quickbars.insert(
            c,
            crate::gui::quickbar::Quickbar {
                locked: true,
                ..Default::default()
            },
        );
        assert!(!crate::game::items::can_use::quickbar_locked_out(&w, c));
        call(&mut w, c, SET_CAN_CHANGE_EQUIPMENT, &[O(c), I(0)]);
        assert!(crate::game::items::can_use::quickbar_locked_out(&w, c));
        call(&mut w, c, SET_CAN_CHANGE_EQUIPMENT, &[O(c), I(7)]);
        assert!(!crate::game::items::can_use::quickbar_locked_out(&w, c));
    }

    /// The location a GetRoamLocation (0x006668D0) of `o` pushes, the stack holding that one value.
    fn get_roam_location(w: &mut World, o: u32) -> crate::game::commands::Location {
        let hero = w.hero();
        let got = call(w, hero, crate::scripting::commands::names::GET_ROAM_LOCATION, &[O(o)]);
        let [Value::Engine(crate::scripting::value::Engine { kind, id })] = &got[..] else {
            panic!("{got:?}")
        };
        assert_eq!(*kind, crate::game::commands::LOCATION);
        let Some(crate::world::state::engine_structures::EngineData::Location(l)) = w.engine(*id) else {
            panic!("no location")
        };
        *l
    }

    /// A world with an area and a creature in it whose roam location names another area, at (3, 4, 5) facing up the y axis.
    fn roaming_world() -> (World, u32, u32, u32) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::new(10.0, 0.0, 0.0));
        w.get_mut(c).unwrap().roam = Some(
            crate::game::commands::Location {
                area: elsewhere,
                position: Vec3::new(3.0, 4.0, 5.0),
                ..crate::game::commands::Location::default()
            }
            .with_vector(Vec3::new(0.0, 1.0, 0.0)),
        );
        (w, area, elsewhere, c)
    }

    /// GetRoamLocation (0x006668D0): a creature's roam position (+0xCD0..+0xCD8, read at 0x00666972-0x00666986).
    #[test]
    fn getroamlocation_0x006668d0_gives_the_roam_position() {
        let (mut w, _, _, c) = roaming_world();
        assert_eq!(get_roam_location(&mut w, c).position, Vec3::new(3.0, 4.0, 5.0));
    }

    /// GetRoamLocation (0x006668D0): the area is the creature's own (+0x254, 0x00666969), not the one the roam location named.
    #[test]
    fn getroamlocation_0x006668d0_the_area_is_the_creatures_own() {
        let (mut w, area, elsewhere, c) = roaming_world();
        let l = get_roam_location(&mut w, c);
        assert_eq!(l.area, area);
        assert_ne!(l.area, elsewhere);
    }

    /// GetRoamLocation (0x006668D0): the orientation is the zero vector (`FLDZ` stored to +0x10..+0x18, 0x00666995-0x006669AB),
    /// whatever the roam location's was.
    #[test]
    fn getroamlocation_0x006668d0_the_orientation_is_zero() {
        let (mut w, _, _, c) = roaming_world();
        assert_eq!(get_roam_location(&mut w, c).orientation, Some(Vec3::ZERO));
    }

    /// GetRoamLocation (0x006668D0): a creature never given a roam location answers position zero (its +0xCD0 zeroed when it
    /// is made) in its own area, not its own position.
    #[test]
    fn getroamlocation_0x006668d0_no_roam_set_gives_zero_in_its_own_area() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::new(10.0, 2.0, 0.0));
        let l = get_roam_location(&mut w, c);
        assert_eq!(
            (l.area, l.position, l.orientation),
            (area, Vec3::ZERO, Some(Vec3::ZERO))
        );
    }

    /// GetRoamLocation (0x006668D0): `GetCreatureById` (0x005D58C0) answers null for anything not a creature, and an id naming
    /// nothing; the `JZ` at 0x00666967 pushes the default `CScriptLocation` (0x007ABD00): area -1, both vectors zero.
    #[test]
    fn getroamlocation_0x006668d0_a_non_creature_gives_the_default_location() {
        let (mut w, area, _, _) = roaming_world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(1.0, 1.0, 0.0));
        w.get_mut(p).unwrap().roam = Some(crate::game::commands::Location {
            area,
            position: Vec3::new(7.0, 8.0, 0.0),
            ..crate::game::commands::Location::default()
        });
        let gone = w.add(ObjectType::Creature, "g", "g", area, Vec3::ZERO);
        w.destroy(gone);
        for o in [p, area, gone, crate::scripting::value::OBJECT_INVALID] {
            assert_eq!(
                get_roam_location(&mut w, o),
                crate::game::commands::Location::empty(),
                "{o}"
            );
        }
    }

    /// GetRoamLocation (0x006668D0) pops one object (0x00666934) and pushes one location (`StackPushEngineStructure` type 1,
    /// 0x006669B8), leaving the stack under it.
    #[test]
    fn getroamlocation_0x006668d0_pops_one_object_and_pushes_one_location() {
        let (mut w, _, _, c) = roaming_world();
        let hero = w.hero();
        let stack = crate::test_support::call_counted(
            &mut w,
            hero,
            crate::scripting::commands::names::GET_ROAM_LOCATION,
            &[O(c), I(77)],
            1,
        );
        assert_eq!(stack.len(), 2);
        assert_eq!(stack[0], I(77));
        assert!(matches!(
            stack[1],
            Value::Engine(crate::scripting::value::Engine {
                kind: crate::game::commands::LOCATION,
                ..
            })
        ));
    }

    /// GetRoamLocation (0x006668D0) after SetRoamLocation (0x00666A10): the position a script set comes back, in the
    /// creature's own area and with no orientation.
    #[test]
    fn getroamlocation_0x006668d0_reads_what_setroamlocation_wrote() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let id = w.keep(crate::world::state::engine_structures::EngineData::Location(
            crate::game::commands::Location {
                area: elsewhere,
                position: Vec3::new(6.0, 2.0, 1.0),
                ..crate::game::commands::Location::default()
            }
            .with_vector(Vec3::new(1.0, 0.0, 0.0)),
        ));
        let place = Value::Engine(crate::scripting::value::Engine {
            kind: crate::game::commands::LOCATION,
            id,
        });
        let hero = w.hero();
        call(
            &mut w,
            hero,
            crate::scripting::commands::names::SET_ROAM_LOCATION,
            &[O(c), place],
        );
        let l = get_roam_location(&mut w, c);
        assert_eq!(
            (l.area, l.position, l.orientation),
            (area, Vec3::new(6.0, 2.0, 1.0), Some(Vec3::ZERO))
        );
    }

    /// A location value kept in `w`: in `area`, at `position`, its orientation along x.
    fn place(w: &mut World, area: u32, position: Vec3) -> Value {
        let id = w.keep(crate::world::state::engine_structures::EngineData::Location(
            crate::game::commands::Location {
                area,
                position,
                ..crate::game::commands::Location::default()
            }
            .with_vector(Vec3::new(1.0, 0.0, 0.0)),
        ));
        Value::Engine(crate::scripting::value::Engine {
            kind: crate::game::commands::LOCATION,
            id,
        })
    }

    /// SetRoamLocation (0x00666A10) of `o` to `l`, run by the hero: what is left on the stack.
    fn set_roam_location(w: &mut World, o: u32, l: Value) -> Vec<Value> {
        let hero = w.hero();
        call(
            w,
            hero,
            crate::scripting::commands::names::SET_ROAM_LOCATION,
            &[O(o), l],
        )
    }

    /// SetRoamLocation (0x00666A10): a creature's roam position (+0xCD0..+0xCD8) takes the location's position (`MOVAPS` at
    /// 0x00666A81), which is what the creature's roam keeps.
    #[test]
    fn setroamlocation_0x00666a10_stores_the_position_on_a_creature() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let l = place(&mut w, area, Vec3::new(4.0, 5.0, 6.0));
        set_roam_location(&mut w, c, l);
        assert_eq!(
            w.get(c).unwrap().roam.map(|r| r.position),
            Some(Vec3::new(4.0, 5.0, 6.0))
        );
    }

    /// SetRoamLocation (0x00666A10): each call stores again (no test before the store at 0x00666A81), the last one standing.
    #[test]
    fn setroamlocation_0x00666a10_a_later_call_overwrites_the_position() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let first = place(&mut w, area, Vec3::new(1.0, 2.0, 3.0));
        let second = place(&mut w, area, Vec3::new(7.0, 8.0, 9.0));
        set_roam_location(&mut w, c, first);
        set_roam_location(&mut w, c, second);
        assert_eq!(get_roam_location(&mut w, c).position, Vec3::new(7.0, 8.0, 9.0));
    }

    /// SetRoamLocation (0x00666A10): `GetCreatureById` (0x005D58C0) answers null for anything not a creature and an id naming
    /// nothing; the `JZ` at 0x00666A62 stores nothing, and the call is no error (`XOR EAX, EAX` at 0x00666AA0).
    #[test]
    fn setroamlocation_0x00666a10_writes_nothing_on_a_non_creature() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let i = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
        for o in [p, i, area, w.module()] {
            let l = place(&mut w, area, Vec3::new(4.0, 5.0, 6.0));
            assert!(set_roam_location(&mut w, o, l).is_empty(), "{o}");
            assert!(w.get(o).unwrap().roam.is_none(), "{o}");
        }
        let gone = w.add(ObjectType::Creature, "g", "g", area, Vec3::ZERO);
        w.destroy(gone);
        for o in [gone, crate::scripting::value::OBJECT_INVALID] {
            let l = place(&mut w, area, Vec3::new(4.0, 5.0, 6.0));
            assert!(set_roam_location(&mut w, o, l).is_empty(), "{o}");
        }
    }

    /// SetRoamLocation (0x00666A10) pops the object (0x00666A25) and then the location (`StackPopEngineStructure` type 1,
    /// 0x00666A47), pushes nothing and leaves what is under them; the roam goes on the creature named, not the caller.
    #[test]
    fn setroamlocation_0x00666a10_pops_object_then_location_and_pushes_nothing() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let hero = w.hero();
        let d = w.add(ObjectType::Creature, "d", "d", area, Vec3::ZERO);
        let l = place(&mut w, area, Vec3::new(2.0, 2.0, 0.0));
        let stack = crate::test_support::call_counted(
            &mut w,
            hero,
            crate::scripting::commands::names::SET_ROAM_LOCATION,
            &[O(d), l, I(77)],
            2,
        );
        assert_eq!(stack, [I(77)]);
        assert_eq!(
            w.get(d).unwrap().roam.map(|r| r.position),
            Some(Vec3::new(2.0, 2.0, 0.0))
        );
        assert!(w.get(hero).unwrap().roam.is_none());
    }

    /// SetRoamRadius (0x00666AB0) of `o` to `r`, run by the hero: what is left on the stack.
    fn set_roam_radius(w: &mut World, o: u32, r: f32) -> Vec<Value> {
        let hero = w.hero();
        call(
            w,
            hero,
            crate::scripting::commands::names::SET_ROAM_RADIUS,
            &[O(o), Value::Float(r)],
        )
    }

    /// SetRoamRadius (0x00666AB0): a creature's +0xCE0 takes the float as given (`FLD`/`FSTP` at 0x00666AF8-0x00666AFC), no
    /// clamp: a zero and a negative are kept.
    #[test]
    fn setroamradius_0x00666ab0_stores_the_float_as_given_on_a_creature() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        for r in [7.5, 0.0, -3.0, 1000.0] {
            set_roam_radius(&mut w, c, r);
            assert_eq!(w.get(c).unwrap().roam_radius, r, "{r}");
        }
    }

    /// SetRoamRadius (0x00666AB0): each call stores again (no test before 0x00666AFC), the last one standing.
    #[test]
    fn setroamradius_0x00666ab0_a_later_call_overwrites_the_radius() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        set_roam_radius(&mut w, c, 4.0);
        set_roam_radius(&mut w, c, 9.0);
        assert_eq!(w.get(c).unwrap().roam_radius, 9.0);
    }

    /// SetRoamRadius (0x00666AB0): `GetCreatureById` (0x005D58C0) answers null for anything not a creature and an id naming
    /// nothing; the `JZ` at 0x00666AF6 stores nothing, and the call is no error (`XOR EAX, EAX` at 0x00666B02).
    #[test]
    fn setroamradius_0x00666ab0_writes_nothing_on_a_non_creature() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let i = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
        for o in [p, i, area, w.module()] {
            let before = w.get(o).unwrap().roam_radius;
            assert!(set_roam_radius(&mut w, o, 12.0).is_empty(), "{o}");
            assert_eq!(w.get(o).unwrap().roam_radius, before, "{o}");
        }
        let gone = w.add(ObjectType::Creature, "g", "g", area, Vec3::ZERO);
        w.destroy(gone);
        for o in [gone, crate::scripting::value::OBJECT_INVALID] {
            assert!(set_roam_radius(&mut w, o, 12.0).is_empty(), "{o}");
        }
    }

    /// SetRoamRadius (0x00666AB0) pops the object (0x00666ABD) and then the float (`StackPopFloat` at 0x00666ADC), pushes
    /// nothing and leaves what is under them; the radius goes on the creature named, not the caller.
    #[test]
    fn setroamradius_0x00666ab0_pops_object_then_float_and_pushes_nothing() {
        let mut w = World::default();
        let hero = w.hero();
        let d = w.add(ObjectType::Creature, "d", "d", w.module(), Vec3::ZERO);
        let before = w.get(hero).unwrap().roam_radius;
        let stack = crate::test_support::call_counted(
            &mut w,
            hero,
            crate::scripting::commands::names::SET_ROAM_RADIUS,
            &[O(d), Value::Float(6.0), I(77)],
            2,
        );
        assert_eq!(stack, [I(77)]);
        assert_eq!(w.get(d).unwrap().roam_radius, 6.0);
        assert_eq!(w.get(hero).unwrap().roam_radius, before);
    }

    /// ShowAsAllyOnMap (0x006665C0) on `o` with `v`, run by the hero.
    fn show_as_ally_on_map(w: &mut World, o: u32, v: i32) -> Vec<Value> {
        let hero = w.hero();
        call(
            w,
            hero,
            crate::scripting::commands::names::SHOW_AS_ALLY_ON_MAP,
            &[O(o), I(v)],
        )
    }

    /// ShowAsAllyOnMap (0x006665C0): a creature's +0xCB4 takes the int as a flag, any value other than 0 as 1 (`SETNZ DL` at
    /// 0x00666635), through the attribute's setter (slot +0x54, CALL at 0x0066663F).
    #[test]
    fn showasallyonmap_0x006665c0_stores_the_int_as_a_flag_on_a_creature() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        for (v, flag) in [(1, 1), (5, 1), (-1, 1)] {
            show_as_ally_on_map(&mut w, c, v);
            assert_eq!(w.get(c).unwrap().state["show_as_ally_on_map"], flag, "{v}");
        }
    }

    /// ShowAsAllyOnMap (0x006665C0): each call writes the attribute again, so a 0 clears what an earlier call set.
    #[test]
    fn showasallyonmap_0x006665c0_a_zero_clears_the_flag() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        show_as_ally_on_map(&mut w, c, 3);
        assert_eq!(w.get(c).unwrap().state["show_as_ally_on_map"], 1);
        show_as_ally_on_map(&mut w, c, 0);
        assert_eq!(w.get(c).unwrap().state["show_as_ally_on_map"], 0);
    }

    /// ShowAsAllyOnMap (0x006665C0): the flag it sets is the one `GetMinimapFlags` (0x006A4270) reads as 4 (+0xCB4), and
    /// cleared it gives none.
    #[test]
    fn showasallyonmap_0x006665c0_the_flag_is_minimap_flag_four() {
        let (mut w, hero, other) = minimap_world();
        show_as_ally_on_map(&mut w, other, 9);
        assert_eq!(super::get_minimap_flags(&w, other, hero), super::MINIMAP_ALLY);
        show_as_ally_on_map(&mut w, other, 0);
        assert_eq!(super::get_minimap_flags(&w, other, hero), super::MINIMAP_NONE);
    }

    /// ShowAsAllyOnMap (0x006665C0): the flag lists a perceived creature that is not hostile on the map
    /// (`CCParty::UpdateHostileIndicators` 0x00633E10), and a 0 takes it off again.
    #[test]
    fn showasallyonmap_0x006665c0_lists_a_perceived_friend_on_the_map() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let hero = w.hero();
        let friend = w.add(ObjectType::Creature, "f", "f", area, Vec3::new(10.0, 0.0, 0.0));
        w.get_mut(hero).unwrap().creature.perceived.push(friend);
        assert_eq!(crate::gui::panels::map::map_creatures(&w, &[hero], hero), [hero]);
        show_as_ally_on_map(&mut w, friend, 2);
        assert_eq!(
            crate::gui::panels::map::map_creatures(&w, &[hero], hero),
            [friend, hero]
        );
        show_as_ally_on_map(&mut w, friend, 0);
        assert_eq!(crate::gui::panels::map::map_creatures(&w, &[hero], hero), [hero]);
    }

    /// ShowAsAllyOnMap (0x006665C0): `GetCreatureById` (0x005D58C0) answers null for anything not a creature, and the `JZ` at
    /// 0x00666625 writes nothing; an id naming nothing is no error either (`XOR EAX, EAX` at 0x00666641).
    #[test]
    fn showasallyonmap_0x006665c0_writes_nothing_on_a_non_creature() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let mut others: Vec<u32> = [ObjectType::Placeable, ObjectType::Item, ObjectType::Trigger]
            .into_iter()
            .map(|k| w.add(k, "o", "o", area, Vec3::ZERO))
            .collect();
        others.extend([area, w.module()]);
        for o in others {
            assert!(show_as_ally_on_map(&mut w, o, 1).is_empty(), "{o}");
            assert!(!w.get(o).unwrap().state.contains_key("show_as_ally_on_map"), "{o}");
        }
        let gone = w.add(ObjectType::Creature, "g", "g", area, Vec3::ZERO);
        w.destroy(gone);
        for o in [gone, crate::scripting::value::OBJECT_INVALID] {
            assert!(show_as_ally_on_map(&mut w, o, 1).is_empty(), "{o}");
        }
    }

    /// ShowAsAllyOnMap (0x006665C0) pops the object (0x006665D5) and then the int (0x0066660E), pushes nothing, and leaves
    /// what is under them; the flag goes on the object named, not the caller.
    #[test]
    fn showasallyonmap_0x006665c0_pops_object_then_int_and_pushes_nothing() {
        let mut w = World::default();
        let hero = w.hero();
        let d = w.add(ObjectType::Creature, "d", "d", w.module(), Vec3::ZERO);
        let stack = crate::test_support::call_counted(
            &mut w,
            hero,
            crate::scripting::commands::names::SHOW_AS_ALLY_ON_MAP,
            &[O(d), I(1), I(77)],
            2,
        );
        assert_eq!(stack, [I(77)]);
        assert_eq!(w.get(d).unwrap().state["show_as_ally_on_map"], 1);
        assert!(!w.get(hero).unwrap().state.contains_key("show_as_ally_on_map"));
    }

    /// SetCreatureRank (0x00664520) pops the object first (0x0066453D) and the int after it (0x0066455C), and pushes nothing.
    #[test]
    fn setcreaturerank_0x00664520_pops_object_then_int_and_pushes_nothing() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let d = w.add(ObjectType::Creature, "d", "d", w.module(), Vec3::ZERO);
        assert!(call(&mut w, c, SET_CREATURE_RANK, &[O(d), I(3)]).is_empty());
        assert_eq!(w.get(d).unwrap().state["rank"], 3);
        assert!(!w.get(c).unwrap().state.contains_key("rank"));
    }

    /// The GetNearestObject* filters as the exe's 0x0067FEC0 applies them (lib-agent-2-nearest.md):
    /// perceived is the source's perceived set alone; hostility is an on/off switch (off finds
    /// everything, not the non-hostile); living is health above 0, so never an item; a count of 0
    /// is 1; the group -1 is any; tags compare without case.
    #[test]
    fn the_nearest_searches_filters() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let me = w.add(ObjectType::Creature, "me", "", area, Vec3::ZERO);
        let foe = w.add(ObjectType::Creature, "wolf", "", area, Vec3::new(5.0, 0.0, 0.0));
        let far_foe = w.add(ObjectType::Creature, "wolf", "", area, Vec3::new(9.0, 0.0, 0.0));
        let friend = w.add(ObjectType::Creature, "Wolf", "", area, Vec3::new(1.0, 0.0, 0.0));
        let item = w.add(ObjectType::Item, "wolf", "", area, Vec3::new(0.5, 0.0, 0.0));
        for (o, g) in [(me, 0), (foe, 4), (far_foe, 4), (friend, 0)] {
            w.get_mut(o).unwrap().state.insert("group", g);
        }
        w.set_hostile(0, 4, true);
        const ALL: i32 = -1;
        const CREATURE: i32 = 32;
        let ids = |v: Vec<Value>| match v.into_iter().next() {
            Some(Value::Array(_, items)) => items.to_vec(),
            other => panic!("{other:?}"),
        };
        // ByHostility(TRUE), perceived: only what `me` perceives; none yet.
        let by_hostility = |w: &mut World, hostile: i32, count: i32, perceived: i32| {
            ids(call(
                w,
                me,
                GET_NEAREST_OBJECT_BY_HOSTILITY,
                &[O(me), I(hostile), I(CREATURE), I(count), I(0), I(perceived), I(0)],
            ))
        };
        assert!(by_hostility(&mut w, 1, 5, 1).is_empty());
        w.get_mut(me).unwrap().creature.perceived = vec![far_foe];
        assert_eq!(by_hostility(&mut w, 1, 5, 1), [O(far_foe)]);
        // Not asking for perceived: both foes, nearest first.
        assert_eq!(by_hostility(&mut w, 1, 5, 0), [O(foe), O(far_foe)]);
        // Off: everything, the friend first (not "non-hostile only"); a count of 0 is 1.
        assert_eq!(by_hostility(&mut w, 0, 5, 0), [O(friend), O(foe), O(far_foe)]);
        assert_eq!(by_hostility(&mut w, 1, 0, 0), [O(foe)]);
        // GetNearestObject, living: the item (health -1) is never living.
        let nearest = |w: &mut World, living: i32| {
            ids(call(
                w,
                me,
                GET_NEAREST_OBJECT,
                &[O(me), I(ALL), I(1), I(living), I(0), I(0)],
            ))
        };
        assert_eq!(nearest(&mut w, 0), [O(item)]);
        assert_eq!(nearest(&mut w, 1), [O(friend)]);
        // ByTag compares without case (EqualsNoCase, 0x0067FEC0): "Wolf" is "wolf"; the item is not a creature.
        let by_tag = ids(call(
            &mut w,
            me,
            GET_NEAREST_OBJECT_BY_TAG,
            &[O(me), Value::String("wolf".into()), I(CREATURE), I(5), I(0), I(0), I(0)],
        ));
        assert_eq!(by_tag, [O(friend), O(foe), O(far_foe)]);
        // ByGroup -1 is any group.
        let by_group = ids(call(
            &mut w,
            me,
            GET_NEAREST_OBJECT_BY_GROUP,
            &[O(me), I(-1), I(CREATURE), I(5), I(0), I(0), I(0)],
        ));
        assert_eq!(by_group.len(), 3);
    }

    /// A source creature in an area with three creatures at x 1, 2 and 3 in groups 0, 4 and 4; the area, the source and
    /// the three, nearest first.
    fn nearest_scene() -> (World, u32, u32, [u32; 3]) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let me = w.add(ObjectType::Creature, "me", "", area, Vec3::ZERO);
        let near = w.add(ObjectType::Creature, "near", "", area, Vec3::new(1.0, 0.0, 0.0));
        let mid = w.add(ObjectType::Creature, "mid", "", area, Vec3::new(2.0, 0.0, 0.0));
        let far = w.add(ObjectType::Creature, "far", "", area, Vec3::new(3.0, 0.0, 0.0));
        for (o, g) in [(me, 0), (near, 0), (mid, 4), (far, 4)] {
            w.get_mut(o).unwrap().state.insert("group", g);
        }
        (w, area, me, [near, mid, far])
    }

    fn nearest_ids(v: Vec<Value>) -> Vec<Value> {
        match v.as_slice() {
            [Value::Array(0x43, items)] => items.to_vec(),
            other => panic!("{other:?}"),
        }
    }

    /// The handler (0x00671510) pops the source, then the command's own argument (436's group), then the type mask and the
    /// count, then living, perceived and include-self.
    #[test]
    fn get_nearest_objects_pops_source_argument_type_then_count() {
        let (mut w, _, me, [near, mid, far]) = nearest_scene();
        let creature = ObjectType::Creature.bit();
        let args = [O(me), I(4), I(creature), I(5), I(0), I(0), I(0)];
        assert_eq!(
            nearest_ids(call(&mut w, me, GET_NEAREST_OBJECT_BY_GROUP, &args)),
            [O(mid), O(far)]
        );
        // 435's own argument is a tag string (0x0067163C), in the same place.
        let args = [O(me), Value::String("mid".into()), I(creature), I(5), I(0), I(0), I(0)];
        assert_eq!(
            nearest_ids(call(&mut w, me, GET_NEAREST_OBJECT_BY_TAG, &args)),
            [O(mid)]
        );
        // Include-self, the last popped: the source comes first, at distance 0.
        let args = [O(me), I(creature), I(2), I(0), I(0), I(1)];
        assert_eq!(
            nearest_ids(call(&mut w, me, GET_NEAREST_OBJECT, &args)),
            [O(me), O(near)]
        );
    }

    /// A count of 0 or less is 1 (0x006716A7 to 0x006716AD).
    #[test]
    fn get_nearest_objects_count_below_one_is_one() {
        let (mut w, _, me, [near, ..]) = nearest_scene();
        for count in [0, -3] {
            let got = call(
                &mut w,
                me,
                GET_NEAREST_OBJECT,
                &[O(me), I(-1), I(count), I(0), I(0), I(0)],
            );
            assert_eq!(nearest_ids(got), [O(near)], "count {count}");
        }
    }

    /// The ids are cut to the count (0x00671843 to 0x00671856): two of three, the nearest.
    #[test]
    fn get_nearest_objects_cuts_to_the_count() {
        let (mut w, _, me, [near, mid, _]) = nearest_scene();
        let got = call(&mut w, me, GET_NEAREST_OBJECT, &[O(me), I(-1), I(2), I(0), I(0), I(0)]);
        assert_eq!(nearest_ids(got), [O(near), O(mid)]);
    }

    /// The source is found by `GetObjectById` (0x006717B7): an area is none, and the empty array is pushed (`JZ` at
    /// 0x006717C0), though objects stand in the area that holds it.
    #[test]
    fn get_nearest_objects_from_an_area_is_empty() {
        let (mut w, area, me, _) = nearest_scene();
        w.add(ObjectType::Area, "b", "b", w.module(), Vec3::new(1.0, 0.0, 0.0));
        let got = call(
            &mut w,
            me,
            GET_NEAREST_OBJECT,
            &[O(area), I(-1), I(5), I(0), I(0), I(0)],
        );
        assert_eq!(got, [Value::array(0x43, vec![])]);
    }

    /// A source whose area id names no area (`CCObject::Area` 0x00695180 at 0x006717C4, `JZ` at 0x006717CB) finds nothing,
    /// though another object shares its area id.
    #[test]
    fn get_nearest_objects_from_an_object_in_no_area_is_empty() {
        let mut w = World::default();
        let me = w.add(ObjectType::Creature, "me", "", w.module(), Vec3::ZERO);
        w.add(ObjectType::Creature, "other", "", w.module(), Vec3::new(1.0, 0.0, 0.0));
        let got = call(&mut w, me, GET_NEAREST_OBJECT, &[O(me), I(-1), I(5), I(0), I(0), I(0)]);
        assert_eq!(got, [Value::array(0x43, vec![])]);
    }

    /// 434 pops a location (0x006715DC), then the type mask and the count, and searches the location's area from the
    /// location's position (`CCArea::GetNearestObjectsToLocation` 0x00684DD0 at 0x00671731): the creatures of that area by
    /// their distance from x 1.6, not the placeable there nor a creature of another area; the count floors at 1 and cuts.
    #[test]
    fn get_nearest_objects_to_location_searches_the_locations_area_from_its_position() {
        let (mut w, area, me, [near, mid, far]) = nearest_scene();
        let at = Vec3::new(1.6, 0.0, 0.0);
        w.add(ObjectType::Placeable, "p", "", area, at);
        let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        w.add(ObjectType::Creature, "other", "", elsewhere, at);
        let creature = ObjectType::Creature.bit();
        let mut to_location = |count: i32| {
            let l = place(&mut w, area, at);
            nearest_ids(call(
                &mut w,
                me,
                crate::scripting::commands::names::GET_NEAREST_OBJECT_TO_LOCATION,
                &[l, I(creature), I(count)],
            ))
        };
        assert_eq!(to_location(5), [O(mid), O(near), O(far), O(me)]);
        assert_eq!(to_location(2), [O(mid), O(near)]);
        assert_eq!(to_location(0), [O(mid)]);
    }

    /// 434 finds the location's area by `GetGameObjectById` (0x0067170E): an id that names no game object searches nothing
    /// (`JZ` at 0x00671715), and the empty array is pushed, though objects carry that id as their area.
    #[test]
    fn get_nearest_objects_to_location_in_no_area_is_empty() {
        let mut w = World::default();
        let nowhere = crate::scripting::value::OBJECT_INVALID;
        let me = w.add(ObjectType::Creature, "me", "", nowhere, Vec3::ZERO);
        w.add(ObjectType::Creature, "other", "", nowhere, Vec3::new(1.0, 0.0, 0.0));
        let l = place(&mut w, nowhere, Vec3::new(0.5, 0.0, 0.0));
        let command = crate::scripting::commands::names::GET_NEAREST_OBJECT_TO_LOCATION;
        let got = call(&mut w, me, command, &[l, I(-1), I(5)]);
        assert_eq!(got, [Value::array(0x43, vec![])]);
    }

    /// `ObjectPassesSearchFilter` (0x0067FEC0, 0x0067FEEC to 0x0067FEFE): the candidate's type bit must be in the mask; -1 holds
    /// every type.
    #[test]
    fn object_passes_search_filter_0x0067fec0_tests_the_type_bit() {
        let (mut w, area, me, [near, ..]) = nearest_scene();
        let p = w.add(ObjectType::Placeable, "p", "", area, Vec3::new(0.5, 0.0, 0.0));
        let placeable = ObjectType::Placeable.bit();
        let creature = ObjectType::Creature.bit();
        let nearest = |w: &mut World, mask: i32| {
            nearest_ids(call(
                w,
                me,
                GET_NEAREST_OBJECT,
                &[O(me), I(mask), I(1), I(0), I(0), I(0)],
            ))
        };
        assert_eq!(nearest(&mut w, placeable), [O(p)]);
        assert_eq!(nearest(&mut w, creature), [O(near)]);
        assert_eq!(nearest(&mut w, -1), [O(p)]);
    }

    /// `ObjectPassesSearchFilter` (0x0067FEC0, 0x0067FF31): a group other than -1 must be the candidate's (+0x3C0), an object
    /// that is no creature included.
    #[test]
    fn object_passes_search_filter_0x0067fec0_tests_the_group() {
        let (mut w, area, me, [near, mid, far]) = nearest_scene();
        let p = w.add(ObjectType::Placeable, "p", "", area, Vec3::new(0.5, 0.0, 0.0));
        w.get_mut(p).unwrap().state.insert("group", 4);
        let by_group = |w: &mut World, group: i32| {
            let args = [O(me), I(group), I(-1), I(5), I(0), I(0), I(0)];
            nearest_ids(call(w, me, GET_NEAREST_OBJECT_BY_GROUP, &args))
        };
        assert_eq!(by_group(&mut w, 4), [O(p), O(mid), O(far)]);
        assert_eq!(by_group(&mut w, 0), [O(near)]);
    }

    /// `ObjectPassesSearchFilter` (0x0067FEC0, 0x0067FF4E to 0x0067FF8C): hostility asks both candidate and source to be creatures
    /// (slot +0x10) and the candidate hostile to the source; a placeable of a hostile group is not found.
    #[test]
    fn object_passes_search_filter_0x0067fec0_hostility_needs_two_creatures() {
        let (mut w, area, me, [_, mid, far]) = nearest_scene();
        let p = w.add(ObjectType::Placeable, "p", "", area, Vec3::new(0.5, 0.0, 0.0));
        w.get_mut(p).unwrap().state.insert("group", 4);
        w.set_hostile(0, 4, true);
        let args = [O(me), I(1), I(-1), I(5), I(0), I(0), I(0)];
        assert_eq!(
            nearest_ids(call(&mut w, me, GET_NEAREST_OBJECT_BY_HOSTILITY, &args)),
            [O(mid), O(far)]
        );
    }

    /// `ObjectPassesSearchFilter` (0x0067FEC0, 0x0067FFA0): living is `ForScript_IsDead` (0x00695300) false, health above 0; a
    /// creature at 0 health is passed over.
    #[test]
    fn object_passes_search_filter_0x0067fec0_living_skips_the_dead() {
        let (mut w, _, me, [near, mid, _]) = nearest_scene();
        crate::test_support::set_health(&mut w, near, 0.0);
        crate::test_support::set_health(&mut w, mid, 5.0);
        let args = [O(me), I(-1), I(1), I(1), I(0), I(0)];
        assert_eq!(nearest_ids(call(&mut w, me, GET_NEAREST_OBJECT, &args)), [O(mid)]);
    }

    /// `ObjectPassesSearchFilter` (0x0067FEC0, 0x0067FFD9): perceived is membership of the source creature's set (+0xC18) alone:
    /// the far creature perceived is found, the nearer ones not.
    #[test]
    fn object_passes_search_filter_0x0067fec0_perceived_is_the_set_alone() {
        let (mut w, _, me, [_, _, far]) = nearest_scene();
        w.get_mut(me).unwrap().creature.perceived = vec![far];
        let args = [O(me), I(-1), I(5), I(0), I(1), I(0)];
        assert_eq!(nearest_ids(call(&mut w, me, GET_NEAREST_OBJECT, &args)), [O(far)]);
    }

    /// The group starts at -1 and the hostility at 0 (0x0067156E, 0x00671572): GetNearestObject finds every group, hostile or
    /// not; ByHostility's int is on for any value but 0 (the filter's test, 0x0067FEC0).
    #[test]
    fn get_nearest_objects_defaults_any_group_and_hostility_off() {
        let (mut w, _, me, [near, mid, far]) = nearest_scene();
        w.set_hostile(0, 4, true);
        let creature = ObjectType::Creature.bit();
        let got = call(
            &mut w,
            me,
            GET_NEAREST_OBJECT,
            &[O(me), I(creature), I(5), I(0), I(0), I(0)],
        );
        assert_eq!(nearest_ids(got), [O(near), O(mid), O(far)]);
        let args = [O(me), I(2), I(creature), I(5), I(0), I(0), I(0)];
        assert_eq!(
            nearest_ids(call(&mut w, me, GET_NEAREST_OBJECT_BY_HOSTILITY, &args)),
            [O(mid), O(far)]
        );
    }

    /// SetCreatureIsStatue (`SetIsStatue` 0x0069F4A0): a creature made a statue stops what it is doing, and the byte is a flag.
    #[test]
    fn a_statue_ends_what_the_creature_was_doing() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        w.get_mut(c).unwrap().current = Some(crate::game::commands::CommandData {
            kind: crate::game::commands::PLAY_ANIMATION,
            ..Default::default()
        });
        call(&mut w, c, SET_CREATURE_IS_STATUE, &[O(c), I(7)]);
        assert!(w.get(c).unwrap().current.is_none(), "the command under way is ended");
        assert_eq!(
            w.get(c).unwrap().state.get("statue"),
            Some(&1),
            "the byte is value != 0"
        );
        w.get_mut(c).unwrap().current = Some(crate::game::commands::CommandData::default());
        call(&mut w, c, SET_CREATURE_IS_STATUE, &[O(c), I(0)]);
        assert!(
            w.get(c).unwrap().current.is_some(),
            "being made a creature again clears nothing"
        );
    }

    /// A creature with no command, made in a fresh world.
    fn statue_creature() -> (World, u32) {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        (w, c)
    }

    /// A command of `kind`, static (+0xC) or not.
    fn statue_command(kind: i32, is_static: bool) -> crate::game::commands::CommandData {
        crate::game::commands::CommandData {
            kind,
            is_static,
            ..Default::default()
        }
    }

    /// `CCCreature::SetIsStatue` (0x0069F4A0) writes the statue byte +0xC94 first, whichever way (`MOV byte [ESI + 0xC94], AL`
    /// at 0x0069F4A9): called directly, the state "statue" is 1 for a statue and 0 for a creature made one again.
    #[test]
    fn set_is_statue_0x0069f4a0_writes_the_statue_byte_either_way() {
        let (mut w, c) = statue_creature();
        super::set_is_statue(&mut w, c, true);
        assert_eq!(w.get(c).unwrap().state.get("statue"), Some(&1));
        super::set_is_statue(&mut w, c, false);
        assert_eq!(w.get(c).unwrap().state.get("statue"), Some(&0));
    }

    /// Made a statue, `ClearAllCommands(1, 1)` (PUSH 1 / PUSH 1 / CALL 0x0073C930 at 0x0069F4B3): the queued commands that are
    /// not static are dropped and a static one kept (0x0073C985), and the command under way is ended even when static.
    #[test]
    fn set_is_statue_0x0069f4a0_hard_clears_a_new_statue_static_included() {
        let (mut w, c) = statue_creature();
        w.add_command(c, statue_command(crate::game::commands::PLAY_ANIMATION, false));
        w.add_command(c, statue_command(crate::game::commands::SHEATHING, true));
        w.get_mut(c).unwrap().current = Some(statue_command(crate::game::commands::PLAY_ANIMATION, true));
        super::set_is_statue(&mut w, c, true);
        let o = w.get(c).unwrap();
        assert!(o.current.is_none(), "the static command under way is ended");
        let kept: Vec<i32> = o.commands.iter().map(|c| c.kind).collect();
        assert_eq!(
            kept,
            [crate::game::commands::SHEATHING],
            "only the static queued command is kept"
        );
    }

    /// Made a creature again, nothing is cleared: the `JZ 0x0069F508` at 0x0069F4AF skips the `ClearAllCommands` call.
    #[test]
    fn set_is_statue_0x0069f4a0_clears_nothing_for_a_creature_again() {
        let (mut w, c) = statue_creature();
        w.get_mut(c).unwrap().state.insert("statue", 1);
        w.add_command(c, statue_command(crate::game::commands::PLAY_ANIMATION, false));
        w.get_mut(c).unwrap().current = Some(statue_command(crate::game::commands::PLAY_ANIMATION, false));
        super::set_is_statue(&mut w, c, false);
        let o = w.get(c).unwrap();
        assert!(o.current.is_some());
        assert_eq!(o.commands.len(), 1);
    }

    /// A statue's freeze (pause 0x0069F4C9, replay 0x0069F4F1, speed 0 0x0069F500) is queued for the host as (creature, true).
    #[test]
    fn set_is_statue_0x0069f4a0_queues_a_statues_freeze() {
        let (mut w, c) = statue_creature();
        super::set_is_statue(&mut w, c, true);
        assert_eq!(w.statues, [(c, true)]);
    }

    /// A creature made one again has its thaw (unpause 0x0069F515, speed 1 0x0069F524) queued for the host as (creature, false).
    #[test]
    fn set_is_statue_0x0069f4a0_queues_a_creatures_thaw() {
        let (mut w, c) = statue_creature();
        w.get_mut(c).unwrap().state.insert("statue", 1);
        super::set_is_statue(&mut w, c, false);
        assert_eq!(w.statues, [(c, false)]);
    }

    /// Each call queues its own change, in call order: a freeze then a thaw reach the host as two changes, that order.
    #[test]
    fn set_is_statue_0x0069f4a0_queues_each_change_in_order() {
        let (mut w, c) = statue_creature();
        super::set_is_statue(&mut w, c, true);
        super::set_is_statue(&mut w, c, false);
        assert_eq!(w.statues, [(c, true), (c, false)]);
    }

    /// The byte's old value is never tested (nothing before the `JZ` at 0x0069F4AF reads +0xC94): a statue made one again
    /// is cleared again and its freeze queued again.
    #[test]
    fn set_is_statue_0x0069f4a0_applies_an_unchanged_value_again() {
        let (mut w, c) = statue_creature();
        super::set_is_statue(&mut w, c, true);
        w.add_command(c, statue_command(crate::game::commands::PLAY_ANIMATION, false));
        super::set_is_statue(&mut w, c, true);
        assert!(w.get(c).unwrap().commands.is_empty(), "the second call clears again");
        assert_eq!(w.statues, [(c, true), (c, true)]);
    }

    /// `SetIsStatue` is a `CCCreature` method (its callers 0x0066BE50 and 0x006C04C0 reach it for a creature alone): a
    /// placeable is given no byte, keeps its commands and queues nothing.
    #[test]
    fn set_is_statue_0x0069f4a0_leaves_a_thing_not_a_creature() {
        let mut w = World::default();
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        w.add_command(p, statue_command(crate::game::commands::PLAY_ANIMATION, false));
        super::set_is_statue(&mut w, p, true);
        let o = w.get(p).unwrap();
        assert_eq!(o.state.get("statue"), None);
        assert_eq!(o.commands.len(), 1);
        assert!(w.statues.is_empty());
    }

    /// A world with a creature outside the party, none of its minimap bytes set, and the hero.
    fn minimap_world() -> (World, u32, u32) {
        let mut w = World::default();
        let hero = w.hero();
        let other = w.add(ObjectType::Creature, "o", "o", w.module(), Vec3::ZERO);
        (w, hero, other)
    }

    /// `CCCreature::GetMinimapFlags` (0x006A4270): with none of +0x4E8, +0x4F8, +0xCB4 set and not the controlled one, 0.
    #[test]
    fn get_minimap_flags_no_flag_set_answers_zero() {
        let (w, hero, other) = minimap_world();
        assert_eq!(super::get_minimap_flags(&w, other, hero), super::MINIMAP_NONE);
    }

    /// `CCCreature::GetMinimapFlags` (0x006A4270): the cached hostile byte +0x4E8 adds 1 (0x006A42CE, 0x006A42D9).
    #[test]
    fn get_minimap_flags_the_hostile_byte_adds_one() {
        let (mut w, hero, other) = minimap_world();
        w.get_mut(other)
            .unwrap()
            .state
            .insert(crate::game::combat::perception::IS_HOSTILE, 1);
        assert_eq!(super::get_minimap_flags(&w, other, hero), super::MINIMAP_HOSTILE);
    }

    /// `CCCreature::GetMinimapFlags` (0x006A4270): the in-party byte +0x4F8 (`CCParty::IsInParty`) adds 2 (0x006A42C9): a
    /// follower made ACTIVE, not the controlled creature.
    #[test]
    fn get_minimap_flags_the_in_party_byte_adds_two() {
        let (mut w, hero, other) = minimap_world();
        crate::game::party::membership::set_follower_state(&mut w, other, crate::game::party::membership::ACTIVE);
        assert_eq!(super::get_minimap_flags(&w, other, hero), super::MINIMAP_PARTY);
    }

    /// `CCCreature::GetMinimapFlags` (0x006A4270): ShowAsAllyOnMap's byte +0xCB4 adds 4 (0x006A42B5).
    #[test]
    fn get_minimap_flags_shown_as_ally_adds_four() {
        let (mut w, hero, other) = minimap_world();
        w.get_mut(other).unwrap().state.insert("show_as_ally_on_map", 1);
        assert_eq!(super::get_minimap_flags(&w, other, hero), super::MINIMAP_ALLY);
    }

    /// `CCCreature::GetMinimapFlags` (0x006A4270): the creature's own id equal to `GetControlledCreatureId` adds 8 (SETNZ,
    /// SUB 1, AND 8 at 0x006A4297-0x006A42A3); the same creature with another controlled gets no 8.
    #[test]
    fn get_minimap_flags_the_controlled_creature_adds_eight() {
        let (w, hero, other) = minimap_world();
        assert_eq!(super::get_minimap_flags(&w, other, other), super::MINIMAP_CONTROLLED);
        assert_eq!(super::get_minimap_flags(&w, other, hero), super::MINIMAP_NONE);
    }

    /// `CCCreature::GetMinimapFlags` (0x006A4270): the four bits add independently, all set giving 15.
    #[test]
    fn get_minimap_flags_all_bits_add_together() {
        let (mut w, _, other) = minimap_world();
        crate::game::party::membership::set_follower_state(&mut w, other, crate::game::party::membership::ACTIVE);
        w.get_mut(other)
            .unwrap()
            .state
            .insert(crate::game::combat::perception::IS_HOSTILE, 1);
        w.get_mut(other).unwrap().state.insert("show_as_ally_on_map", 1);
        assert_eq!(
            super::get_minimap_flags(&w, other, other),
            super::MINIMAP_HOSTILE | super::MINIMAP_PARTY | super::MINIMAP_ALLY | super::MINIMAP_CONTROLLED
        );
        assert_eq!(super::get_minimap_flags(&w, other, other), 15);
    }

    /// `CCCreature::GetMinimapFlags` (0x006A4270): with no client app the controlled id is -1 (`OR EDI,-1` 0x006A427F), so
    /// no creature, the hero included, gets 8.
    #[test]
    fn get_minimap_flags_no_controlled_creature_gives_no_eight() {
        let (w, hero, other) = minimap_world();
        let none = crate::scripting::value::OBJECT_INVALID;
        assert_eq!(super::get_minimap_flags(&w, hero, none), super::MINIMAP_PARTY);
        assert_eq!(super::get_minimap_flags(&w, other, none), super::MINIMAP_NONE);
    }

    /// `CCCreature::OnItemRemoved` (0x006A2FA0): only the active party's members, and holders that are no creature, are told of
    /// an item leaving them.
    #[test]
    fn a_creature_outside_the_party_is_not_told_of_a_removal() {
        let mut w = World::default();
        let hero = w.hero();
        let stranger = w.add(ObjectType::Creature, "s", "s", w.module(), Vec3::ZERO);
        let chest = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        assert!(super::raises_item_removed(&w, hero));
        assert!(!super::raises_item_removed(&w, stranger));
        assert!(super::raises_item_removed(&w, chest));
    }

    /// An item of no base, held by `holder` in its own list (not the party's pack).
    fn held_item(w: &mut World, holder: u32) -> u32 {
        let item = w.add(
            ObjectType::Item,
            "i",
            "i",
            crate::scripting::value::OBJECT_INVALID,
            Vec3::ZERO,
        );
        let mut data = crate::game::items::ItemData::of(&crate::game::items::ItemTemplate::default());
        data.owner = holder;
        w.get_mut(item).unwrap().item = Some(data);
        w.get_mut(holder).unwrap().inventory.push(item);
        item
    }

    /// Removes `item` from its holder and answers who was told INVENTORY_REMOVED of it.
    fn told_of_removal(w: &mut World, item: u32) -> Vec<u32> {
        crate::scripting::commands::Functions::new(w).take_item(item);
        w.pending_events()
            .into_iter()
            .filter(|(_, q)| q.event.kind == crate::game::items::EVENT_INVENTORY_REMOVED && q.event.objects == [item])
            .map(|(to, _)| to)
            .collect()
    }

    /// `CCCreature::OnItemRemoved` (0x006A2FA0): a party member is told INVENTORY_REMOVED. The JNZ at 0x006A2FF2 skips the
    /// flag, and the base call (0x007633C0) raises the event.
    #[test]
    fn a_party_member_is_told_of_an_item_leaving_it() {
        let mut w = World::default();
        let hero = w.hero();
        let item = held_item(&mut w, hero);
        assert!(!told_of_removal(&mut w, item).is_empty());
    }

    /// `CCCreature::OnItemRemoved` (0x006A2FA0): with no party (`GetParty` 0x006A2CC0 answering 0, the JZ at 0x006A2FD4), a
    /// creature outside any party is still told: the flag 0x2 is not set.
    #[test]
    fn with_no_party_a_creature_is_told_of_a_removal() {
        let mut w = World::default();
        let party = w.party();
        w.destroy(party);
        let stranger = w.add(ObjectType::Creature, "s", "s", w.module(), Vec3::ZERO);
        let item = held_item(&mut w, stranger);
        assert_eq!(told_of_removal(&mut w, item), [stranger]);
    }

    /// `CCCreature::OnItemRemoved` (0x006A2FA0): with a party, a creature outside it is told nothing. The flag 0x2 is ORed in
    /// at 0x006A2FFB, and `RaiseInventoryRemovedEvent` (0x00763240) checks it at 0x00763263.
    #[test]
    fn with_a_party_a_creature_outside_it_is_told_nothing() {
        let mut w = World::default();
        let stranger = w.add(ObjectType::Creature, "s", "s", w.module(), Vec3::ZERO);
        let item = held_item(&mut w, stranger);
        assert!(told_of_removal(&mut w, item).is_empty());
    }

    /// `CCCreature::OnItemRemoved` (0x006A2FA0) puts the flags back (0x006A301B): after a silenced removal the flags are
    /// as before, and a placeable's removal and a party member's are still raised.
    #[test]
    fn a_silenced_removal_leaves_the_flags_as_they_were() {
        let mut w = World::default();
        let hero = w.hero();
        let stranger = w.add(ObjectType::Creature, "s", "s", w.module(), Vec3::ZERO);
        let chest = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        let flags = w.inventory_flags;
        let silenced = held_item(&mut w, stranger);
        assert!(told_of_removal(&mut w, silenced).is_empty());
        assert_eq!(w.inventory_flags, flags);
        let stored = held_item(&mut w, chest);
        assert_eq!(told_of_removal(&mut w, stored), [chest]);
        let worn = held_item(&mut w, hero);
        assert!(!told_of_removal(&mut w, worn).is_empty());
    }

    /// `CCCreature::OnItemRemoved` (0x006A2FA0) is the creature's override alone: a placeable (`CCPlaceable::OnItemRemoved`
    /// 0x0074FC60 goes to the base 0x007633C0 with no party check) is told of a removal with a party it is not in, and with
    /// none.
    #[test]
    fn a_placeable_is_told_of_a_removal_whatever_the_party() {
        let mut w = World::default();
        let chest = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        let first = held_item(&mut w, chest);
        assert_eq!(told_of_removal(&mut w, first), [chest]);
        let party = w.party();
        w.destroy(party);
        let second = held_item(&mut w, chest);
        assert_eq!(told_of_removal(&mut w, second), [chest]);
    }

    /// An item of no base held by nothing, added to `to`; answers it and who was told INVENTORY_ADDED of it (queued: no 0x400).
    fn told_of_add(w: &mut World, to: u32) -> (u32, Vec<u32>) {
        let item = w.add(
            ObjectType::Item,
            "i",
            "i",
            crate::scripting::value::OBJECT_INVALID,
            Vec3::ZERO,
        );
        w.get_mut(item).unwrap().item = Some(crate::game::items::ItemData::of(
            &crate::game::items::ItemTemplate::default(),
        ));
        crate::scripting::commands::Functions::new(w).add_item(item, to);
        let told = w
            .pending_events()
            .into_iter()
            .filter(|(_, q)| q.event.kind == crate::game::items::EVENT_INVENTORY_ADDED && q.event.objects == [item])
            .map(|(to, _)| to)
            .collect();
        (item, told)
    }

    /// `CCCreature::OnItemAdded` (0x006A2EE0): a creature active in the party (`IsInParty` 0x00631830 nonzero, the JZ at
    /// 0x006A2F32 not taken) gets the base call (0x00763390) with the flags as they are, so the add is told.
    #[test]
    fn on_item_added_0x006a2ee0_tells_an_active_party_member() {
        let mut w = World::default();
        let hero = w.hero();
        assert!(super::raises_item_added(&w, hero));
        let (_, told) = told_of_add(&mut w, hero);
        assert!(!told.is_empty());
    }

    /// `CCCreature::OnItemAdded` (0x006A2EE0): a creature with its own inventory, not in the party, has the base call run
    /// under the flags | 0x2 (0x006A2F5B), which `RaiseInventoryAddedEvent` (0x00763100) tests at 0x00763123: told nothing.
    #[test]
    fn on_item_added_0x006a2ee0_tells_a_creature_outside_the_party_nothing() {
        let mut w = World::default();
        let stranger = w.add(ObjectType::Creature, "s", "s", w.module(), Vec3::ZERO);
        assert!(!super::raises_item_added(&w, stranger));
        let (_, told) = told_of_add(&mut w, stranger);
        assert!(told.is_empty());
    }

    /// `CCCreature::OnItemAdded` (0x006A2EE0): with no party (`GetParty` 0x006A2CC0 answering 0, the JZ at 0x006A2F14) the
    /// flag 0x2 is set too, so a creature is told nothing, unlike a removal (0x006A2FA0), which with no party tells.
    #[test]
    fn on_item_added_0x006a2ee0_with_no_party_tells_a_creature_nothing() {
        let mut w = World::default();
        let party = w.party();
        w.destroy(party);
        let stranger = w.add(ObjectType::Creature, "s", "s", w.module(), Vec3::ZERO);
        let (_, told) = told_of_add(&mut w, stranger);
        assert!(told.is_empty());
        let item = held_item(&mut w, stranger);
        assert_eq!(told_of_removal(&mut w, item), [stranger]);
    }

    /// `CCCreature::OnItemAdded` (0x006A2EE0) puts the flags back after the silenced call (0x006A2F7B): they are as before,
    /// and a party member's add after it is still told.
    #[test]
    fn on_item_added_0x006a2ee0_restores_the_flags() {
        let mut w = World::default();
        let hero = w.hero();
        let stranger = w.add(ObjectType::Creature, "s", "s", w.module(), Vec3::ZERO);
        let flags = w.inventory_flags;
        let (_, told) = told_of_add(&mut w, stranger);
        assert!(told.is_empty());
        assert_eq!(w.inventory_flags, flags);
        let (_, told) = told_of_add(&mut w, hero);
        assert!(!told.is_empty());
    }

    /// `CCCreature::OnItemAdded` (0x006A2EE0) silences only the event: the item it is told of is already placed (the success
    /// tail of `ItemLocation::Add` 0x00762240 calls it), so a stranger still holds what it was given.
    #[test]
    fn on_item_added_0x006a2ee0_a_silenced_add_still_places_the_item() {
        let mut w = World::default();
        let stranger = w.add(ObjectType::Creature, "s", "s", w.module(), Vec3::ZERO);
        let (item, _) = told_of_add(&mut w, stranger);
        assert!(w.backpack(stranger).contains(&item));
    }

    /// A pool member's backpack is the party's (`pack_of`), whose possessor is `CCParty` (`CCParty::OnItemAdded` 0x006313A0),
    /// not the creature's 0x006A2EE0: an add into a member at camp (AVAILABLE, in the pool but not the active party) is told
    /// to the party, as any add to the party's pack.
    #[test]
    fn on_item_added_0x006a2ee0_is_not_the_possessor_of_a_pool_member_at_camp() {
        let mut w = World::default();
        let party = w.party();
        let member = w.add(ObjectType::Creature, "m", "m", w.module(), Vec3::ZERO);
        w.get_mut(member)
            .unwrap()
            .state
            .insert("follower_state", crate::game::party::membership::AVAILABLE);
        assert!(!crate::game::party::membership::in_party(&w, member));
        assert!(super::raises_item_added(&w, member));
        let (item, told) = told_of_add(&mut w, member);
        assert!(told.contains(&party), "{told:?}");
        assert!(w.backpack(member).contains(&item));
    }

    /// `GetShownInRoom` (0x006A0E70) and `IsWithinCameraRange` (0x006A3E80).
    #[test]
    fn what_a_creature_shows_and_when() {
        let mut w = World::default();
        let hero = w.hero();
        let other = w.add(ObjectType::Creature, "o", "o", w.module(), Vec3::ZERO);
        // A stealthed creature is hidden unless it is in the party, in a room in view.
        w.get_mut(other).unwrap().state.insert("stealth", 1);
        w.get_mut(hero).unwrap().state.insert("stealth", 1);
        super::set_shown_in_room(&mut w, other, true);
        super::set_shown_in_room(&mut w, hero, true);
        assert!(!super::shown_in_room(&w, other));
        assert!(super::shown_in_room(&w, hero));
        w.get_mut(other).unwrap().state.insert("stealth", 0);
        assert!(super::shown_in_room(&w, other));
        super::set_shown_in_room(&mut w, other, false);
        assert!(!super::shown_in_room(&w, other), "a room out of view hides anyone");
        // Within the camera's range only once the party has seen it.
        assert!(!super::within_camera_range(&w, other, true));
        w.get_mut(other).unwrap().creature.seen_by_party = true;
        assert!(super::within_camera_range(&w, other, true));
        assert!(!super::within_camera_range(&w, other, false));
    }

    /// A creature, dead and with money to loot, interactive as a creature is by default.
    fn lootable_corpse() -> (World, u32) {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        w.set_dead_for_test(c, true);
        w.set_money(c, 5);
        (w, c)
    }

    /// `ShouldShowInteractiveEffect` (0x006BA840): `HasLootableItems` true, slot 0x1D0 (`IsDead`) 1 and +0x42C set: true.
    #[test]
    fn a_dead_interactive_creature_with_loot_shows_the_interactive_effect() {
        let (mut w, c) = lootable_corpse();
        assert!(super::creature_should_show_interactive_effect(&w, c));
        w.get_mut(c).unwrap().state.insert("interactive", 1);
        assert!(super::creature_should_show_interactive_effect(&w, c));
    }

    /// 0x006BA85B: slot 0x1D0 (`IsDead` 0x006A3660) answering anything but 1 gives false, loot and interactive byte or not.
    #[test]
    fn a_living_creature_shows_no_interactive_effect() {
        let (mut w, c) = lootable_corpse();
        w.set_dead_for_test(c, false);
        assert!(!super::creature_should_show_interactive_effect(&w, c));
    }

    /// 0x006BA864: the interactive byte (+0x42C) clear gives false, dead and with loot as it is.
    #[test]
    fn a_creature_not_interactive_shows_no_interactive_effect() {
        let (mut w, c) = lootable_corpse();
        w.get_mut(c).unwrap().state.insert("interactive", 0);
        assert!(!super::creature_should_show_interactive_effect(&w, c));
    }

    /// 0x006BA84A: `HasLootableItems` (0x006A90D0) false gives false; money alone, a droppable item carried alone or one
    /// worn alone is loot, an item not droppable is none.
    #[test]
    fn only_a_creature_with_loot_shows_the_interactive_effect() {
        let (mut w, c) = lootable_corpse();
        w.set_money(c, 0);
        assert!(
            !super::creature_should_show_interactive_effect(&w, c),
            "nothing to loot"
        );
        let item = held_item(&mut w, c);
        assert!(
            !super::creature_should_show_interactive_effect(&w, c),
            "an item not droppable is no loot"
        );
        w.get_mut(item).unwrap().item.as_mut().unwrap().droppable = true;
        assert!(
            super::creature_should_show_interactive_effect(&w, c),
            "a droppable item carried"
        );
        let o = w.get_mut(c).unwrap();
        o.inventory.retain(|&i| i != item);
        o.equipped.insert(crate::game::items::SLOT_MAIN, item);
        assert!(
            super::creature_should_show_interactive_effect(&w, c),
            "a droppable item worn"
        );
    }

    /// The function is `CCCreature`'s: no other object (nor none) shows the creature's interactive effect.
    #[test]
    fn only_a_creature_shows_the_creatures_interactive_effect() {
        let mut w = World::default();
        let bag = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        w.set_money(bag, 5);
        assert!(!super::creature_should_show_interactive_effect(&w, bag));
        assert!(!super::creature_should_show_interactive_effect(
            &w,
            crate::scripting::value::OBJECT_INVALID
        ));
    }

    /// A creature with its main hand's and off hand's drawn bytes set as given.
    fn creature_drawn(main: bool, off: bool) -> (World, u32) {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let o = w.get_mut(c).unwrap();
        super::set_weapons_drawn(o, main, super::DrawnHand::Main);
        super::set_weapons_drawn(o, off, super::DrawnHand::Off);
        (w, c)
    }

    /// `which` 0 (0x007C33F7) writes `drawn` to both bytes, +0x08 and +0x09, when drawing and when sheathing.
    #[test]
    fn set_weapons_drawn_both_sets_both_hands() {
        let (mut w, c) = creature_drawn(false, true);
        super::set_weapons_drawn(w.get_mut(c).unwrap(), true, super::DrawnHand::Both);
        let o = w.get(c).unwrap();
        assert!(super::hand_drawn(o, true) && super::hand_drawn(o, false));
        let (mut w, c) = creature_drawn(true, false);
        super::set_weapons_drawn(w.get_mut(c).unwrap(), false, super::DrawnHand::Both);
        let o = w.get(c).unwrap();
        assert!(!super::hand_drawn(o, true) && !super::hand_drawn(o, false));
    }

    /// `which` 1 (0x007C33ED) writes only the main hand's byte (+0x08); the off hand's keeps its value.
    #[test]
    fn set_weapons_drawn_main_sets_only_the_main_hand() {
        for off in [false, true] {
            let (mut w, c) = creature_drawn(!off, off);
            super::set_weapons_drawn(w.get_mut(c).unwrap(), off, super::DrawnHand::Main);
            let o = w.get(c).unwrap();
            assert_eq!(super::hand_drawn(o, true), off);
            assert_eq!(super::hand_drawn(o, false), off, "the off hand keeps its byte");
            let (mut w, c) = creature_drawn(off, off);
            super::set_weapons_drawn(w.get_mut(c).unwrap(), !off, super::DrawnHand::Main);
            let o = w.get(c).unwrap();
            assert_eq!(super::hand_drawn(o, true), !off);
            assert_eq!(super::hand_drawn(o, false), off, "the off hand keeps its byte");
        }
    }

    /// `which` 2 (0x007C33E3) writes only the off hand's byte (+0x09); the main hand's keeps its value.
    #[test]
    fn set_weapons_drawn_off_sets_only_the_off_hand() {
        for main in [false, true] {
            let (mut w, c) = creature_drawn(main, main);
            super::set_weapons_drawn(w.get_mut(c).unwrap(), !main, super::DrawnHand::Off);
            let o = w.get(c).unwrap();
            assert_eq!(super::hand_drawn(o, false), !main);
            assert_eq!(super::hand_drawn(o, true), main, "the main hand keeps its byte");
        }
    }

    /// A creature, its weapon-set record 0 (one weapon, drawn with the main hand), with one queued command that is not static.
    fn loaded_creature() -> (World, u32) {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        w.get_mut(c).unwrap().state.insert(super::WEAPON_RECORD, 0);
        w.add_command(
            c,
            crate::game::commands::CommandData {
                kind: crate::game::commands::SHEATHING,
                ..Default::default()
            },
        );
        (w, c)
    }

    /// `OnModelLoadedCallback` (0x006C13B0) finds a creature only (`GetCreatureById`, 0x006C13BB): a placeable with a drawn
    /// template and the statue byte, and an id with no object, are left as they were in every mode.
    #[test]
    fn on_model_loaded_answers_a_creature_alone() {
        let mut w = World::default();
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        w.get_mut(p).unwrap().state.insert(super::TEMPLATE_DRAWN, 1);
        w.get_mut(p).unwrap().state.insert("statue", 1);
        for mode in [super::MODEL_LOADED, super::MODEL_LEVEL_SWAPPED] {
            super::on_model_loaded(&mut w, p, mode);
            super::on_model_loaded(&mut w, 999_999, mode);
        }
        let o = w.get(p).unwrap();
        assert!(!super::hand_drawn(o, true) && !super::hand_drawn(o, false));
        assert!(!o.creature.timers.stealth_dirty);
        assert!(w.statues.is_empty());
    }

    /// Mode 0 (0x006C0509): `RecheckWeaponsDrawn(1, 0)` (0x006C061C) raises both hands' draws at once for a template with
    /// WeaponsDrawn whose weapons are sheathed.
    #[test]
    fn on_model_loaded_draws_a_drawn_templates_weapons_at_once() {
        let (mut w, c) = loaded_creature();
        w.get_mut(c).unwrap().state.insert(super::TEMPLATE_DRAWN, 1);
        super::on_model_loaded(&mut w, c, super::MODEL_LOADED);
        let o = w.get(c).unwrap();
        assert!(super::hand_drawn(o, true) && super::hand_drawn(o, false) && super::weapons_drawn(o));
        assert_eq!(
            o.creature.tree_orders.len(),
            2,
            "the events 3 and 4, one tree order each"
        );
    }

    /// `OnCreated` (0x006C2010) run on `c`, as a creature's load ends.
    fn created(w: &mut World, c: u32) {
        super::on_created(&mut crate::scripting::commands::Functions::new(w), c);
    }

    /// 0x006C2052-0x006C2074: a PHYSICS_DISABLED local that is not 0 sets the controller interaction count to 0, so the
    /// controller is EXCLUDEd; any value but 0 counts (`TEST EAX, EAX; SETNZ` at 0x006C2067).
    #[test]
    fn on_created_0x006c2010_physics_disabled_excludes_the_controller() {
        for value in [1, 2, -1] {
            let (mut w, c) = loaded_creature();
            w.get_mut(c)
                .unwrap()
                .locals
                .set_int(crate::gui::PHYSICS_DISABLED, value);
            created(&mut w, c);
            let o = w.get(c).unwrap();
            assert_eq!(crate::ai::movement::interaction_count(o), 0, "{value}");
            assert!(!crate::ai::movement::controller_included(o), "{value}");
        }
    }

    /// 0x006C206E: PHYSICS_DISABLED 0, or no such local (`ForScript_GetLocalInt` 0x00702E90 answers 0), leaves the count at the
    /// constructor's 1 and writes no flag.
    #[test]
    fn on_created_0x006c2010_no_physics_disabled_keeps_the_count() {
        for value in [Some(0), None] {
            let (mut w, c) = loaded_creature();
            if let Some(v) = value {
                w.get_mut(c).unwrap().locals.set_int(crate::gui::PHYSICS_DISABLED, v);
            }
            created(&mut w, c);
            let o = w.get(c).unwrap();
            assert_eq!(
                crate::ai::movement::interaction_count(o),
                crate::ai::movement::INITIAL_INTERACTION_COUNT,
                "{value:?}"
            );
            assert!(
                !o.state.contains_key(crate::ai::movement::CONTROLLER_INCLUDED),
                "{value:?}"
            );
        }
    }

    /// 0x006C20CD: the load's appearance runs the model's first mode (`OnModelLoaded` 0x006C04C0): a drawn template's weapons
    /// are raised at once and the statue byte is given to SetIsStatue.
    #[test]
    fn on_created_0x006c2010_runs_the_model_loaded_mode() {
        let (mut w, c) = loaded_creature();
        w.get_mut(c).unwrap().state.insert(super::TEMPLATE_DRAWN, 1);
        created(&mut w, c);
        let o = w.get(c).unwrap();
        assert!(super::hand_drawn(o, true) && super::hand_drawn(o, false));
        assert_eq!(o.creature.tree_orders.len(), 2, "the events 3 and 4 once each");
    }

    /// A dead creature with loot (money 1), interactive by default.
    fn dead_with_loot() -> (World, u32) {
        let (mut w, c) = loaded_creature();
        crate::test_support::set_health(&mut w, c, 0.0);
        w.set_money(c, 1);
        (w, c)
    }

    fn interactive_effects(w: &World, c: u32) -> usize {
        w.get(c)
            .unwrap()
            .effects
            .iter()
            .filter(|e| e.kind == 2 && e.duration_type == crate::game::effects::DURATION_INNATE && !e.invalid)
            .count()
    }

    /// 0x006C2122-0x006C212D: a creature whose top effect is a valid death one (`HasTopDeathEffect(0)` 0x0079F4A0) gets the
    /// innate type 2 effect (`AddInteractiveEffect` 0x0069B900), once.
    #[test]
    fn on_created_0x006c2010_a_restored_body_gets_the_interactive_effect() {
        let (mut w, c) = dead_with_loot();
        w.get_mut(c).unwrap().effects.push(crate::game::effects::EffectData {
            duration_type: crate::game::effects::DURATION_DEATH,
            ..Default::default()
        });
        created(&mut w, c);
        assert_eq!(interactive_effects(&w, c), 1);
    }

    /// 0x006C2129: with no death effect on top (none at all, or an invalid one: `+0x48 != 0` at 0x0079F4C0) no interactive
    /// effect is added, even to a dead creature with loot.
    #[test]
    fn on_created_0x006c2010_no_death_effect_no_interactive_effect() {
        for invalid in [None, Some(true)] {
            let (mut w, c) = dead_with_loot();
            if let Some(invalid) = invalid {
                w.get_mut(c).unwrap().effects.push(crate::game::effects::EffectData {
                    duration_type: crate::game::effects::DURATION_DEATH,
                    invalid,
                    ..Default::default()
                });
            }
            created(&mut w, c);
            assert_eq!(interactive_effects(&w, c), 0, "{invalid:?}");
        }
    }

    /// Mode 0 passes force 0 (PUSH 0 at 0x006C0616): weapons already drawn as the template says raise nothing again.
    #[test]
    fn on_model_loaded_leaves_weapons_already_as_the_template_says() {
        let (mut w, c) = loaded_creature();
        w.get_mut(c).unwrap().state.insert(super::TEMPLATE_DRAWN, 1);
        super::set_weapons_drawn(w.get_mut(c).unwrap(), true, super::DrawnHand::Both);
        super::on_model_loaded(&mut w, c, super::MODEL_LOADED);
        assert!(w.get(c).unwrap().creature.tree_orders.is_empty());
    }

    /// Mode 0 on a creature whose template is not drawn: the instant recheck does nothing, so drawn weapons stay drawn and no draw
    /// is raised.
    #[test]
    fn on_model_loaded_raises_no_draw_for_a_template_not_drawn() {
        let (mut w, c) = loaded_creature();
        super::set_weapons_drawn(w.get_mut(c).unwrap(), true, super::DrawnHand::Both);
        super::on_model_loaded(&mut w, c, super::MODEL_LOADED);
        let o = w.get(c).unwrap();
        assert!(o.creature.tree_orders.is_empty());
        assert!(super::weapons_drawn(o));
    }

    /// Mode 0 gives the statue byte (+0xC94, 0x006C0621) to `SetIsStatue` (0x0069F4A0, 0x006C062B): a statue's commands go in the
    /// hard clear and its change is queued for the host.
    #[test]
    fn on_model_loaded_makes_a_statue_again() {
        let (mut w, c) = loaded_creature();
        w.get_mut(c).unwrap().state.insert("statue", 1);
        super::on_model_loaded(&mut w, c, super::MODEL_LOADED);
        assert!(w.get(c).unwrap().commands.is_empty());
        assert_eq!(w.statues, [(c, true)]);
    }

    /// Mode 0 on a creature that is not a statue: `SetIsStatue(0)` keeps its commands and queues its unpause.
    #[test]
    fn on_model_loaded_gives_a_creature_not_a_statue_its_byte() {
        let (mut w, c) = loaded_creature();
        super::on_model_loaded(&mut w, c, super::MODEL_LOADED);
        assert_eq!(w.get(c).unwrap().commands.len(), 1);
        assert_eq!(w.statues, [(c, false)]);
    }

    /// Mode 0 runs the weapons' recheck (0x006C061C) and then `SetIsStatue` (0x006C062B): a statue whose template is drawn has
    /// both draws raised and is still made a statue.
    #[test]
    fn on_model_loaded_draws_then_makes_the_statue() {
        let (mut w, c) = loaded_creature();
        w.get_mut(c).unwrap().state.insert(super::TEMPLATE_DRAWN, 1);
        w.get_mut(c).unwrap().state.insert("statue", 1);
        super::on_model_loaded(&mut w, c, super::MODEL_LOADED);
        let o = w.get(c).unwrap();
        assert!(super::weapons_drawn(o) && o.commands.is_empty());
        assert_eq!(w.statues, [(c, true)]);
    }

    /// Mode 0 tells the interface each mode in the stats' list is on (`SetAbilityGuiAttribute(mode, 1)`, 0x006C05E0 to
    /// 0x006C0614); an ability not in the list is not told.
    #[test]
    fn on_model_loaded_shows_each_active_mode_as_on() {
        let (mut w, c) = loaded_creature();
        w.get_mut(c).unwrap().creature.modal = vec![10, 20];
        super::on_model_loaded(&mut w, c, super::MODEL_LOADED);
        let o = &w.get(c).unwrap().creature;
        assert_eq!((o.ability_status(10), o.ability_status(20)), (1, 1));
        assert_eq!(o.ability_status(30), 0);
    }

    /// Mode 1 (0x006C0635): `SyncAlign::RefreshWithPartner` (0x007C1A60, 0x006C06B9) refreshes the record of the creature its link
    /// names where that record is bound to it, then its own: each takes its bound creature's hook as the host has it now.
    #[test]
    fn on_model_loaded_refreshes_the_synced_partner_and_its_own_record() {
        use crate::animation::sync_align::{HOOK_ID, attach_record};
        let (mut w, a) = loaded_creature();
        let b = w.add(ObjectType::Creature, "b", "b", w.module(), Vec3::ZERO);
        // a's record bound to b (b's link is a), then b's bound to a: both made before either model has its hook.
        w.sync_bind(a, b);
        attach_record(&mut w, a, true);
        w.sync_bind(b, a);
        attach_record(&mut w, b, false);
        let slot = |w: &World, o: u32| w.sync_align(o).and_then(|s| s.record()).and_then(|r| r.a);
        assert_eq!((slot(&w, a), slot(&w, b)), (None, None));
        w.get_mut(a).unwrap().creature.crust_nodes = vec![(HOOK_ID, Vec3::ZERO)];
        w.get_mut(b).unwrap().creature.crust_nodes = vec![(HOOK_ID, Vec3::ZERO)];
        super::on_model_loaded(&mut w, b, super::MODEL_LEVEL_SWAPPED);
        assert_eq!(slot(&w, a), Some(HOOK_ID as u32), "the partner's record, bound to b");
        assert_eq!(slot(&w, b), Some(HOOK_ID as u32), "its own");
    }

    /// Mode 1 makes the hand items' stealth refresh due again (+0x7F8 = 1, 0x006C06BE).
    #[test]
    fn on_model_loaded_makes_the_hand_items_stealth_due() {
        let (mut w, c) = loaded_creature();
        super::on_model_loaded(&mut w, c, super::MODEL_LEVEL_SWAPPED);
        assert!(w.get(c).unwrap().creature.timers.stealth_dirty);
    }

    /// Mode 1 is not the load: no weapons' recheck, no `SetIsStatue`; mode 0 neither refreshes the alignment nor makes the
    /// stealth due.
    #[test]
    fn on_model_loaded_modes_do_only_their_own_steps() {
        let (mut w, c) = loaded_creature();
        w.get_mut(c).unwrap().state.insert(super::TEMPLATE_DRAWN, 1);
        w.get_mut(c).unwrap().state.insert("statue", 1);
        super::on_model_loaded(&mut w, c, super::MODEL_LEVEL_SWAPPED);
        let o = w.get(c).unwrap();
        assert!(!super::weapons_drawn(o) && o.commands.len() == 1);
        assert!(w.statues.is_empty());
        let (mut w, c) = loaded_creature();
        super::on_model_loaded(&mut w, c, super::MODEL_LOADED);
        assert!(!w.get(c).unwrap().creature.timers.stealth_dirty);
    }

    /// Any other mode (JNZ 0x006C06C5 at 0x006C0638) does nothing to the creature.
    #[test]
    fn on_model_loaded_ignores_any_other_mode() {
        let (mut w, c) = loaded_creature();
        w.get_mut(c).unwrap().state.insert(super::TEMPLATE_DRAWN, 1);
        w.get_mut(c).unwrap().state.insert("statue", 1);
        super::on_model_loaded(&mut w, c, 2);
        let o = w.get(c).unwrap();
        assert!(!super::weapons_drawn(o) && o.commands.len() == 1);
        assert!(!o.creature.timers.stealth_dirty && w.statues.is_empty());
    }

    /// `GETITEMINEQUIPSLOT` (0x00669C70): the equipment set is popped only for more than 2 arguments (`CMP 3`, 0x00669CB2);
    /// with 2 the set is -1, so a call with the slot and the creature alone leaves nothing else popped and one object answered.
    #[test]
    fn get_item_in_equip_slot_0x00669c70_takes_set_minus_one_for_two_arguments() {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        let out = crate::test_support::call(
            &mut w,
            hero,
            GET_ITEM_IN_EQUIP_SLOT,
            &[Value::Int(0), Value::Object(hero)],
        );
        assert_eq!(out.len(), 1, "no extra pop: {out:?}");
    }

    /// An item in a new world, the engine's made ammunition where `made`.
    fn equip_item(w: &mut World, made: bool) -> u32 {
        let i = w.add(ObjectType::Item, "i", "i", w.module(), Vec3::ZERO);
        w.get_mut(i).unwrap().item = Some(crate::game::items::ItemData {
            made,
            ..crate::game::items::ItemData::of(&Default::default())
        });
        i
    }

    /// GetItemInEquipSlot (401) of `slot` on `o` in `set`.
    fn in_equip_slot(w: &mut World, o: u32, slot: i32, set: i32) -> Vec<Value> {
        call(w, o, GET_ITEM_IN_EQUIP_SLOT, &[I(slot), O(o), I(set)])
    }

    /// `GETITEMINEQUIPSLOT` (0x00669C70): one object pushed, the item in the slot (`GetItemAt` 0x00761260 at 0x00669D99).
    #[test]
    fn get_item_in_equip_slot_0x00669c70_answers_the_item_in_the_slot() {
        let mut w = World::default();
        let c = stranger(&mut w);
        let boots = equip_item(&mut w, false);
        w.get_mut(c).unwrap().equipped.insert(6, boots);
        assert_eq!(in_equip_slot(&mut w, c, 6, -1), [O(boots)]);
    }

    /// With 2 arguments the set is -1 (`OR ESI,-1` at 0x00669CAF, the pop skipped at 0x00669CBB), the active set, as is a
    /// set number not below the count.
    #[test]
    fn get_item_in_equip_slot_0x00669c70_set_minus_one_is_the_active_set() {
        let mut w = World::default();
        let c = stranger(&mut w);
        let (worn, stowed) = (equip_item(&mut w, false), equip_item(&mut w, false));
        w.get_mut(c)
            .unwrap()
            .equipped
            .insert(crate::game::items::SLOT_MAIN, worn);
        w.get_mut(c)
            .unwrap()
            .weapon_sets
            .insert((1, crate::game::items::SLOT_MAIN), stowed);
        assert_eq!(
            call(
                &mut w,
                c,
                GET_ITEM_IN_EQUIP_SLOT,
                &[I(crate::game::items::SLOT_MAIN), O(c)]
            ),
            [O(worn)]
        );
        assert_eq!(in_equip_slot(&mut w, c, crate::game::items::SLOT_MAIN, -1), [O(worn)]);
        assert_eq!(in_equip_slot(&mut w, c, crate::game::items::SLOT_MAIN, 5), [O(worn)]);
    }

    /// A stowed set's number answers that set's weapon slot, not the active set's.
    #[test]
    fn get_item_in_equip_slot_0x00669c70_a_stowed_set_answers_its_own_item() {
        let mut w = World::default();
        let c = stranger(&mut w);
        let (worn, stowed) = (equip_item(&mut w, false), equip_item(&mut w, false));
        w.get_mut(c)
            .unwrap()
            .equipped
            .insert(crate::game::items::SLOT_OFFHAND, worn);
        w.get_mut(c)
            .unwrap()
            .weapon_sets
            .insert((1, crate::game::items::SLOT_OFFHAND), stowed);
        assert_eq!(
            in_equip_slot(&mut w, c, crate::game::items::SLOT_OFFHAND, 1),
            [O(stowed)]
        );
        assert_eq!(in_equip_slot(&mut w, c, crate::game::items::SLOT_OFFHAND, 0), [O(worn)]);
    }

    /// For slot 0 the bite (slot 13, set -1, the key at 0x00669D43) answers first, the main hand held or not, the set
    /// asked for not counted.
    #[test]
    fn get_item_in_equip_slot_0x00669c70_the_bite_answers_for_the_main_hand() {
        let mut w = World::default();
        let c = stranger(&mut w);
        let (bite, sword, stowed) = (
            equip_item(&mut w, false),
            equip_item(&mut w, false),
            equip_item(&mut w, false),
        );
        let o = w.get_mut(c).unwrap();
        o.equipped.insert(crate::game::items::SLOT_BITE, bite);
        o.equipped.insert(crate::game::items::SLOT_MAIN, sword);
        o.weapon_sets.insert((1, crate::game::items::SLOT_MAIN), stowed);
        assert_eq!(in_equip_slot(&mut w, c, crate::game::items::SLOT_MAIN, -1), [O(bite)]);
        assert_eq!(in_equip_slot(&mut w, c, crate::game::items::SLOT_MAIN, 1), [O(bite)]);
    }

    /// For slot 0 with no bite the main hand of the set asked for answers (the fall-through at 0x00669D6B).
    #[test]
    fn get_item_in_equip_slot_0x00669c70_no_bite_answers_the_main_hand() {
        let mut w = World::default();
        let c = stranger(&mut w);
        let (sword, stowed) = (equip_item(&mut w, false), equip_item(&mut w, false));
        w.get_mut(c)
            .unwrap()
            .equipped
            .insert(crate::game::items::SLOT_MAIN, sword);
        w.get_mut(c)
            .unwrap()
            .weapon_sets
            .insert((1, crate::game::items::SLOT_MAIN), stowed);
        assert_eq!(in_equip_slot(&mut w, c, crate::game::items::SLOT_MAIN, -1), [O(sword)]);
        assert_eq!(in_equip_slot(&mut w, c, crate::game::items::SLOT_MAIN, 1), [O(stowed)]);
    }

    /// The bite is asked for slot 0 alone (`JNZ` at 0x00669D38): another slot answers its own item, a bite held.
    #[test]
    fn get_item_in_equip_slot_0x00669c70_the_bite_is_asked_for_slot_0_alone() {
        let mut w = World::default();
        let c = stranger(&mut w);
        let (bite, shield) = (equip_item(&mut w, false), equip_item(&mut w, false));
        w.get_mut(c)
            .unwrap()
            .equipped
            .insert(crate::game::items::SLOT_BITE, bite);
        w.get_mut(c)
            .unwrap()
            .equipped
            .insert(crate::game::items::SLOT_OFFHAND, shield);
        assert_eq!(
            in_equip_slot(&mut w, c, crate::game::items::SLOT_OFFHAND, -1),
            [O(shield)]
        );
        assert_eq!(
            in_equip_slot(&mut w, c, 6, -1),
            [O(crate::scripting::value::OBJECT_INVALID)]
        );
    }

    /// An empty slot answers OBJECT_INVALID (`JZ` at 0x00669DA2), slot 0 with neither bite nor main hand too.
    #[test]
    fn get_item_in_equip_slot_0x00669c70_an_empty_slot_is_invalid() {
        let mut w = World::default();
        let c = stranger(&mut w);
        assert_eq!(
            in_equip_slot(&mut w, c, 6, -1),
            [O(crate::scripting::value::OBJECT_INVALID)]
        );
        assert_eq!(
            in_equip_slot(&mut w, c, crate::game::items::SLOT_MAIN, -1),
            [O(crate::scripting::value::OBJECT_INVALID)]
        );
    }

    /// Made ammunition (+0x5D0, 0x00669DAA) answers OBJECT_INVALID; a made bite answers it for slot 0 without falling
    /// through to the main hand (0x00669D6B jumps past the second lookup).
    #[test]
    fn get_item_in_equip_slot_0x00669c70_made_ammunition_is_invalid() {
        let mut w = World::default();
        let c = stranger(&mut w);
        let (ammo, bite, sword) = (
            equip_item(&mut w, true),
            equip_item(&mut w, true),
            equip_item(&mut w, false),
        );
        let o = w.get_mut(c).unwrap();
        o.equipped.insert(crate::game::items::SLOT_RANGEDAMMO, ammo);
        o.equipped.insert(crate::game::items::SLOT_BITE, bite);
        o.equipped.insert(crate::game::items::SLOT_MAIN, sword);
        assert_eq!(
            in_equip_slot(&mut w, c, crate::game::items::SLOT_RANGEDAMMO, -1),
            [O(crate::scripting::value::OBJECT_INVALID)]
        );
        assert_eq!(
            in_equip_slot(&mut w, c, crate::game::items::SLOT_MAIN, -1),
            [O(crate::scripting::value::OBJECT_INVALID)]
        );
    }

    /// An id naming nothing, or an object no creature, answers OBJECT_INVALID (0x00669D04, 0x00669D17).
    #[test]
    fn get_item_in_equip_slot_0x00669c70_no_creature_is_invalid() {
        let mut w = World::default();
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        let c = stranger(&mut w);
        assert_eq!(
            in_equip_slot(&mut w, p, 6, -1),
            [O(crate::scripting::value::OBJECT_INVALID)]
        );
        assert_eq!(
            call(
                &mut w,
                c,
                GET_ITEM_IN_EQUIP_SLOT,
                &[I(6), O(crate::scripting::value::OBJECT_INVALID), I(-1)]
            ),
            [O(crate::scripting::value::OBJECT_INVALID)]
        );
    }

    /// A failed pop of the slot (0x00669C8D), the object (0x00669CAC) or a given set (0x00669CCF) fails the command
    /// (0xFFFFFD81).
    #[test]
    fn get_item_in_equip_slot_0x00669c70_a_failed_pop_fails() {
        use crate::scripting::machine::{Machine, Op, Script};
        let mut w = World::default();
        let c = stranger(&mut w);
        for args in [
            vec![Value::Float(0.0), O(c), I(-1)],
            vec![I(0), I(5), I(-1)],
            vec![I(0), O(c), Value::Float(1.0)],
        ] {
            let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
            ops.push(Op::Action {
                command: GET_ITEM_IN_EQUIP_SLOT,
                args: args.len() as u8,
            });
            ops.push(Op::Retn);
            let script = std::sync::Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = c;
            assert!(
                machine
                    .run(&script, &mut crate::scripting::commands::Functions::new(&mut w))
                    .is_err(),
                "{args:?}"
            );
        }
    }

    /// `GetNearestObjects` (0x006849C0, command 433): objects at one distance come back in the scan's order, the list sorted by
    /// x walked outward from the source +1, -1, -2, +2, +3 ... (0x00684D71-0x00684DA3) and a tie going after the equal
    /// (0x00684D2F), not by id: of two at the same distance, the one the walk reaches first comes first. The list's own order
    /// puts an object that joined later before an equal x (`FindObjectIndexByX` 0x0067CD00, 0x0067CD83), so the hero (inactive, in
    /// the list all the same, which joined first and stands at x 0) follows the source and the walk's first step is onto it.
    #[test]
    fn get_nearest_objects_0x00684d2f_orders_ties_by_the_walk() {
        let (mut w, area) = crate::test_support::world();
        let hero = w.hero();
        let left = crate::test_support::creature(&mut w, area, 0, Vec3::new(-1.0, 0.0, 0.0)); // the lower id, the lower x
        let source = crate::test_support::creature(&mut w, area, 0, Vec3::new(0.0, 0.0, 0.0));
        let right = crate::test_support::creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        let found = crate::test_support::call(&mut w, hero, 433, &[O(source), I(-1), I(5), I(0), I(0), I(0)]);
        let [Value::Array(_, ids)] = &found[..] else {
            panic!("{found:?}")
        };
        assert_eq!(ids.to_vec(), [O(left), O(right)]);
        // 0x00671828: the caller keeps the first `count`.
        let found = crate::test_support::call(&mut w, hero, 433, &[O(source), I(-1), I(1), I(0), I(0), I(0)]);
        let [Value::Array(_, ids)] = &found[..] else {
            panic!("{found:?}")
        };
        assert_eq!(ids.to_vec(), [O(left)]);
        // The walk goes -2 before +2: two at one distance on the far sides come back left first, though the right's id is lower.
        let (mut w, area) = crate::test_support::world();
        let hero = w.hero();
        let right = crate::test_support::creature(&mut w, area, 0, Vec3::new(2.0, 0.0, 0.0));
        let near = crate::test_support::creature(&mut w, area, 0, Vec3::new(-1.0, 0.0, 0.0));
        let far = crate::test_support::creature(&mut w, area, 0, Vec3::new(-2.0, 0.0, 0.0));
        let source = crate::test_support::creature(&mut w, area, 0, Vec3::new(0.0, 0.0, 0.0));
        let found = crate::test_support::call(&mut w, hero, 433, &[O(source), I(-1), I(5), I(0), I(0), I(0)]);
        let [Value::Array(_, ids)] = &found[..] else {
            panic!("{found:?}")
        };
        assert_eq!(ids.to_vec(), [O(near), O(far), O(right)]);
    }

    /// `GetNearestObjects` (0x006849C0, 0x00684AEE: the source's index in the area's list is past its end): a source that is not
    /// in the area's list gives an empty result, though the area holds others.
    #[test]
    fn get_nearest_objects_0x00684aee_needs_the_source_in_the_area() {
        use crate::scripting::commands::Functions;
        let (mut w, area) = crate::test_support::world();
        let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let source = crate::test_support::creature(&mut w, area, 0, Vec3::new(0.0, 0.0, 0.0));
        crate::test_support::creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        let f = Functions::new(&mut w);
        let ask = |area| {
            f.get_nearest_objects(
                area,
                Vec3::ZERO,
                source,
                -1,
                5,
                false,
                false,
                false,
                &super::Nearest::any(),
            )
        };
        assert_eq!(ask(area).len(), 1, "the neighbour, in the source's own area");
        assert!(ask(elsewhere).is_empty());
    }

    /// CCArea::SuspendForCutscene 0x0067C980 and ResumeAfterCutscene 0x0067CAD0: a cut hides the party and stops its automatic
    /// showing (so the creature update does not turn it on from its room); the release shows everyone and gives the showing back.
    #[test]
    fn suspend_hides_the_party_and_resume_restores_it() {
        use super::{
            refresh_shown_in_room, resume_after_cutscene, set_shown_in_room, shown_in_room, suspend_for_cutscene,
        };
        let (mut w, area) = crate::test_support::world();
        let hero = w.hero();
        set_shown_in_room(&mut w, hero, true);
        suspend_for_cutscene(&mut w, area, true);
        assert!(!shown_in_room(&w, hero), "a party member's flag is turned off");
        assert!(
            !refresh_shown_in_room(&mut w, hero, Some(0.0)),
            "and the creature update no longer makes it from its room"
        );
        assert!(!shown_in_room(&w, hero));
        resume_after_cutscene(&mut w, area);
        assert!(shown_in_room(&w, hero), "the resume shows it");
        set_shown_in_room(&mut w, hero, false);
        assert!(
            refresh_shown_in_room(&mut w, hero, Some(0.0)),
            "and the automatic showing is back"
        );
    }

    /// CCArea::SuspendForCutscene 0x0067C980: an object outside the party takes the argument the cut player passes; objects of
    /// another area are not touched.
    #[test]
    fn suspend_gives_a_non_party_object_the_argument() {
        use super::{shown_in_room, suspend_for_cutscene};
        use crate::test_support::{creature, world};
        let (mut w, area) = world();
        let other_area = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let c = creature(&mut w, area, 1, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let far = creature(&mut w, other_area, 1, Vec3::ZERO);
        suspend_for_cutscene(&mut w, area, true);
        assert!(shown_in_room(&w, c) && shown_in_room(&w, p));
        assert!(!shown_in_room(&w, far));
        suspend_for_cutscene(&mut w, area, false);
        assert!(!shown_in_room(&w, c) && !shown_in_room(&w, p));
    }

    /// CCArea::SuspendForCutscene 0x0067C980: a party member's flag goes off with `emit` 1 or 0 (slot +0x134 with 0, 0x0067CAA6)
    /// and its +0x23D is cleared (0x0067CAA8); an object outside the party keeps its +0x23D (the branch at 0x0067CAB1 writes none).
    #[test]
    fn suspend_turns_the_party_off_for_either_emit_and_keeps_the_rest_automatic() {
        use super::{set_shown_in_room, shown_in_room, suspend_for_cutscene};
        use crate::test_support::{creature, world};
        let (mut w, area) = world();
        let hero = w.hero();
        let c = creature(&mut w, area, 1, Vec3::ZERO);
        for emit in [true, false] {
            set_shown_in_room(&mut w, hero, true);
            w.get_mut(hero).unwrap().shown_automatic = true;
            suspend_for_cutscene(&mut w, area, emit);
            assert!(!shown_in_room(&w, hero), "emit {emit}");
            assert!(!w.get(hero).unwrap().shown_automatic, "emit {emit}");
            assert!(w.get(c).unwrap().shown_automatic, "emit {emit}");
        }
    }

    /// CCArea::ResumeAfterCutscene 0x0067CAD0: every object of the area, party or not, creature or placeable, is turned on (slot
    /// +0x134 with 1, 0x0067CB83) and has its +0x23D set (0x0067CB85); an object of another area is not touched.
    #[test]
    fn resume_shows_every_object_of_the_area_and_gives_its_showing_back() {
        use super::{resume_after_cutscene, shown_in_room};
        use crate::test_support::{creature, world};
        let (mut w, area) = world();
        let other_area = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let hero = w.hero();
        let c = creature(&mut w, area, 1, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let far = creature(&mut w, other_area, 1, Vec3::ZERO);
        for o in [hero, c, p, far] {
            w.get_mut(o).unwrap().shown_automatic = false;
        }
        resume_after_cutscene(&mut w, area);
        for o in [hero, c, p] {
            assert!(shown_in_room(&w, o), "{o} shown");
            assert!(w.get(o).unwrap().shown_automatic, "{o} automatic");
        }
        assert!(!shown_in_room(&w, far) && !w.get(far).unwrap().shown_automatic);
    }

    /// CCArea::ResumeAfterCutscene 0x0067CAD0: an object the release turns on is filed in `shown_on` for its throttle's wake
    /// (`CCCreature::SetShownInRoom` 0x006A0EA0); one already on is not.
    #[test]
    fn resume_files_only_the_objects_it_turns_on() {
        use super::{resume_after_cutscene, set_shown_in_room};
        use crate::test_support::{creature, world};
        let (mut w, area) = world();
        let hero = w.hero();
        set_shown_in_room(&mut w, hero, true);
        let off = creature(&mut w, area, 1, Vec3::ZERO);
        w.shown_on.clear();
        resume_after_cutscene(&mut w, area);
        assert_eq!(w.shown_on, [off]);
    }

    /// CCArea::SuspendForCutscene 0x0067C980: an object its slot +0x134 turns on (`CCCreature::SetShownInRoom` 0x006A0EA0 storing
    /// the throttle's wake value) is filed in `shown_on`; one already on, and a party member turned off, are not.
    #[test]
    fn suspend_files_only_the_objects_it_turns_on() {
        use super::{set_shown_in_room, suspend_for_cutscene};
        use crate::test_support::{creature, world};
        let (mut w, area) = world();
        let hero = w.hero();
        set_shown_in_room(&mut w, hero, true);
        let off = creature(&mut w, area, 1, Vec3::ZERO);
        let on = creature(&mut w, area, 1, Vec3::ZERO);
        set_shown_in_room(&mut w, on, true);
        w.shown_on.clear();
        suspend_for_cutscene(&mut w, area, true);
        assert_eq!(w.shown_on, [off]);
    }

    /// `SetCombatState` (0x0065DD60, command 525) and `GetCombatState` (0x0065DDD0, 526): GetCreatureById answers null for a
    /// placeable (0x0065DDB6, 0x0065DE0C), so nothing is stored and the getter answers 0.
    #[test]
    fn set_get_combat_state_0x0065dd60_leave_a_non_creature_alone() {
        use crate::scripting::commands::names::{GET_COMBAT_STATE, SET_COMBAT_STATE};
        use crate::scripting::value::Value::{Int as I, Object as O};
        use crate::test_support::{call, creature, world};
        use crate::world::state::object::ObjectType;
        let (mut w, area) = world();
        let hero = w.hero();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        call(&mut w, hero, SET_COMBAT_STATE, &[O(p), I(1)]);
        assert!(!w.get(p).unwrap().state.contains_key("combat_state"));
        w.get_mut(p).unwrap().state.insert("combat_state", 1);
        assert_eq!(call(&mut w, hero, GET_COMBAT_STATE, &[O(p)]), [I(0)]);
        let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        call(&mut w, hero, SET_COMBAT_STATE, &[O(c), I(1)]);
        assert_eq!(call(&mut w, hero, GET_COMBAT_STATE, &[O(c)]), [I(1)]);
    }

    /// A creature in an area the controlled creature is not in: out of combat its AI level is chosen as -1, in combat 2
    /// (`CCCreature::UpdateAILevel` 0x006A53E0).
    fn creature_elsewhere(w: &mut World) -> u32 {
        let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", elsewhere, Vec3::ZERO);
        w.get_mut(c).unwrap().state.insert("group", 0);
        c
    }

    /// `SetCombatState` (0x006AE0A0) runs the creature's `UpdateAILevel` (slot +0x154, CALL at 0x006AE0CF) after every
    /// change, so the level is chosen again for the new state: 2 in combat, -1 out of it for a creature away from the
    /// controlled one.
    #[test]
    fn set_combat_state_0x006ae0a0_chooses_the_ai_level_again_at_a_change() {
        use crate::scripting::commands::names::SET_COMBAT_STATE;
        let mut w = World::default();
        let hero = w.hero();
        let c = creature_elsewhere(&mut w);
        call(&mut w, hero, SET_COMBAT_STATE, &[O(c), I(1)]);
        assert_eq!(crate::ai::ai_level::ai_level(&w, c), 2);
        call(&mut w, hero, SET_COMBAT_STATE, &[O(c), I(0)]);
        assert_eq!(crate::ai::ai_level::ai_level(&w, c), -1);
    }

    /// `SetCombatState` (0x006AE0A0) returns at once for the value held (`JZ` at 0x006AE0B0): no `UpdateAILevel`, so a level
    /// the state does not choose stays; nor an enter or a leave.
    #[test]
    fn set_combat_state_0x006ae0a0_runs_nothing_for_the_value_held() {
        use crate::scripting::commands::names::{GET_COMBAT_STATE, SET_COMBAT_STATE};
        let mut w = World::default();
        let hero = w.hero();
        let c = creature_elsewhere(&mut w);
        w.get_mut(c).unwrap().state.insert("ai_level", 3);
        w.get_mut(c).unwrap().creature.attack_target = Some(7);
        // The state a creature starts with is 0.
        call(&mut w, hero, SET_COMBAT_STATE, &[O(c), I(0)]);
        assert_eq!(call(&mut w, hero, GET_COMBAT_STATE, &[O(c)]), [I(0)]);
        assert_eq!(crate::ai::ai_level::ai_level(&w, c), 3);
        assert_eq!(w.get(c).unwrap().creature.attack_target, Some(7));
        assert!(w.combat_changes.is_empty());
    }

    /// `SetCombatState` (0x006AE0A0) sets the `InCombat` attribute (+0x624, slot +0x54) to `state == 1` (0x006AE0D7 to
    /// 0x006AE0EC): a stored 2 is a combat state that is not in combat, though not 0.
    #[test]
    fn set_combat_state_0x006ae0a0_is_in_combat_only_for_a_1() {
        use crate::scripting::commands::names::SET_COMBAT_STATE;
        let mut w = World::default();
        let hero = w.hero();
        let c = creature_elsewhere(&mut w);
        call(&mut w, hero, SET_COMBAT_STATE, &[O(c), I(1)]);
        assert!(crate::game::approach::is_in_combat(&w, c));
        call(&mut w, hero, SET_COMBAT_STATE, &[O(c), I(2)]);
        assert!(!crate::game::approach::is_in_combat(&w, c));
        assert!(crate::game::approach::fighting(&w, c));
        call(&mut w, hero, SET_COMBAT_STATE, &[O(c), I(0)]);
        assert!(!crate::game::approach::is_in_combat(&w, c) && !crate::game::approach::fighting(&w, c));
    }

    /// `SetCombatState` (0x006AE0A0) runs `EnterCombat` (0x006ABA40), not the leave, for a change to 1: the attack target the
    /// leave would clear stays.
    #[test]
    fn set_combat_state_0x006ae0a0_enters_and_keeps_the_attack_target_for_a_1() {
        use crate::scripting::commands::names::SET_COMBAT_STATE;
        let mut w = World::default();
        let hero = w.hero();
        let c = creature_elsewhere(&mut w);
        w.get_mut(c).unwrap().creature.attack_target = Some(7);
        call(&mut w, hero, SET_COMBAT_STATE, &[O(c), I(1)]);
        assert_eq!(w.get(c).unwrap().creature.attack_target, Some(7));
        assert_eq!(
            w.combat_changes.iter().map(|&(c, v, _)| (c, v)).collect::<Vec<_>>(),
            [(c, 1)]
        );
    }

    /// SetCombatState (0x0065DD60) hands the int to `CCCreature::SetCombatState` (CALL 0x006AE0A0 at 0x0065DDBF) as given:
    /// GetCombatState answers it raw.
    #[test]
    fn set_combat_state_0x0065dd60_stores_the_int_raw() {
        use crate::scripting::commands::names::{GET_COMBAT_STATE, SET_COMBAT_STATE};
        let mut w = World::default();
        let hero = w.hero();
        let c = creature_elsewhere(&mut w);
        for v in [5, -3, 1, 0] {
            call(&mut w, hero, SET_COMBAT_STATE, &[O(c), I(v)]);
            assert_eq!(call(&mut w, hero, GET_COMBAT_STATE, &[O(c)]), [I(v)]);
        }
    }

    /// SetCombatState (0x0065DD60): GetCreatureById (CALL 0x005D58C0) answers null for a placeable or an area, and the `JZ`
    /// at 0x0065DDB6 skips the call: nothing stored, no enter or leave, the AI level left as it is.
    #[test]
    fn set_combat_state_0x0065dd60_runs_nothing_for_a_non_creature() {
        use crate::scripting::commands::names::SET_COMBAT_STATE;
        let mut w = World::default();
        let hero = w.hero();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.get_mut(p).unwrap().state.insert("ai_level", 3);
        call(&mut w, hero, SET_COMBAT_STATE, &[O(p), I(1)]);
        call(&mut w, hero, SET_COMBAT_STATE, &[O(area), I(1)]);
        let x = w.get(p).unwrap();
        assert!(!x.state.contains_key("combat_state"));
        assert_eq!(x.state.get("ai_level"), Some(&3));
        assert!(w.get(area).is_some_and(|a| !a.state.contains_key("combat_state")));
        assert!(w.combat_changes.is_empty());
    }

    /// SetCombatState (0x0065DD60): an id naming nothing is no creature (`JZ` at 0x0065DDB6): nothing changes.
    #[test]
    fn set_combat_state_0x0065dd60_changes_nothing_for_no_object() {
        use crate::scripting::commands::names::SET_COMBAT_STATE;
        let mut w = World::default();
        let hero = w.hero();
        let gone = creature_elsewhere(&mut w);
        w.destroy(gone);
        assert!(call(&mut w, hero, SET_COMBAT_STATE, &[O(gone), I(1)]).is_empty());
        assert!(w.combat_changes.is_empty());
    }

    /// SetCombatState (0x0065DD60) through `CCCreature::SetCombatState` (0x006AE0A0): each change runs the enter for a 1 and
    /// the leave for any other value, in order; the value held runs neither (`JZ` at 0x006AE0B0).
    #[test]
    fn set_combat_state_0x0065dd60_enters_or_leaves_at_each_change() {
        use crate::scripting::commands::names::SET_COMBAT_STATE;
        let mut w = World::default();
        let hero = w.hero();
        let c = creature_elsewhere(&mut w);
        for v in [1, 1, 2, 2, 0] {
            call(&mut w, hero, SET_COMBAT_STATE, &[O(c), I(v)]);
        }
        assert_eq!(
            w.combat_changes.iter().map(|&(c, v, _)| (c, v)).collect::<Vec<_>>(),
            [(c, 1), (c, 2), (c, 0)]
        );
    }

    /// GetCombatState (0x0065DDD0): a creature's combat word (`[[+0xC60]]`, read at 0x0065DE14) as SetCombatState stored
    /// it, raw.
    #[test]
    fn get_combat_state_0x0065ddd0_answers_the_state_stored_raw() {
        use crate::scripting::commands::names::{GET_COMBAT_STATE, SET_COMBAT_STATE};
        let mut w = World::default();
        let hero = w.hero();
        let c = creature_elsewhere(&mut w);
        call(&mut w, hero, SET_COMBAT_STATE, &[O(c), I(-9)]);
        assert_eq!(call(&mut w, hero, GET_COMBAT_STATE, &[O(c)]), [I(-9)]);
        call(&mut w, hero, SET_COMBAT_STATE, &[O(c), I(2)]);
        assert_eq!(call(&mut w, hero, GET_COMBAT_STATE, &[O(c)]), [I(2)]);
    }

    /// GetCombatState (0x0065DDD0): a creature never given a combat state answers 0.
    #[test]
    fn get_combat_state_0x0065ddd0_is_zero_for_a_creature_never_set() {
        use crate::scripting::commands::names::GET_COMBAT_STATE;
        let mut w = World::default();
        let hero = w.hero();
        let c = creature_elsewhere(&mut w);
        assert_eq!(call(&mut w, hero, GET_COMBAT_STATE, &[O(c)]), [I(0)]);
    }

    /// GetCombatState (0x0065DDD0) finds its object with GetCreatureById (CALL 0x005D58C0): a placeable or an area answers
    /// 0 (`JZ` at 0x0065DE0C keeps `XOR ESI, ESI` at 0x0065DDDD), whatever it holds.
    #[test]
    fn get_combat_state_0x0065ddd0_is_zero_for_a_non_creature() {
        use crate::scripting::commands::names::GET_COMBAT_STATE;
        let mut w = World::default();
        let hero = w.hero();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.get_mut(p).unwrap().state.insert("combat_state", 1);
        w.get_mut(area).unwrap().state.insert("combat_state", 1);
        assert_eq!(call(&mut w, hero, GET_COMBAT_STATE, &[O(p)]), [I(0)]);
        assert_eq!(call(&mut w, hero, GET_COMBAT_STATE, &[O(area)]), [I(0)]);
    }

    /// GetCombatState (0x0065DDD0): an id naming nothing answers 0 (`JZ` at 0x0065DE0C).
    #[test]
    fn get_combat_state_0x0065ddd0_is_zero_for_no_object() {
        use crate::scripting::commands::names::{GET_COMBAT_STATE, SET_COMBAT_STATE};
        let mut w = World::default();
        let hero = w.hero();
        let gone = creature_elsewhere(&mut w);
        call(&mut w, hero, SET_COMBAT_STATE, &[O(gone), I(1)]);
        w.destroy(gone);
        assert_eq!(call(&mut w, hero, GET_COMBAT_STATE, &[O(gone)]), [I(0)]);
    }

    /// GetCombatState (0x0065DDD0) pops the object and pushes one int (StackPushInteger at 0x0065DE1D).
    #[test]
    fn get_combat_state_0x0065ddd0_pushes_one_int() {
        use crate::scripting::commands::names::{GET_COMBAT_STATE, SET_COMBAT_STATE};
        let mut w = World::default();
        let hero = w.hero();
        let c = creature_elsewhere(&mut w);
        call(&mut w, hero, SET_COMBAT_STATE, &[O(c), I(1)]);
        let stack = call(&mut w, hero, GET_COMBAT_STATE, &[O(c)]);
        assert_eq!(stack.len(), 1);
        assert_eq!(stack[0], I(1));
    }

    /// SetCombatState (0x0065DD60) pops the object, then the int, and pushes nothing (returns 0 at 0x0065DDC4).
    #[test]
    fn set_combat_state_0x0065dd60_pushes_nothing() {
        use crate::scripting::commands::names::{GET_COMBAT_STATE, SET_COMBAT_STATE};
        let mut w = World::default();
        let hero = w.hero();
        let c = creature_elsewhere(&mut w);
        assert!(call(&mut w, hero, SET_COMBAT_STATE, &[O(c), I(1)]).is_empty());
        assert_eq!(call(&mut w, hero, GET_COMBAT_STATE, &[O(c)]), [I(1)]);
    }

    /// `GetCreatureTreasureCategory` (0x0065F430, command 315): a creature answers the category it holds (+0xBD0, read at
    /// 0x0065F466).
    #[test]
    fn get_creature_treasure_category_0x0065f430_a_creature_answers_its_category() {
        use crate::scripting::commands::names::GET_CREATURE_TREASURE_CATEGORY;
        use crate::scripting::value::Value::{Int as I, Object as O};
        use crate::test_support::{call, creature, world};
        let (mut w, area) = world();
        let hero = w.hero();
        let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        w.get_mut(c).unwrap().state.insert("treasure_category", 7);
        assert_eq!(call(&mut w, hero, GET_CREATURE_TREASURE_CATEGORY, &[O(c)]), [I(7)]);
        w.get_mut(c).unwrap().state.insert("treasure_category", 12);
        assert_eq!(call(&mut w, hero, GET_CREATURE_TREASURE_CATEGORY, &[O(c)]), [I(12)]);
    }

    /// `GetCreatureTreasureCategory` (0x0065F430): `GetCreatureById` answers null for any other kind, and the `JZ` at
    /// 0x0065F464 pushes the 0 it starts with (0x0065F43D), whatever category the object holds.
    #[test]
    fn get_creature_treasure_category_0x0065f430_answers_0_for_a_non_creature() {
        use crate::scripting::commands::names::GET_CREATURE_TREASURE_CATEGORY;
        use crate::scripting::value::Value::{Int as I, Object as O};
        use crate::test_support::{call, world};
        use crate::world::state::object::ObjectType;
        let (mut w, area) = world();
        let hero = w.hero();
        for kind in [ObjectType::Placeable, ObjectType::Item, ObjectType::Trigger] {
            let o = w.add(kind, "o", "o", area, Vec3::ZERO);
            w.get_mut(o).unwrap().state.insert("treasure_category", 7);
            assert_eq!(
                call(&mut w, hero, GET_CREATURE_TREASURE_CATEGORY, &[O(o)]),
                [I(0)],
                "{kind:?}"
            );
        }
        assert_eq!(call(&mut w, hero, GET_CREATURE_TREASURE_CATEGORY, &[O(area)]), [I(0)]);
    }

    /// `GetCreatureTreasureCategory` (0x0065F430): an id naming nothing (destroyed, never made, the invalid id) answers 0
    /// (`JZ` at 0x0065F464).
    #[test]
    fn get_creature_treasure_category_0x0065f430_an_id_naming_nothing_answers_0() {
        use crate::scripting::commands::names::GET_CREATURE_TREASURE_CATEGORY;
        use crate::scripting::value::Value::{Int as I, Object as O};
        use crate::test_support::{call, creature, world};
        let (mut w, area) = world();
        let hero = w.hero();
        let gone = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        w.get_mut(gone).unwrap().state.insert("treasure_category", 7);
        w.destroy(gone);
        for o in [gone, gone + 100, crate::scripting::value::OBJECT_INVALID] {
            assert_eq!(
                call(&mut w, hero, GET_CREATURE_TREASURE_CATEGORY, &[O(o)]),
                [I(0)],
                "{o}"
            );
        }
    }

    /// `GetCreatureTreasureCategory` (0x0065F430): a creature given no category answers 0.
    #[test]
    fn get_creature_treasure_category_0x0065f430_a_creature_without_one_answers_0() {
        use crate::scripting::commands::names::GET_CREATURE_TREASURE_CATEGORY;
        use crate::scripting::value::Value::{Int as I, Object as O};
        use crate::test_support::{call, creature, world};
        let (mut w, area) = world();
        let hero = w.hero();
        let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        w.get_mut(c).unwrap().state.remove("treasure_category");
        assert_eq!(call(&mut w, hero, GET_CREATURE_TREASURE_CATEGORY, &[O(c)]), [I(0)]);
    }

    /// `CCCreature::GetGender` (0x006A3650): a creature's gender is the one stored on its appearance (the record's byte
    /// +0x50, 0x006A3656), answered as stored; `GetCreatureGender` (0x0065A400) reads it.
    #[test]
    fn get_gender_0x006a3650_answers_the_stored_gender() {
        use crate::gui::portrait::GENDER_FEMALE;
        use crate::scripting::commands::names::GET_CREATURE_GENDER;
        use crate::scripting::value::Value::{Int as I, Object as O};
        use crate::test_support::{call, creature, world};
        let (mut w, area) = world();
        let hero = w.hero();
        let woman = creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(woman).unwrap().state.insert("gender", GENDER_FEMALE);
        let man = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        w.get_mut(man).unwrap().state.insert("gender", 1);
        assert_eq!(call(&mut w, hero, GET_CREATURE_GENDER, &[O(woman)]), [I(GENDER_FEMALE)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_GENDER, &[O(man)]), [I(1)]);
    }

    /// `CCCreature::GetGender` (0x006A3650) answers a gender set later: `SetCreatureGender` (0x0065A470) stores it on the
    /// appearance (CAppearance::SetGender, called at 0x0065A52F) and the getter reads the new value.
    #[test]
    fn get_gender_0x006a3650_follows_set_creature_gender() {
        use crate::gui::portrait::GENDER_FEMALE;
        use crate::scripting::commands::names::{GET_CREATURE_GENDER, SET_CREATURE_GENDER};
        use crate::scripting::value::Value::{Int as I, Object as O};
        use crate::test_support::{call, creature, world};
        let (mut w, area) = world();
        let hero = w.hero();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(c).unwrap().state.insert("gender", 1);
        call(&mut w, hero, SET_CREATURE_GENDER, &[O(c), I(GENDER_FEMALE)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_GENDER, &[O(c)]), [I(GENDER_FEMALE)]);
        call(&mut w, hero, SET_CREATURE_GENDER, &[O(c), I(1)]);
        assert_eq!(call(&mut w, hero, GET_CREATURE_GENDER, &[O(c)]), [I(1)]);
    }

    /// `SetCreatureGender` (0x0065A470): the number equal to the held gender (raw compare, 0x0065A50B) does nothing: no
    /// rebuild (no stuck projectiles let go, no LOD class filed) and the talk tables untouched, even for the leader.
    #[test]
    fn set_creature_gender_0x0065a470_the_held_gender_does_nothing() {
        use crate::gui::portrait::GENDER_FEMALE;
        use crate::scripting::commands::names::SET_CREATURE_GENDER;
        use crate::scripting::value::Value::{Int as I, Object as O};
        use crate::test_support::{call, world};
        let (mut w, _) = world();
        let hero = w.hero();
        w.get_mut(hero).unwrap().state.insert("gender", GENDER_FEMALE);
        w.get_mut(hero).unwrap().lod_class = crate::rendering::model_lod_level::LOD_CLASS_PARTY;
        call(&mut w, hero, SET_CREATURE_GENDER, &[O(hero), I(GENDER_FEMALE)]);
        assert!(!w.unstuck.contains(&hero));
        assert_eq!(
            w.get(hero).unwrap().lod_class,
            crate::rendering::model_lod_level::LOD_CLASS_PARTY
        );
        assert_eq!(w.party_state.talk_female, None);
    }

    /// `SetCreatureGender` (0x0065A470): a different number is stored clamped by `CAppearance::SetGender` (0x00747B50): 1 to 3
    /// kept, 0 and 4 stored as 1.
    #[test]
    fn set_creature_gender_0x0065a470_stores_the_gender_clamped() {
        use crate::scripting::commands::names::SET_CREATURE_GENDER;
        use crate::scripting::value::Value::{Int as I, Object as O};
        use crate::test_support::{call, creature, world};
        let (mut w, area) = world();
        let hero = w.hero();
        let c = creature(&mut w, area, 0, Vec3::new(2.0, 0.0, 0.0));
        for (given, stored) in [(3, 3), (4, 1), (2, 2), (0, 1)] {
            call(&mut w, hero, SET_CREATURE_GENDER, &[O(c), I(given)]);
            assert_eq!(w.get(c).unwrap().state.get("gender"), Some(&stored), "given {given}");
        }
    }

    /// `SetCreatureGender` (0x0065A470): an object that is no creature (slot 0x10's cast null, JZ at 0x0065A4FB) has nothing
    /// stored.
    #[test]
    fn set_creature_gender_0x0065a470_leaves_a_thing_not_a_creature() {
        use crate::scripting::commands::names::SET_CREATURE_GENDER;
        use crate::scripting::value::Value::{Int as I, Object as O};
        use crate::test_support::{call, world};
        let (mut w, area) = world();
        let hero = w.hero();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        call(&mut w, hero, SET_CREATURE_GENDER, &[O(p), I(2)]);
        assert_eq!(w.get(p).unwrap().state.get("gender"), None);
        assert!(!w.unstuck.contains(&p));
        // No object found (JZ at 0x0065A4E8): nothing either.
        call(
            &mut w,
            hero,
            SET_CREATURE_GENDER,
            &[O(crate::scripting::value::OBJECT_INVALID), I(2)],
        );
        assert!(w.unstuck.is_empty());
        assert_eq!(w.party_state.talk_female, None);
    }

    /// `SetCreatureGender` (0x0065A470): the object is popped first (0x0065A4A0), the integer second (0x0065A4CD), and
    /// nothing is pushed (the return at 0x0065A573).
    #[test]
    fn set_creature_gender_0x0065a470_pops_the_object_then_the_integer_and_pushes_nothing() {
        use crate::scripting::commands::names::SET_CREATURE_GENDER;
        use crate::scripting::value::Value::{Int as I, Object as O};
        use crate::test_support::{call, creature, world};
        let (mut w, area) = world();
        let hero = w.hero();
        let c = creature(&mut w, area, 0, Vec3::new(2.0, 0.0, 0.0));
        assert!(call(&mut w, hero, SET_CREATURE_GENDER, &[O(c), I(2)]).is_empty());
        assert_eq!(w.get(c).unwrap().state.get("gender"), Some(&2));
    }

    /// `SetCreatureGender` (0x0065A470): a new gender rebuilds through `SetAppearance` (0x006C1400 at 0x0065A562) as a
    /// changed appearance (the gender compare at 0x006C1472): the LOD class is filed (0x006C1551) and the stuck projectiles
    /// go (0x006C15AA).
    #[test]
    fn set_creature_gender_0x0065a470_another_gender_rebuilds_changed() {
        use crate::scripting::commands::names::SET_CREATURE_GENDER;
        use crate::scripting::value::Value::{Int as I, Object as O};
        use crate::test_support::{call, creature, world};
        let (mut w, area) = world();
        let hero = w.hero();
        let c = creature(&mut w, area, 0, Vec3::new(2.0, 0.0, 0.0));
        w.get_mut(c).unwrap().state.insert("gender", 1);
        w.get_mut(c).unwrap().lod_class = crate::rendering::model_lod_level::LOD_CLASS_PARTY;
        call(&mut w, hero, SET_CREATURE_GENDER, &[O(c), I(2)]);
        assert_eq!(
            w.get(c).unwrap().lod_class,
            crate::rendering::model_lod_level::LOD_CLASS_LEFT,
            "rebuilt"
        );
        assert!(w.unstuck.contains(&c), "a new gender is a change");
    }

    /// `SetCreatureGender` (0x0065A470): a number out of range for a gender-1 creature differs as given (0x0065A50B) and is
    /// rebuilt, but the copy's gender is 1 again, so the rebuild is unchanged (JZ at 0x006C147D): the LOD class is filed and no
    /// projectile let go.
    #[test]
    fn set_creature_gender_0x0065a470_a_number_clamped_to_the_held_gender_rebuilds_unchanged() {
        use crate::scripting::commands::names::SET_CREATURE_GENDER;
        use crate::scripting::value::Value::{Int as I, Object as O};
        use crate::test_support::{call, creature, world};
        let (mut w, area) = world();
        let hero = w.hero();
        let c = creature(&mut w, area, 0, Vec3::new(2.0, 0.0, 0.0));
        w.get_mut(c).unwrap().state.insert("gender", 1);
        w.get_mut(c).unwrap().lod_class = crate::rendering::model_lod_level::LOD_CLASS_PARTY;
        call(&mut w, hero, SET_CREATURE_GENDER, &[O(c), I(9)]);
        assert_eq!(
            w.get(c).unwrap().lod_class,
            crate::rendering::model_lod_level::LOD_CLASS_LEFT,
            "rebuilt"
        );
        assert!(!w.unstuck.contains(&c), "unchanged: the copy's gender is 1");
        assert_eq!(w.get(c).unwrap().state.get("gender"), Some(&1));
    }

    /// `CCCreature::SetGender` (0x006A68C0, CALL at 0x0065A56E): the party's leader's new gender orders the talk tables,
    /// female for 2 (0x006A68FD); a creature that is not the leader leaves them (JNZ at 0x006A68F5).
    #[test]
    fn set_gender_0x006a68c0_orders_the_talk_tables_for_the_leader_alone() {
        use crate::gui::portrait::GENDER_FEMALE;
        use crate::scripting::commands::names::SET_CREATURE_GENDER;
        use crate::scripting::value::Value::{Int as I, Object as O};
        use crate::test_support::{call, creature, world};
        let (mut w, area) = world();
        let hero = w.hero();
        let c = creature(&mut w, area, 0, Vec3::new(2.0, 0.0, 0.0));
        call(&mut w, hero, SET_CREATURE_GENDER, &[O(c), I(GENDER_FEMALE)]);
        assert_eq!(w.party_state.talk_female, None, "not the leader");
        call(&mut w, hero, SET_CREATURE_GENDER, &[O(hero), I(GENDER_FEMALE)]);
        assert_eq!(w.party_state.talk_female, Some(true));
        crate::game::party::membership::set_leader(&mut w, c);
        call(&mut w, hero, SET_CREATURE_GENDER, &[O(c), I(1)]);
        assert_eq!(w.party_state.talk_female, Some(false));
        call(&mut w, hero, SET_CREATURE_GENDER, &[O(hero), I(1)]);
        assert_eq!(
            w.party_state.talk_female,
            Some(false),
            "the hero is no longer the leader"
        );
    }

    /// `CCCreature::SetLocation` (0x006B6BC0): a creature put into another area whose first-entry flag (+0xC54) is still 0 queues
    /// SPAWN (0x006B6C0D) and has the flag set; a second move queues none. The script's SetLocation reaches it (0x0065B45B).
    #[test]
    fn creature_set_location_0x006b6bc0_spawns_on_the_first_entry() {
        use crate::scripting::commands::names::{GET_LOCATION, SET_LOCATION};
        use crate::scripting::value::Value::Object as O;
        /// Fixture: script.ldf's EVENT_TYPE_SPAWN, the type the world queues for the first entry.
        const SPAWN: i32 = 3;
        let (mut w, area) = crate::test_support::world();
        let elsewhere = w.add(
            crate::world::state::object::ObjectType::Area,
            "b",
            "b",
            w.module(),
            Vec3::ZERO,
        );
        let marker = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        let c = crate::test_support::creature(&mut w, elsewhere, 0, Vec3::new(1.0, 0.0, 0.0));
        let here = crate::test_support::call(&mut w, marker, GET_LOCATION, &[O(marker)]).remove(0);
        assert!(!w.has_queued(SPAWN));
        crate::test_support::call(&mut w, c, SET_LOCATION, &[O(c), here]);
        assert!(w.has_queued(SPAWN));
        assert_eq!(w.get(c).unwrap().area, area);
    }

    /// apr_base's `BCanBleed` by row, for `CanBleed` (0x006A3A30): row 1 reads 0, row 2 reads 1, row 3 reads 5; other
    /// rows and any other table or column read nothing.
    struct Bleeding;

    impl crate::world::game::Data for Bleeding {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            if table != crate::TABLE_APPEARANCE || column != "BCanBleed" {
                return None;
            }
            match row {
                1 => Some(0),
                2 => Some(1),
                3 => Some(5),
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

    /// 0x006A3A6C-0x006A3A73: a `BCanBleed` of 0 means the appearance cannot bleed.
    #[test]
    fn can_bleed_is_false_where_the_cell_is_zero() {
        assert!(!super::can_bleed(&Bleeding, 1));
    }

    /// 0x006A3A73 SETNZ: any non-zero `BCanBleed` means the appearance can bleed, not only 1.
    #[test]
    fn can_bleed_is_true_for_any_non_zero_cell() {
        assert!(super::can_bleed(&Bleeding, 2));
        assert!(super::can_bleed(&Bleeding, 3));
    }

    /// 0x006A3A55: the output starts at 1, so a row the table lacks can bleed.
    #[test]
    fn can_bleed_is_true_where_the_cell_is_not_read() {
        assert!(super::can_bleed(&Bleeding, 9));
    }

    /// 0x006A3A3C, 0x006A3A49: the cell is read from the appearance table (2) at the given appearance's row, so each
    /// appearance gets its own row's answer.
    #[test]
    fn can_bleed_reads_the_appearance_tables_row_of_the_appearance() {
        assert_eq!(crate::TABLE_APPEARANCE, 2);
        assert!(!super::can_bleed(&Bleeding, 1));
        assert!(super::can_bleed(&Bleeding, 2));
    }
}

#[cfg(test)]
mod hands {
    use super::*;
    use crate::game::combat::tests::call;
    use crate::scripting::commands::names::GET_WEAPONS_UNSHEATHED_STATUS;
    use crate::scripting::value::Value::{Int as I, Object as O};
    use crate::world::World;

    fn creature(record: i32) -> (World, u32) {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        w.get_mut(c).unwrap().state.insert(WEAPON_RECORD, record);
        (w, c)
    }

    /// A creature as `CCCreature::InitMembers` (0x006B4070) makes it, its combat data fresh from `CCCombatData::CCCombatData`
    /// (0x007C37A0): nothing set on it.
    fn made() -> (World, u32) {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        (w, c)
    }

    /// `CCCombatData::CCCombatData` (0x007C37A0): the combat state +0 is 0 (0x007C37F9), so a new creature is not in combat.
    #[test]
    fn combat_data_0x007c37a0_starts_out_of_combat() {
        let (mut w, c) = made();
        assert!(!crate::game::approach::is_in_combat(&w, c));
        assert_eq!(
            call(&mut w, c, crate::scripting::commands::names::GET_COMBAT_STATE, &[O(c)]),
            [I(0)]
        );
    }

    /// `CCCombatData::CCCombatData` (0x007C37A0): the attack target +4 is -1 (0x007C37FB), none.
    #[test]
    fn combat_data_0x007c37a0_starts_with_no_attack_target() {
        let (w, c) = made();
        assert_eq!(w.get(c).unwrap().creature.attack_target, None);
    }

    /// `CCCombatData::CCCombatData` (0x007C37A0): both drawn bytes +8 and +9 are 0 (0x007C3802, 0x007C3805), so neither
    /// hand is drawn and GetWeaponsUnsheathedStatus answers 0.
    #[test]
    fn combat_data_0x007c37a0_starts_with_both_hands_sheathed() {
        let (mut w, c) = made();
        let o = w.get(c).unwrap();
        assert!(!hand_drawn(o, true) && !hand_drawn(o, false));
        assert!(!weapons_drawn(o));
        assert_eq!(call(&mut w, c, GET_WEAPONS_UNSHEATHED_STATUS, &[O(c)]), [I(0)]);
    }

    /// `CCCombatData::CCCombatData` (0x007C37A0): the template WeaponsDrawn byte +0xA is 0 (0x007C3808), so out of combat
    /// a new creature's movement mode (`GetMovementMode` 0x00745250) is 2, sheathe.
    #[test]
    fn combat_data_0x007c37a0_starts_with_the_template_sheathed() {
        let (w, c) = made();
        assert_eq!(crate::ai::drive::creature_movement_mode(&w, c), 2);
    }

    /// `CCCombatData::CCCombatData` (0x007C37A0): the weapon set record +0x1C is `s_weaponSetNone`, -1 (CombatTreeSetRecord's
    /// constructor 0x006A4450, the store at 0x006A44A7): `WeaponsDrawn` (0x007C34C0) reads it as the none record, drawn by
    /// the main hand alone, where WS or DW (1, 3) would need both.
    #[test]
    fn combat_data_0x007c37a0_starts_with_the_none_weapon_set_record() {
        let (mut w, c) = made();
        let o = w.get_mut(c).unwrap();
        set_weapons_drawn(o, true, DrawnHand::Main);
        assert!(weapons_drawn(o));
        for both in [1, 3] {
            let (mut w, c) = made();
            let o = w.get_mut(c).unwrap();
            set_weapon_set_record(o, both);
            set_weapons_drawn(o, true, DrawnHand::Main);
            assert!(!weapons_drawn(o), "{both}");
        }
    }

    /// `CCCombatData::CCCombatData` (0x007C37A0): the weapon style +0x5C is 0, none (0x007C3811).
    #[test]
    fn combat_data_0x007c37a0_starts_with_no_weapon_style() {
        let (mut w, c) = made();
        assert_eq!(weapon_style(w.get(c).unwrap()), 0);
        assert_eq!(
            call(&mut w, c, crate::scripting::commands::names::GET_WEAPON_STYLE, &[O(c)]),
            [I(0)]
        );
    }

    /// `CCCombatData::CCCombatData` (0x007C37A0): the aim loop time +0x60 and the attack time +0x64 are 0 (0x007C380E,
    /// 0x007C3814): no time the scripts asked for, so a swing plays its clip at its own length.
    #[test]
    fn combat_data_0x007c37a0_starts_with_no_attack_or_aim_time() {
        let (w, c) = made();
        let a = &w.get(c).unwrap().creature.attack;
        assert_eq!((a.duration, a.aim_loop), (None, None));
        let t = crate::game::combat::attack::swing::swing_timing(a.duration, Some(1.0), 1.5);
        assert_eq!(t.speed, 1.0);
    }

    /// `CCCombatData::CCCombatData` (0x007C37A0): the kept impact effects +0x68 start empty (the vector at 0x007C37EB).
    #[test]
    fn combat_data_0x007c37a0_keeps_no_impact_effects() {
        let (w, c) = made();
        assert!(w.get(c).unwrap().creature.attack.effects.is_empty());
    }

    /// A sword and shield (WS) is drawn for the scripts only once both hands are: its draw clip raises the left hand's event
    /// (EquipL, 0.30 s) before the right's (EquipR, 0.63 s), and GetWeaponsUnsheathedStatus answers 1 after the second
    /// (`WeaponsDrawn` 0x007C34C0). A one-hander is drawn with the main hand alone.
    #[test]
    fn a_two_handed_style_is_drawn_when_both_hands_are() {
        let (mut w, c) = creature(1);
        for (event, answer) in [(4, 0), (3, 1)] {
            equip_animation_event(w.get_mut(c).unwrap(), event);
            assert_eq!(
                call(&mut w, c, GET_WEAPONS_UNSHEATHED_STATUS, &[O(c)]),
                [I(answer)],
                "after event {event}"
            );
        }
        let (mut w, c) = creature(0);
        equip_animation_event(w.get_mut(c).unwrap(), 4);
        assert_eq!(call(&mut w, c, GET_WEAPONS_UNSHEATHED_STATUS, &[O(c)]), [I(0)]);
        equip_animation_event(w.get_mut(c).unwrap(), 3);
        assert_eq!(call(&mut w, c, GET_WEAPONS_UNSHEATHED_STATUS, &[O(c)]), [I(1)]);
    }

    /// The sheathe's first event (UnequipR) leaves the shield hand drawn, though the creature no longer counts as drawn; the
    /// second finishes it. A staff's sheathe clip that fires UnequipL moves no hand it holds: its main hand stays drawn.
    #[test]
    fn a_sheathe_event_moves_its_own_hand_alone() {
        let (mut w, c) = creature(1);
        set_weapons_drawn(w.get_mut(c).unwrap(), true, DrawnHand::Both);
        equip_animation_event(w.get_mut(c).unwrap(), 5);
        let o = w.get(c).unwrap();
        assert!(
            !hand_drawn(o, true) && hand_drawn(o, false),
            "only the main hand sheathed"
        );
        assert!(!weapons_drawn(o));
        equip_animation_event(w.get_mut(c).unwrap(), 6);
        assert!(!hand_drawn(w.get(c).unwrap(), false));

        let (mut w, staff) = creature(-1);
        set_weapons_drawn(w.get_mut(staff).unwrap(), true, DrawnHand::Both);
        equip_animation_event(w.get_mut(staff).unwrap(), 6);
        assert!(
            weapons_drawn(w.get(staff).unwrap()),
            "UnequipL does not sheathe a main-hand staff"
        );
    }

    /// The drawn bytes (main, off) of a creature, read back.
    fn bytes(w: &World, c: u32) -> (bool, bool) {
        let o = w.get(c).unwrap();
        (hand_drawn(o, true), hand_drawn(o, false))
    }

    /// `HandleEquipAnimationEvent` (0x006A64B0) on each hand's other byte: the event's own hand takes `drawn`, the other
    /// keeps what it had, whichever that was.
    fn moves_its_own_hand(event: i32, main: bool, drawn: bool) {
        for other in [false, true] {
            let (mut w, c) = creature(-1);
            let o = w.get_mut(c).unwrap();
            set_weapons_drawn(o, !drawn, if main { DrawnHand::Main } else { DrawnHand::Off });
            set_weapons_drawn(o, other, if main { DrawnHand::Off } else { DrawnHand::Main });
            equip_animation_event(w.get_mut(c).unwrap(), event);
            let want = if main { (drawn, other) } else { (other, drawn) };
            assert_eq!(bytes(&w, c), want, "event {event}, other hand {other}");
        }
    }

    /// `HandleEquipAnimationEvent` (0x006A64B0): EquipR (3) passes isEquip 1 (0x006A6604) and the event to `UpdateWeaponTrees`
    /// (0x006A56B0), which sets the main hand's byte (hand 1 at 0x006A58EB) alone.
    #[test]
    fn handle_equip_animation_event_0x006a64b0_equip_r_draws_the_main_hand() {
        moves_its_own_hand(3, true, true);
    }

    /// `HandleEquipAnimationEvent` (0x006A64B0): EquipL (4) passes isEquip 1 (0x006A6609), and the off hand's byte (hand 2 at
    /// 0x006A58E1) alone is set.
    #[test]
    fn handle_equip_animation_event_0x006a64b0_equip_l_draws_the_off_hand() {
        moves_its_own_hand(4, false, true);
    }

    /// `HandleEquipAnimationEvent` (0x006A64B0): UnequipR (5) passes isEquip 0 (0x006A6609), clearing the main hand's byte alone.
    #[test]
    fn handle_equip_animation_event_0x006a64b0_unequip_r_sheathes_the_main_hand() {
        moves_its_own_hand(5, true, false);
    }

    /// `HandleEquipAnimationEvent` (0x006A64B0): UnequipL (6) passes isEquip 0, clearing the off hand's byte alone.
    #[test]
    fn handle_equip_animation_event_0x006a64b0_unequip_l_sheathes_the_off_hand() {
        moves_its_own_hand(6, false, false);
    }

    /// `HandleEquipAnimationEvent` (0x006A64B0): isEquip is the event id's alone (0x006A6601-0x006A6610), so a creature
    /// holding nothing has each hand's byte set and cleared all the same.
    #[test]
    fn handle_equip_animation_event_0x006a64b0_moves_an_empty_hand() {
        let (mut w, c) = creature(-1);
        equip_animation_event(w.get_mut(c).unwrap(), 3);
        equip_animation_event(w.get_mut(c).unwrap(), 4);
        assert_eq!(bytes(&w, c), (true, true));
        equip_animation_event(w.get_mut(c).unwrap(), 5);
        equip_animation_event(w.get_mut(c).unwrap(), 6);
        assert_eq!(bytes(&w, c), (false, false));
    }

    /// `HandleEquipAnimationEvent` (0x006A64B0): each event calls `UpdateWeaponTrees` once (0x006A661D), equip for 3 and 4
    /// and not for 5 and 6, in the order raised.
    #[test]
    fn handle_equip_animation_event_0x006a64b0_orders_the_weapon_trees_once_each() {
        use crate::world::properties::TreeOrder::WeaponTrees;
        for (event, equip) in [(3, true), (4, true), (5, false), (6, false)] {
            let (mut w, c) = creature(-1);
            w.get_mut(c).unwrap().creature.tree_orders.clear();
            equip_animation_event(w.get_mut(c).unwrap(), event);
            assert_eq!(
                w.get(c).unwrap().creature.tree_orders,
                [WeaponTrees { equip }],
                "event {event}"
            );
        }
    }

    /// `HandleEquipAnimationEvent` (0x006A64B0) with `WeaponsDrawn` (0x007C34C0): a weapon and shield (record 1) is drawn
    /// after EquipL then EquipR, and after UnequipR then UnequipL both bytes are clear and it is not.
    #[test]
    fn handle_equip_animation_event_0x006a64b0_a_draw_then_a_sheathe_of_both_hands() {
        let (mut w, c) = creature(1);
        equip_animation_event(w.get_mut(c).unwrap(), 4);
        equip_animation_event(w.get_mut(c).unwrap(), 3);
        assert_eq!(bytes(&w, c), (true, true));
        assert!(weapons_drawn(w.get(c).unwrap()));
        equip_animation_event(w.get_mut(c).unwrap(), 5);
        equip_animation_event(w.get_mut(c).unwrap(), 6);
        assert_eq!(bytes(&w, c), (false, false));
        assert!(!weapons_drawn(w.get(c).unwrap()));
    }

    /// `CCCreature::OnAnimationEvent` (0x006C0BF0) hands only events 3 to 6 to `OnEquipAnimationEvent` (0x006AAC00), so any
    /// other id moves neither hand of a drawn creature and orders no trees.
    #[test]
    fn handle_equip_animation_event_0x006a64b0_other_events_do_nothing() {
        let (mut w, c) = creature(1);
        set_weapons_drawn(w.get_mut(c).unwrap(), true, DrawnHand::Both);
        w.get_mut(c).unwrap().creature.tree_orders.clear();
        for id in [0, 1, 2, 7, 8, 11] {
            equip_animation_event(w.get_mut(c).unwrap(), id);
        }
        assert_eq!(bytes(&w, c), (true, true));
        assert!(w.get(c).unwrap().creature.tree_orders.is_empty());
    }

    /// Changing the item in a weapon hand sheathes a drawn creature (the model is rebuilt with the weapon sheathed); changing
    /// another slot keeps it drawn, both hands raised again (`RefreshWieldedWeapons` 0x006A6640).
    #[test]
    fn equipping_a_weapon_sheathes_and_other_gear_does_not() {
        let (mut w, c) = creature(1);
        set_weapons_drawn(w.get_mut(c).unwrap(), true, DrawnHand::Both);
        refresh_wielded_weapons(w.get_mut(c).unwrap(), 2);
        assert!(weapons_drawn(w.get(c).unwrap()));
        refresh_wielded_weapons(w.get_mut(c).unwrap(), 1);
        let o = w.get(c).unwrap();
        assert!(!hand_drawn(o, true) && !hand_drawn(o, false));
    }

    /// A creature whose template has WeaponsDrawn is brought to both hands drawn at its load, after its equipment (which
    /// sheathes), and to nothing without it; the idle re-check queues the draw, or the toggle, with no delay
    /// (`RecheckWeaponsDrawn` 0x006A8580).
    #[test]
    fn the_load_restores_both_hands_for_a_template_that_is_drawn() {
        let (mut w, c) = creature(3);
        w.get_mut(c).unwrap().state.insert(TEMPLATE_DRAWN, 1);
        refresh_wielded_weapons(w.get_mut(c).unwrap(), 0);
        assert_eq!(recheck_instant(w.get_mut(c).unwrap(), false), Recheck::Drawn);
        let o = w.get(c).unwrap();
        assert!(hand_drawn(o, true) && hand_drawn(o, false) && weapons_drawn(o));
        assert_eq!(recheck_instant(w.get_mut(c).unwrap(), false), Recheck::Same);

        let (mut w, plain) = creature(0);
        assert_eq!(recheck_instant(w.get_mut(plain).unwrap(), false), Recheck::Same);
        assert!(!weapons_drawn(w.get(plain).unwrap()));

        let (mut w, c) = creature(0);
        w.get_mut(c).unwrap().state.insert(TEMPLATE_DRAWN, 1);
        assert_eq!(recheck_weapons_drawn(&mut w, c, false), Recheck::Queued);
        assert_eq!(
            w.get(c).unwrap().commands.back().map(|q| q.ints.clone()),
            Some(vec![1, 0])
        );
    }

    /// A creature for `RecheckWeaponsDrawn` (0x006A8580): a dual-weapon record, both hands' bytes `drawn`, the template's
    /// byte (+0xC60 +0x0A) `template`, no tree order or command left over.
    fn rechecked(drawn: bool, template: bool) -> (World, u32) {
        let (mut w, c) = creature(3);
        let o = w.get_mut(c).unwrap();
        set_weapons_drawn(o, drawn, DrawnHand::Both);
        o.state.insert(TEMPLATE_DRAWN, i32::from(template));
        o.creature.tree_orders.clear();
        (w, c)
    }

    /// `RecheckWeaponsDrawn` (0x006A8580): `WeaponsDrawn` equal to the template's byte with force off returns 0 at once
    /// (0x006A85B3-0x006A85BE), in either form: no command, no hand moved, no trees ordered.
    #[test]
    fn recheck_weapons_drawn_0x006a8580_does_nothing_where_drawn_is_the_templates() {
        for state in [false, true] {
            let (mut w, c) = rechecked(state, state);
            assert_eq!(recheck_weapons_drawn(&mut w, c, false), Recheck::Same);
            assert_eq!(recheck_instant(w.get_mut(c).unwrap(), false), Recheck::Same);
            let o = w.get(c).unwrap();
            assert!(o.commands.is_empty() && o.current.is_none(), "drawn {state}");
            assert_eq!(bytes(&w, c), (state, state));
            assert!(w.get(c).unwrap().creature.tree_orders.is_empty());
        }
    }

    /// `RecheckWeaponsDrawn` (0x006A8580): force (`CMP [ESP+0x24], 0` at 0x006A85B7) acts though the drawn state already is
    /// the template's: the queued form queues its Sheathing, the instant form raises the draws of a drawn template.
    #[test]
    fn recheck_weapons_drawn_0x006a8580_force_acts_on_an_equal_state() {
        let (mut w, c) = rechecked(true, true);
        assert_eq!(recheck_weapons_drawn(&mut w, c, true), Recheck::Queued);
        assert_eq!(w.get(c).unwrap().commands.len(), 1);

        let (mut w, c) = rechecked(true, true);
        assert_eq!(recheck_instant(w.get_mut(c).unwrap(), true), Recheck::Drawn);
        assert_eq!(w.get(c).unwrap().creature.tree_orders.len(), 2);

        let (mut w, c) = rechecked(false, false);
        assert_eq!(recheck_weapons_drawn(&mut w, c, true), Recheck::Queued);
        assert_eq!(w.get(c).unwrap().commands.back().map(|q| q.ints[0]), Some(2));
    }

    /// `RecheckWeaponsDrawn(0, ..)` (0x006A8580) with a drawn template and sheathed hands: a Sheathing (39) queued at the back
    /// with int 0 1, a draw (`MOV EBX, 1` at 0x006A8611, `SetInteger(0, EBX)` 0x006A864A); the answer 1.
    #[test]
    fn recheck_weapons_drawn_0x006a8580_queues_a_draw_for_a_drawn_template() {
        let (mut w, c) = rechecked(false, true);
        assert_eq!(recheck_weapons_drawn(&mut w, c, false), Recheck::Queued);
        let q = w.get(c).unwrap().commands.back().cloned().unwrap();
        assert_eq!((q.kind, q.ints[0]), (crate::game::commands::SHEATHING, 1));
    }

    /// `RecheckWeaponsDrawn(0, ..)` (0x006A8580) with a template that is not drawn and drawn hands: the Sheathing's int 0 is
    /// 2, the toggle (`MOV EBX, 2` at 0x006A860A).
    #[test]
    fn recheck_weapons_drawn_0x006a8580_queues_the_toggle_for_a_sheathed_template() {
        let (mut w, c) = rechecked(true, false);
        assert_eq!(recheck_weapons_drawn(&mut w, c, false), Recheck::Queued);
        let q = w.get(c).unwrap().commands.back().cloned().unwrap();
        assert_eq!((q.kind, q.ints[0]), (crate::game::commands::SHEATHING, 2));
    }

    /// `RecheckWeaponsDrawn(0, ..)` (0x006A8580): `QueueNewCommand`'s last argument is 0 (0x006A864F-0x006A8657), so the
    /// Sheathing sends no COMMAND_COMPLETE; it goes in at the back, behind a command already queued, and the queued form
    /// moves no hand itself.
    #[test]
    fn recheck_weapons_drawn_0x006a8580_queues_a_silent_sheathing_at_the_back() {
        let (mut w, c) = rechecked(false, true);
        w.add_command(
            c,
            crate::game::commands::CommandData {
                kind: crate::game::commands::WAIT,
                ..Default::default()
            },
        );
        let before = w.get(c).unwrap().commands.len();
        assert_eq!(recheck_weapons_drawn(&mut w, c, false), Recheck::Queued);
        let o = w.get(c).unwrap();
        assert_eq!(o.commands.len(), before + 1);
        let q = o.commands.back().unwrap();
        assert_eq!((q.kind, q.silent), (crate::game::commands::SHEATHING, true));
        assert_eq!(bytes(&w, c), (false, false));
        assert!(w.get(c).unwrap().creature.tree_orders.is_empty());
    }

    /// `RecheckWeaponsDrawn(1, ..)` (0x006A8580) with a drawn template and sheathed hands: `SetCombatTrees(1)` (0x006A85EC, the
    /// host's on [`Recheck::Drawn`]), then events 3 and 4 (0x006A85F5, 0x006A85FE) draw both hands, each ordering the weapon
    /// trees; no command is queued.
    #[test]
    fn recheck_weapons_drawn_0x006a8580_instant_draws_both_hands_for_a_drawn_template() {
        use crate::world::properties::TreeOrder::WeaponTrees;
        let (mut w, c) = rechecked(false, true);
        assert_eq!(recheck_instant(w.get_mut(c).unwrap(), false), Recheck::Drawn);
        let o = w.get(c).unwrap();
        assert_eq!(bytes(&w, c), (true, true));
        assert!(weapons_drawn(o));
        assert_eq!(
            o.creature.tree_orders,
            [WeaponTrees { equip: true }, WeaponTrees { equip: true }]
        );
        assert!(o.commands.is_empty() && o.current.is_none());
    }

    /// `RecheckWeaponsDrawn(1, ..)` (0x006A8580) with a template that is not drawn and drawn hands: nothing (`JNZ 0x006A8663`
    /// at 0x006A85E6), the hands left drawn, yet the answer 1, not the equal state's 0.
    #[test]
    fn recheck_weapons_drawn_0x006a8580_instant_keeps_a_sheathed_templates_hands() {
        let (mut w, c) = rechecked(true, false);
        assert_eq!(recheck_instant(w.get_mut(c).unwrap(), false), Recheck::Kept);
        assert_eq!(bytes(&w, c), (true, true));
        let o = w.get(c).unwrap();
        assert!(o.creature.tree_orders.is_empty() && o.commands.is_empty());
    }

    /// `RecheckWeaponsDrawn(1, 0)` (0x006A8580) twice on a drawn template: the first draws both hands, and the second finds
    /// `WeaponsDrawn` (0x007C34C0) equal to the template's byte and returns 0 with nothing more ordered.
    #[test]
    fn recheck_weapons_drawn_0x006a8580_instant_again_after_the_draw_does_nothing() {
        let (mut w, c) = rechecked(false, true);
        assert_eq!(recheck_instant(w.get_mut(c).unwrap(), false), Recheck::Drawn);
        w.get_mut(c).unwrap().creature.tree_orders.clear();
        assert_eq!(recheck_instant(w.get_mut(c).unwrap(), false), Recheck::Same);
        assert!(w.get(c).unwrap().creature.tree_orders.is_empty());
        assert_eq!(bytes(&w, c), (true, true));
    }

    /// `RecheckWeaponsDrawn` (0x006A8580) compares with `WeaponsDrawn` (0x007C34C0), not with a hand's byte: a weapon and shield
    /// (record 1) with the main hand alone drawn is not drawn, so a drawn template still queues the draw.
    #[test]
    fn recheck_weapons_drawn_0x006a8580_compares_weapons_drawn_not_one_hand() {
        let (mut w, c) = creature(1);
        let o = w.get_mut(c).unwrap();
        set_weapons_drawn(o, true, DrawnHand::Main);
        o.state.insert(TEMPLATE_DRAWN, 1);
        assert_eq!(recheck_weapons_drawn(&mut w, c, false), Recheck::Queued);
        assert_eq!(w.get(c).unwrap().commands.back().map(|q| q.ints[0]), Some(1));
    }
}

/// Contracts of a creature's client update, through core's public API (DAOLib dev/EFFECTS.md, COMBAT.md; the exe's address in each
/// name). A refactor that breaks one changes what scripts read or what is drawn.
#[cfg(test)]
mod creature_tests {
    use crate::math::Vec3;
    use crate::scripting::commands::names::{
        GET_NAME, SET_LOC_NAME, SET_STEALTH_ENABLED, UT_GET_NEAREST_OBJECT_BY_TAG,
    };
    use crate::world::World;
    use crate::world::creature::refresh_shown_in_room;
    use crate::world::creature::set_animation_paused;
    use crate::world::creature::set_is_statue;
    use crate::world::creature::set_shown_in_room;
    use crate::world::creature::shown_in_room;
    use crate::world::creature::within_camera_range;
    use crate::world::state::object::ObjectType;

    fn creature(w: &mut World) -> u32 {
        w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO)
    }

    /// CCCreature::RefreshIsInParty 0x006BD4D0 (0x006BD591-0x006BD5D0), CRoom::GetDarknessLevel 0x005D33E0: an automatic creature's
    /// shown-in-room flag is on exactly when it has a room whose darkness is below 0.7; a room seen before (0.7) and one never seen
    /// (1.0) show nothing, and a creature with no room is not shown.
    #[test]
    fn refresh_is_in_party_shows_a_creature_in_a_room_below_point_seven() {
        let mut w = World::default();
        let c = creature(&mut w);
        assert!(!shown_in_room(&w, c), "the constructor's flag is 0 (0x006998B3)");
        for (darkness, shown) in [
            (Some(0.0), true),
            (Some(0.69), true),
            (Some(0.7), false),
            (Some(1.0), false),
            (None, false),
        ] {
            refresh_shown_in_room(&mut w, c, darkness);
            assert_eq!(shown_in_room(&w, c), shown, "darkness {darkness:?}");
        }
    }

    /// RefreshIsInParty 0x006BD4D0 at 0x006BD5B0-0x006BD5BD: `FLD 0.7; FCOMPP; TEST AH, 0x41; JNZ off`, so on only for
    /// 0.7 > darkness: a NaN darkness (unordered, C0 and C3 set) is off, as exactly 0.7 is.
    #[test]
    fn refresh_is_in_party_0x006bd5ba_a_nan_darkness_is_not_shown() {
        use crate::world::rooms::DARK_SEEN_BEFORE;
        let mut w = World::default();
        let c = creature(&mut w);
        set_shown_in_room(&mut w, c, true);
        refresh_shown_in_room(&mut w, c, Some(f32::NAN));
        assert!(!shown_in_room(&w, c));
        refresh_shown_in_room(&mut w, c, Some(0.69));
        assert!(shown_in_room(&w, c));
        refresh_shown_in_room(&mut w, c, Some(DARK_SEEN_BEFORE));
        assert!(!shown_in_room(&w, c));
    }

    /// RefreshIsInParty 0x006BD598 `JZ 0x006BD5D2`: with +0x23D clear the flag is not made at all, left on or off as it
    /// stands, whatever the room's darkness, and nothing wakes.
    #[test]
    fn refresh_is_in_party_0x006bd598_without_automatic_showing_leaves_the_flag() {
        let mut w = World::default();
        let c = creature(&mut w);
        w.get_mut(c).unwrap().shown_automatic = false;
        for darkness in [Some(0.0), Some(1.0), None] {
            assert!(!refresh_shown_in_room(&mut w, c, darkness));
            assert!(!shown_in_room(&w, c), "left off, darkness {darkness:?}");
        }
        set_shown_in_room(&mut w, c, true);
        for darkness in [Some(1.0), None, Some(0.0)] {
            assert!(!refresh_shown_in_room(&mut w, c, darkness));
            assert!(shown_in_room(&w, c), "left on, darkness {darkness:?}");
        }
    }

    /// RefreshIsInParty 0x006BD5A1 `JZ 0x006BD5C3`: with +0x23D set and no room (+0x41C null) the flag is turned off.
    #[test]
    fn refresh_is_in_party_0x006bd5a1_no_room_turns_the_flag_off() {
        let mut w = World::default();
        let c = creature(&mut w);
        set_shown_in_room(&mut w, c, true);
        assert!(!refresh_shown_in_room(&mut w, c, None));
        assert!(!shown_in_room(&w, c));
    }

    /// RefreshIsInParty 0x006BD5D0 through slot 0x134 (`SetShownInRoom` 0x006A0EA0): the refresh answers a turn to on, for the
    /// host to wake the throttle, once; on again, or off, wakes nothing.
    #[test]
    fn refresh_is_in_party_0x006bd5d0_wakes_the_throttle_only_on_a_turn_on() {
        let mut w = World::default();
        let c = creature(&mut w);
        assert!(refresh_shown_in_room(&mut w, c, Some(0.0)));
        assert!(!refresh_shown_in_room(&mut w, c, Some(0.5)));
        assert!(!refresh_shown_in_room(&mut w, c, Some(1.0)));
        assert!(refresh_shown_in_room(&mut w, c, Some(0.25)));
    }

    /// `CCCreature::SetAnimationPaused` (0x0069F590) pausing (a nonzero byte, the JZ at 0x0069F5AA not taken) disables the
    /// creature's look-at (`LookAt::Disable` 0x006C9E60 at 0x0069F5AC) and does not enable it.
    #[test]
    fn set_animation_paused_0x0069f590_pausing_disables_the_look_at() {
        let mut w = World::default();
        let c = creature(&mut w);
        set_animation_paused(&mut w, c, true);
        assert_eq!(w.look_at_switches, [(c, false)]);
    }

    /// `CCCreature::SetAnimationPaused` (0x0069F590) resuming (a zero byte, the JZ at 0x0069F5AA taken) enables the creature's
    /// look-at (`LookAt::Enable` 0x006CAB00 at 0x0069F5B6) and does not disable it.
    #[test]
    fn set_animation_paused_0x0069f590_resuming_enables_the_look_at() {
        let mut w = World::default();
        let c = creature(&mut w);
        set_animation_paused(&mut w, c, false);
        assert_eq!(w.look_at_switches, [(c, true)]);
    }

    /// `CCCreature::SetAnimationPaused` (0x0069F590) acts on the look-at inside the call (0x0069F5AC, 0x0069F5B6), so calls
    /// take effect in the order made: a resume then a pause ends disabled, and a pause after it resumed ends enabled.
    #[test]
    fn set_animation_paused_0x0069f590_calls_take_effect_in_their_order() {
        let mut w = World::default();
        let c = creature(&mut w);
        set_animation_paused(&mut w, c, false);
        set_animation_paused(&mut w, c, true);
        assert_eq!(
            w.look_at_switches,
            [(c, true), (c, false)],
            "the pause came last: disabled"
        );
        set_animation_paused(&mut w, c, false);
        assert_eq!(
            w.look_at_switches,
            [(c, true), (c, false), (c, true)],
            "the resume came last: enabled"
        );
    }

    /// `CCCreature::SetAnimationPaused` (0x0069F590) changes the look-at of the creature it is called on (`GetLookAt`
    /// 0x0069E9D0 on `this` at 0x0069F5A1) and no other's.
    #[test]
    fn set_animation_paused_0x0069f590_changes_only_its_own_creatures_look_at() {
        let mut w = World::default();
        let a = creature(&mut w);
        let b = creature(&mut w);
        assert_ne!(a, b);
        set_animation_paused(&mut w, a, true);
        set_animation_paused(&mut w, b, false);
        assert_eq!(w.look_at_switches, [(a, false), (b, true)]);
    }

    /// `CCCreature::SetIsStatue` (0x0069F4A0) pauses through slot 0x4C, the creature's `SetAnimationPaused` (0x0069F590): a
    /// statue's look-at is disabled (0x0069F4C9), and a creature made one again has it enabled (0x0069F515).
    #[test]
    fn set_animation_paused_0x0069f590_is_reached_by_set_is_statue() {
        let mut w = World::default();
        let c = creature(&mut w);
        set_is_statue(&mut w, c, true);
        assert_eq!(w.look_at_switches, [(c, false)]);
        set_is_statue(&mut w, c, false);
        assert_eq!(w.look_at_switches, [(c, false), (c, true)]);
    }

    /// `CCCreature::SetIsStatue` (0x0069F4A0) does nothing for an object that is not a creature, so its look-at is never
    /// paused or resumed by it (slot 0x4C is the creature's `SetAnimationPaused` 0x0069F590 only on a creature).
    #[test]
    fn set_animation_paused_0x0069f590_is_not_reached_for_a_statue_that_is_no_creature() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        set_is_statue(&mut w, p, true);
        set_is_statue(&mut w, p, false);
        assert!(w.look_at_switches.is_empty());
    }

    /// CCCreature::SetShownInRoom 0x006A0EA0: a creature turned on stores the throttle's wake-up value, so the host is told only of the
    /// change to on; the same value again changes nothing.
    #[test]
    fn set_shown_in_room_answers_only_a_change_to_on() {
        let mut w = World::default();
        let c = creature(&mut w);
        assert!(set_shown_in_room(&mut w, c, true));
        assert!(!set_shown_in_room(&mut w, c, true));
        assert!(!set_shown_in_room(&mut w, c, false));
        assert!(set_shown_in_room(&mut w, c, true));
        assert!(!refresh_shown_in_room(&mut w, c, Some(0.0)));
    }

    /// CCCreature::GetShownInRoom 0x006A0E70: a stealthed creature outside the party (+0x4F8 clear, +0x7F0 set) is not shown
    /// even with its room flag set (`JNZ 0x006A0E9B` at 0x006A0E92).
    #[test]
    fn get_shown_in_room_hides_a_stealthed_creature_outside_the_party() {
        let mut w = World::default();
        let other = creature(&mut w);
        w.get_mut(other).unwrap().state.insert("stealth", 1);
        set_shown_in_room(&mut w, other, true);
        assert!(!shown_in_room(&w, other));
    }

    /// CCCreature::GetShownInRoom 0x006A0E70: with the room flag (+0x23C, `CCObject::GetShownInRoom` 0x006951C0) clear the
    /// answer is false at once (`JZ 0x006A0E9B` at 0x006A0E7A), for a party member and for a creature not stealthed alike.
    #[test]
    fn get_shown_in_room_is_false_without_the_room_flag() {
        let mut w = World::default();
        let hero = w.hero();
        let other = creature(&mut w);
        for c in [hero, other] {
            set_shown_in_room(&mut w, c, false);
            assert!(!shown_in_room(&w, c));
        }
        w.get_mut(hero).unwrap().state.insert("stealth", 1);
        assert!(!shown_in_room(&w, hero), "a stealthed party member out of view");
    }

    /// CCCreature::GetShownInRoom 0x006A0E70: with the room flag set, a stealth word (+0x7F0) of 0 shows the creature, in the
    /// party or not (`CMP dword [ESI+0x7F0], 0` at 0x006A0E8B falling through to the true return).
    #[test]
    fn get_shown_in_room_shows_a_creature_not_stealthed() {
        let mut w = World::default();
        let hero = w.hero();
        let other = creature(&mut w);
        for c in [hero, other] {
            w.get_mut(c).unwrap().state.insert("stealth", 0);
            set_shown_in_room(&mut w, c, true);
            assert!(shown_in_room(&w, c));
        }
    }

    /// CCCreature::GetShownInRoom 0x006A0E70: a party member (+0x4F8 set, the hero here) with the room flag set is shown while
    /// stealthed (`JNZ 0x006A0E94` at 0x006A0E89 skips the stealth test).
    #[test]
    fn get_shown_in_room_shows_a_stealthed_party_member() {
        let mut w = World::default();
        let hero = w.hero();
        w.get_mut(hero).unwrap().state.insert("stealth", 1);
        set_shown_in_room(&mut w, hero, true);
        assert!(shown_in_room(&w, hero));
    }

    /// `CCObject::GetShownInRoom` (0x006951C0) reads +0x23C, which the constructor makes 0 (0x006998B3): a new object, creature
    /// or not, is not shown in its room.
    #[test]
    fn ccobject_get_shown_in_room_0x006951c0_reads_0_for_a_new_object() {
        let mut w = World::default();
        let c = creature(&mut w);
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        assert!(!w.get(c).unwrap().shown_in_room);
        assert!(!w.get(p).unwrap().shown_in_room);
        assert!(!shown_in_room(&w, c));
    }

    /// The getter answers the last value written to +0x23C (`CCCreature::SetShownInRoom` 0x006A0EA0): on reads on, off again
    /// reads off, for any object.
    #[test]
    fn ccobject_get_shown_in_room_0x006951c0_reads_the_last_value_set() {
        let mut w = World::default();
        let c = creature(&mut w);
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        for shown in [true, false, true, false] {
            set_shown_in_room(&mut w, c, shown);
            set_shown_in_room(&mut w, p, shown);
            assert_eq!(shown_in_room(&w, c), shown);
            assert_eq!(w.get(c).unwrap().shown_in_room, shown);
            assert_eq!(w.get(p).unwrap().shown_in_room, shown);
        }
    }

    /// Through `CCCreature::GetShownInRoom` (0x006A0E70) the byte is what the client update made from the room's darkness
    /// (`RefreshIsInParty` 0x006BD4D0): on below `DARK_SEEN_BEFORE`, off at it and above.
    #[test]
    fn ccobject_get_shown_in_room_0x006951c0_reads_what_the_room_made() {
        use crate::world::rooms::{DARK_HIDDEN, DARK_SEEN_BEFORE};
        let mut w = World::default();
        let c = creature(&mut w);
        for (darkness, shown) in [
            (0.0, true),
            (DARK_SEEN_BEFORE, false),
            (0.25, true),
            (DARK_HIDDEN, false),
        ] {
            refresh_shown_in_room(&mut w, c, Some(darkness));
            assert_eq!(w.get(c).unwrap().shown_in_room, shown, "darkness {darkness}");
            assert_eq!(shown_in_room(&w, c), shown, "darkness {darkness}");
        }
    }

    /// `GetName` (0x0066BBA0, command 275): the talk-table text of the strref `SetLocName` gave (`0066bc33`, LocString::GetText).
    #[test]
    fn get_name_0x0066bba0_reads_the_names_strref_text() {
        use crate::scripting::value::Value::{Int as I, Object as O, String as S};
        use crate::scripting::{
            commands::Functions,
            machine::{Machine, Op, Script},
        };
        use crate::test_support::{creature, world};
        use std::sync::Arc;
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let run = |w: &mut crate::world::World, command: u16, count: u8, args: &[crate::scripting::value::Value]| {
            let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
            ops.push(Op::Action { command, args: count });
            ops.push(Op::Retn);
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            let mut f = Functions::new(w);
            f.data = Some(&Talk);
            machine.run(&script, &mut f).unwrap();
            machine.stack().to_vec()
        };
        run(&mut w, SET_LOC_NAME, 2, &[O(c), I(1234)]);
        assert_eq!(run(&mut w, GET_NAME, 1, &[O(c)]), [S(Arc::from("Duncan"))]);
    }

    /// `GetName` of an area (`GETNAME` 0x0066BBA0, 0x0066BC58): the text of the `.are`'s `Name` LocString (+0x158), not the tag; with
    /// no Name the LocString's default, "".
    #[test]
    fn get_name_of_an_area_is_its_are_name_not_its_tag() {
        use crate::scripting::commands::Functions;
        use crate::scripting::machine::Machine;
        use crate::scripting::machine::Op;
        use crate::scripting::machine::Script;
        use crate::scripting::value::Value::{Object as O, String as S};
        use crate::world::area as area_rules;
        use crate::world::state::script_variables::Locals;
        use std::sync::Arc;
        let mut w = World::default();
        let named = area_rules::add_area_object(
            &mut w,
            None,
            "bhm500ar_tower_harrowing",
            "",
            Locals::default(),
            Some(1234),
        );
        let unnamed = area_rules::add_area_object(&mut w, None, "other", "", Locals::default(), None);
        let mut name = |o: u32| {
            let ops = vec![
                Op::Const(O(o)),
                Op::Action {
                    command: GET_NAME,
                    args: 1,
                },
                Op::Retn,
            ];
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            let mut f = Functions::new(&mut w);
            f.data = Some(&Talk);
            machine.run(&script, &mut f).unwrap();
            machine.stack().to_vec()
        };
        assert_eq!(name(named), [S(Arc::from("Duncan"))]);
        assert_eq!(name(unnamed), [S(Arc::from(""))]);
    }

    /// A host with one talk-table string.
    struct Talk;

    impl crate::world::game::Data for Talk {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn ini_value(&self, _: &str, _: &str) -> Option<String> {
            None
        }
        fn string(&self, id: i32) -> Option<String> {
            (id == 1234).then(|| "Duncan".to_string())
        }
    }

    /// `UT_GetNearestObjectByTag` (0x0066DB20, command 360) is GetNearestObjects over the area's x-sorted list (CALL at
    /// 0x0066DC0A): of two matches at one distance the walk meets the upper neighbour first (+1 before -1) and a later equal
    /// goes after the first held, so the one on the greater x wins, not the lower id.
    #[test]
    fn ut_get_nearest_object_by_tag_0x0066db20_breaks_a_tie_by_the_x_sorted_walk() {
        use crate::scripting::value::Value::{Int as I, Object as O, String as S};
        use crate::test_support::world;
        let (mut w, area) = world();
        let hero = w.hero();
        let lower = w.add(ObjectType::Placeable, "t", "t", area, Vec3::new(-3.0, 0.0, 0.0));
        let upper = w.add(ObjectType::Placeable, "t", "t", area, Vec3::new(3.0, 0.0, 0.0));
        assert!(lower < upper);
        let found = crate::test_support::call(
            &mut w,
            hero,
            UT_GET_NEAREST_OBJECT_BY_TAG,
            &[O(hero), S(std::sync::Arc::from("t")), I(0)],
        );
        assert_eq!(found, [O(upper)]);
    }

    /// A creature the party has seen (+0xB80 set), in a world with a party.
    fn seen_creature(w: &mut World) -> u32 {
        let c = creature(w);
        w.get_mut(c).unwrap().creature.seen_by_party = true;
        c
    }

    /// CCCreature::IsWithinCameraRange 0x006A3E80: `CCObject::IsWithinCameraRange` (0x00694DF0) false returns false
    /// (0x006A3E8A, 0x006A3E8C), the party present and its sight set notwithstanding.
    #[test]
    fn is_within_camera_range_0x006a3e80_is_false_outside_the_object_range() {
        let mut w = World::default();
        let c = seen_creature(&mut w);
        assert!(!within_camera_range(&w, c, false));
    }

    /// CCCreature::IsWithinCameraRange 0x006A3E80: `GetParty` (0x006A2CC0) answering 0 returns false (JZ at 0x006A3E99),
    /// whatever the camera and the sight byte say.
    #[test]
    fn is_within_camera_range_0x006a3e80_is_false_with_no_party() {
        let mut w = World::default();
        let c = seen_creature(&mut w);
        let party = w.party();
        w.destroy(party);
        assert!(!within_camera_range(&w, c, true));
    }

    /// CCCreature::IsWithinCameraRange 0x006A3E80: in range with a party, the answer is the byte +0xB80 (0x006A3E9B): clear
    /// gives false.
    #[test]
    fn is_within_camera_range_0x006a3e80_is_false_unseen_by_the_party() {
        let mut w = World::default();
        let c = creature(&mut w);
        assert!(!w.get(c).unwrap().creature.seen_by_party);
        assert!(!within_camera_range(&w, c, true));
    }

    /// CCCreature::IsWithinCameraRange 0x006A3E80: in range, a party present and +0xB80 set: true (SETNZ 0x006A3EA3).
    #[test]
    fn is_within_camera_range_0x006a3e80_is_true_in_range_with_a_party_that_saw_it() {
        let mut w = World::default();
        let c = seen_creature(&mut w);
        assert!(within_camera_range(&w, c, true));
    }

    /// CCCreature::SetVisible 0x006AA890: only a change of the visible byte does anything (the return at the top), and a change stores
    /// the throttle's accumulator for the host (the wake-up -1.0 on a show, `FLD` 0x006AA8B4, 0.0 on a hide, `FLDZ` 0x006AA8AA) in the order made.
    #[test]
    fn set_visible_0x006aa890_files_each_change_for_the_throttle() {
        let mut w = World::default();
        let c = creature(&mut w);
        crate::world::objects::scene::set_visible(&mut w, c, true, 0.0, 0.0);
        w.visible_changed.clear();
        crate::world::objects::scene::set_visible(&mut w, c, true, 0.0, 0.0);
        assert!(w.visible_changed.is_empty(), "as asked already");
        crate::world::objects::scene::set_visible(&mut w, c, false, 0.0, 0.0);
        crate::world::objects::scene::set_visible(&mut w, c, true, 0.0, 0.0);
        assert_eq!(w.visible_changed, [(c, false), (c, true)]);
    }

    /// `CCCreature::RefreshHandItemStealth` 0x006BC420: nothing happens until the client update runs it (the dirty byte +0x7F8 is
    /// all `SetStealthEnabled` sets), and the in-party byte read then picks the branch (0x006BC439): a party creature's hand item
    /// takes the stealth effect at that tick, and the byte is cleared (0x006BC450).
    #[test]
    fn refresh_hand_item_stealth_runs_at_the_update_not_at_the_change() {
        let (mut w, area) = crate::test_support::world();
        let hero = w.hero();
        let item = w.add(
            crate::world::state::object::ObjectType::Item,
            "i",
            "i",
            area,
            Vec3::ZERO,
        );
        w.get_mut(hero).unwrap().equipped.insert(0, item);
        w.get_mut(hero).unwrap().state.insert("follower_state", 1);
        w.get_mut(hero).unwrap().active = true;
        crate::test_support::call(
            &mut w,
            hero,
            SET_STEALTH_ENABLED,
            &[
                crate::scripting::value::Value::Object(hero),
                crate::scripting::value::Value::Int(1),
            ],
        );
        assert!(
            w.get(item).unwrap().effects.is_empty(),
            "the change itself touches no item"
        );
        crate::game::creature_update::refresh_hand_item_stealth(&mut w, hero);
        assert_eq!(w.get(item).unwrap().effects.len(), 1);
        assert!(!w.get(hero).unwrap().creature.timers.stealth_dirty);
    }
}

#[cfg(test)]
mod shown_in_its_room_tests {
    use super::*;
    use crate::world::World;
    use crate::world::rooms::{DARK_HIDDEN, DARK_SEEN_BEFORE, RoomVisibility};

    /// A world with a creature and a placeable in its module.
    fn creature_and_placeable() -> (World, u32, u32) {
        let mut world = World::default();
        let area = world.module();
        let creature = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let placeable = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        (world, creature, placeable)
    }

    /// `CCObject::ApplyShownInRoomFlag` (0x0069A7A0) shows a creature's models by `GetShownInRoom` (vtable +0x138), which the
    /// client update makes from its room's darkness (`RefreshIsInParty` 0x006BD4D0, below 0.7): a creature in a room seen before
    /// (0.7) is not drawn, as one never seen (1.0) is not; one in view is. A placeable goes by its own flag, which its update
    /// sets for a room seen before (`CCPlaceable::AIUpdate` 0x0074D8C0).
    #[test]
    fn a_creature_in_a_room_seen_before_is_not_drawn_and_a_placeable_is() {
        let (mut world, creature, placeable) = creature_and_placeable();
        let rooms = RoomVisibility::default();
        set_shown_in_room(&mut world, placeable, true);
        for (darkness, drawn) in [
            (Some(0.0), true),
            (Some(DARK_SEEN_BEFORE), false),
            (Some(DARK_HIDDEN), false),
        ] {
            refresh_shown_in_room(&mut world, creature, darkness);
            assert_eq!(
                shown_in_its_room(&world, &rooms, creature),
                drawn,
                "darkness {darkness:?}"
            );
            assert!(
                shown_in_its_room(&world, &rooms, placeable),
                "a placeable in a room seen is drawn"
            );
        }
        set_shown_in_room(&mut world, placeable, false);
        assert!(!shown_in_its_room(&world, &rooms, placeable));
    }

    /// `CCCreature::GetShownInRoom` (0x006A0E70), which `ApplyShownInRoomFlag` asks: a stealthed creature outside the party is not
    /// drawn in a room in view; a stealthed party member is.
    #[test]
    fn a_stealthed_creature_outside_the_party_is_not_drawn() {
        let mut world = World::default();
        let hero = world.hero();
        let area = world.get(hero).unwrap().area;
        let other = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
        let rooms = RoomVisibility::default();
        for c in [hero, other] {
            world.get_mut(c).unwrap().state.insert("stealth", 1);
            refresh_shown_in_room(&mut world, c, Some(0.0));
        }
        assert!(shown_in_its_room(&world, &rooms, hero));
        assert!(!shown_in_its_room(&world, &rooms, other));
    }

    /// `ApplyShownInRoomFlag` (0x0069A7A0) gives a creature's effects its `GetShownInRoom`: made from its room's darkness by the
    /// client update (`RefreshIsInParty` 0x006BD4D0, below 0.7), so they stop their births in a room seen before (0.7) or never
    /// seen (1.0) and go on in one in view or fading in. An effect with no creature for its holder emits.
    #[test]
    fn a_creatures_effects_stop_their_births_at_its_rooms_darkness_of_point_seven() {
        /// Fixture: a room fading in, halfway.
        const FADING_IN: f32 = 0.5;
        let (mut world, creature, placeable) = creature_and_placeable();
        for (darkness, emits) in [
            (Some(0.0), true),
            (Some(FADING_IN), true),
            (Some(DARK_SEEN_BEFORE), false),
            (Some(DARK_HIDDEN), false),
            (None, false),
        ] {
            refresh_shown_in_room(&mut world, creature, darkness);
            assert_eq!(holder_emits(&world, Some(creature)), emits, "darkness {darkness:?}");
        }
        set_shown_in_room(&mut world, placeable, true);
        assert!(holder_emits(&world, Some(placeable)));
        assert!(holder_emits(&world, None));
    }

    /// `CCObject::SetShownInRoom` (0x0069B640) applies a changed flag (`ApplyShownInRoomFlag` 0x0069A7A0, CALL at 0x0069B652).
    /// Turned off, the creature's models are not drawn and its effects stop emitting. Turned on again, both come back.
    #[test]
    fn ccobject_set_shown_in_room_0x0069b640_applies_a_change_to_models_and_effects() {
        let (mut world, creature, _) = creature_and_placeable();
        let rooms = RoomVisibility::default();
        for shown in [true, false, true] {
            set_shown_in_room(&mut world, creature, shown);
            assert_eq!(shown_in_its_room(&world, &rooms, creature), shown, "drawn, set {shown}");
            assert_eq!(holder_emits(&world, Some(creature)), shown, "emits, set {shown}");
        }
    }

    /// `CCObject::SetShownInRoom` (0x0069B640): a value equal to the stored one is neither written nor applied (JZ at
    /// 0x0069B64A). The flag, the drawing and the emitting stay as they were, and the caller is told of no change.
    #[test]
    fn ccobject_set_shown_in_room_0x0069b640_the_same_value_changes_nothing() {
        let (mut world, creature, _) = creature_and_placeable();
        let rooms = RoomVisibility::default();
        for shown in [false, true] {
            set_shown_in_room(&mut world, creature, shown);
            assert!(
                !set_shown_in_room(&mut world, creature, shown),
                "again {shown}: no change"
            );
            assert_eq!(world.get(creature).unwrap().shown_in_room, shown);
            assert_eq!(shown_in_its_room(&world, &rooms, creature), shown);
            assert_eq!(holder_emits(&world, Some(creature)), shown);
        }
    }

    /// `CCPlaceable::SetShownInRoom` (0x0074BDC0): the value given is stored in +0x23C (`MOV byte ptr [ECX + 0x23c], AL` at
    /// 0x0074BDC4), on or off, whatever the byte held before.
    #[test]
    fn ccplaceable_set_shown_in_room_0x0074bdc0_stores_the_value_given() {
        let (mut world, _, placeable) = creature_and_placeable();
        for shown in [true, false, false, true, true, false] {
            set_shown_in_room(&mut world, placeable, shown);
            assert_eq!(world.get(placeable).unwrap().shown_in_room, shown, "set {shown}");
        }
    }

    /// `CCPlaceable::SetShownInRoom` (0x0074BDC0): unlike `CCCreature::SetShownInRoom` (0x006A0EA0, the store to +0xD00 at
    /// 0x006A0EC0), a placeable turned on stores no throttle wake-up value, so the caller is told of no wake. A creature
    /// turned on is.
    #[test]
    fn ccplaceable_set_shown_in_room_0x0074bdc0_a_placeable_turned_on_wakes_nothing() {
        let (mut world, creature, placeable) = creature_and_placeable();
        assert!(!set_shown_in_room(&mut world, placeable, true));
        assert!(world.get(placeable).unwrap().shown_in_room);
        assert!(set_shown_in_room(&mut world, creature, true));
    }

    /// `CCPlaceable::SetShownInRoom` (0x0074BDC0) does not compare the old value: it writes and applies again, and the apply
    /// (0x0069A7A0) only sets or clears flags, so the same value twice leaves the byte as one setting does, and no wake is
    /// told either time.
    #[test]
    fn ccplaceable_set_shown_in_room_0x0074bdc0_the_same_value_again_ends_the_same() {
        let (mut world, _, placeable) = creature_and_placeable();
        for shown in [true, false] {
            assert!(!set_shown_in_room(&mut world, placeable, shown));
            assert!(!set_shown_in_room(&mut world, placeable, shown));
            assert_eq!(world.get(placeable).unwrap().shown_in_room, shown, "set {shown} twice");
        }
    }

    /// `CCPlaceable::SetShownInRoom` (0x0074BDC0) applies the flag (CALL 0x0069A7A0 at 0x0074BDCA): a cut's suspension and
    /// release (`SuspendForCutscene` 0x0067C980 with 1, `ResumeAfterCutscene` 0x0067CAD0) turn a placeable on through slot
    /// +0x134, and its effects emit; the placeable is not filed for a throttle's wake.
    #[test]
    fn ccplaceable_set_shown_in_room_0x0074bdc0_a_cut_shows_a_placeable_and_its_effects_emit() {
        let (mut world, _, placeable) = creature_and_placeable();
        let area = world.get(placeable).unwrap().area;
        world.shown_on.clear();
        crate::world::creature::suspend_for_cutscene(&mut world, area, true);
        assert!(world.get(placeable).unwrap().shown_in_room);
        assert!(holder_emits(&world, Some(placeable)));
        assert!(!world.shown_on.contains(&placeable));
        set_shown_in_room(&mut world, placeable, false);
        crate::world::creature::resume_after_cutscene(&mut world, area);
        assert!(world.get(placeable).unwrap().shown_in_room);
        assert!(holder_emits(&world, Some(placeable)));
        assert!(!world.shown_on.contains(&placeable));
    }
}
