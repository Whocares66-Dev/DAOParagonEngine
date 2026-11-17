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
use crate::world::creature::drawn_weapons::DRAWN_MAIN;
use crate::world::creature::nearest::Nearest;
use crate::world::creature::nearest::area_by_x;
use crate::world::state::object::ObjectType;

pub mod appearance;
pub mod char_type;
pub mod drawn_weapons;
pub mod effect_queries;
pub mod group_hostility;
pub mod immortal;
pub mod item_events;
pub mod minimap;
pub mod model_loaded;
pub mod nearest;
pub mod pickable;
pub mod restore_state;
pub mod room_visibility;
pub mod set_sound_set;
pub mod setters;
#[cfg(test)]
pub(crate) mod tests_support;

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
pub(crate) const CREATURE_ONLY: &[u16] = &[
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
pub(crate) const CREATURE_BY_ID_ONLY: &[u16] = &[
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
pub(crate) const OBJECT_ONLY: &[u16] = &[
    SET_REACTION_OVERRIDE,
    SET_OBJECT_ALWAYS_VISIBLE,
    IS_PLOT,
    SET_PLOT,
    IS_IMMORTAL,
    ENGINE_SET_IMMORTAL,
];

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
    pub(crate) fn alert_ability_given(&mut self, creature: u32, ability: i32, kind: i32) {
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
    pub(crate) fn creature_function(&mut self, m: &mut Machine, command: u16, args: u8) -> Result<(), String> {
        if matches!(command, GET_CREATURE_GENDER | GET_CREATURE_RACIAL_TYPE) {
            return self.get_creature_gender(m, command);
        }
        if command == GET_BACKGROUND_DEFAULTS_INDEX {
            return self.get_background_defaults_index(m);
        }
        if command == IS_IMMORTAL {
            return self.is_immortal(m);
        }
        if command == ENGINE_SET_IMMORTAL {
            return self.engine_set_immortal(m);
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
        if command == GET_WEAPONS_UNSHEATHED_STATUS {
            return self.get_weapons_unsheathed_status(m, args);
        }
        if command == GET_AI_LEVEL {
            return self.get_ai_level(m);
        }
        if command == SET_AI_LEVEL {
            return self.set_ai_level(m);
        }
        if let Some(&(_, _, key, default)) = STATES.iter().find(|s| s.0 == command) {
            return self.get_object_state(m, command, args, key, default);
        }
        if command == SET_GROUP_ID {
            return self.set_group_id(m);
        }
        if command == SET_OBJECT_INTERACTIVE {
            return self.set_object_interactive_command(m, args);
        }
        if let Some(&(_, _, key, _)) = STATES.iter().find(|s| s.1 == command) {
            return self.set_object_state(m, command, args, key);
        }
        match command {
            IS_CONTROLLED => self.is_controlled(m),
            GET_DISTANCE_BETWEEN => self.get_distance_between(m),
            GET_GROUP_HOSTILITY => self.get_group_hostility(m),
            SET_GROUP_HOSTILITY => self.set_group_hostility(m),
            HAS_ABILITY => self.has_ability(m, args),
            ENGINE_SET_MODAL_ABILITY_GUI => self.engine_set_modal_ability_gui(m),
            IS_MODAL_ABILITY_ACTIVE => self.is_modal_ability_active(m),
            ADD_ABILITY => self.add_ability(m, args),
            REMOVE_ABILITY => self.remove_ability(m, args),
            GET_ITEM_IN_EQUIP_SLOT => self.get_item_in_equip_slot(m, args),
            GET_NEAREST_OBJECT
            | GET_NEAREST_OBJECT_BY_TAG
            | GET_NEAREST_OBJECT_BY_GROUP
            | GET_NEAREST_OBJECT_BY_HOSTILITY => self.get_nearest_object(m, command, args),
            GET_NEAREST_OBJECT_TO_LOCATION => self.get_nearest_object_to_location(m),
            RESET_REACTION => self.reset_reaction(m),
            SET_CLASS_RANK => self.set_class_rank(m),
            GET_CLASS_RANK => self.get_class_rank(m),
            RANDOM_FLOAT => self.random_float(m),
            SET_ROAM_RADIUS => self.set_roam_radius(m),
            SET_ROAM_LOCATION => self.set_roam_location(m),
            GET_ROAM_LOCATION => self.get_roam_location(m),
            _ => unreachable!("handles() lists only these"),
        }
    }
}

/// The arguments the object-state functions take (script.ldf).
pub(crate) fn handles(command: u16) -> bool {
    // 0 is STATES' "none" (and PrintInteger, which is not here).
    if command == PRINT_INTEGER {
        return false;
    }
    if STATES.iter().any(|s| s.0 == command) {
        return true;
    }
    if STATES.iter().any(|s| s.1 == command) {
        return true;
    }
    match command {
        IS_CONTROLLED | GET_ROAM_LOCATION => true, // IsControlled, GetRoamLocation
        GET_DISTANCE_BETWEEN | GET_GROUP_HOSTILITY => true, // GetDistanceBetween, GetGroupHostility
        HAS_ABILITY => true,                       // HasAbility
        ADD_ABILITY => true,                       // AddAbility
        ENGINE_SET_MODAL_ABILITY_GUI => true,      // Engine_SetModalAbilityGUI
        IS_MODAL_ABILITY_ACTIVE => true,           // IsModalAbilityActive
        GET_NEAREST_OBJECT => true,                // GetNearestObject
        GET_NEAREST_OBJECT_TO_LOCATION => true,    // GetNearestObjectToLocation
        GET_NEAREST_OBJECT_BY_TAG | GET_NEAREST_OBJECT_BY_GROUP | GET_NEAREST_OBJECT_BY_HOSTILITY => true, // GetNearestObjectByTag, ByGroup, ByHostility
        REMOVE_ABILITY => true,
        SET_ROAM_RADIUS | SET_ROAM_LOCATION => true, // SetRoamRadius, SetRoamLocation
        SET_GROUP_HOSTILITY => true,                 // SetGroupHostility
        GET_ITEM_IN_EQUIP_SLOT => true,              // GetItemInEquipSlot
        RANDOM_FLOAT => true,                        // RandomFloat
        RESET_REACTION => true,                      // ResetReaction
        GET_CLASS_RANK => true,                      // GetClassRank
        SET_CLASS_RANK => true,                      // SetClassRank
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use crate::game::combat::tests::call;
    use crate::math::Vec3;
    use crate::scripting::commands::names::{
        SET_CAN_CHANGE_EQUIPMENT, SET_CREATURE_CAN_BE_TRACKED, SET_CREATURE_IS_STATUE, SET_CREATURE_RACIAL_TYPE,
        SET_CREATURE_RANK, SET_OBJECT_ALWAYS_VISIBLE, SET_PLOT, SET_REACTION_OVERRIDE, SET_TEAM_ID,
    };
    use crate::scripting::value::Value;
    use crate::scripting::value::Value::{Int as I, Object as O};
    use crate::world::World;
    use crate::world::creature::tests_support::GROUP_HOSTILE;
    use crate::world::creature::tests_support::GROUP_PC;
    use crate::world::creature::tests_support::current;
    use crate::world::creature::tests_support::held_item;
    use crate::world::creature::tests_support::set_group_hostility;
    use crate::world::creature::tests_support::show_as_ally_on_map;

    use crate::scripting::commands::world::creature_tests_support::tests::{
        GROUP_FRIENDLY, creature_elsewhere, get_roam_location, group_hostility, hostility_fixture, pending_of, place,
        regenerating_creature, roaming_world, team, team_world,
    };
    use crate::world::creature::tests_support::told_of_add;
    use crate::world::state::object::ObjectType;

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

    /// One regeneration pass of 3.1 s, past the 3 s period out of combat, so one step runs.
    fn regenerate_step(w: &mut World) {
        crate::world::properties::regenerate(&mut crate::scripting::commands::Functions::new(w), 3.1);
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
                &crate::world::creature::nearest::Nearest::any(),
            )
        };
        assert_eq!(ask(area).len(), 1, "the neighbour, in the source's own area");
        assert!(ask(elsewhere).is_empty());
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
}

#[cfg(test)]
mod hands {
    use crate::game::combat::tests::call;
    use crate::scripting::value::Value::{Int as I, Object as O};
    use crate::world::creature::tests_support::made;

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

    /// `CCCombatData::CCCombatData` (0x007C37A0): the template WeaponsDrawn byte +0xA is 0 (0x007C3808), so out of combat
    /// a new creature's movement mode (`GetMovementMode` 0x00745250) is 2, sheathe.
    #[test]
    fn combat_data_0x007c37a0_starts_with_the_template_sheathed() {
        let (w, c) = made();
        assert_eq!(crate::ai::drive::creature_movement_mode(&w, c), 2);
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
}

/// Contracts of a creature's client update, through core's public API (DAOLib dev/EFFECTS.md, COMBAT.md; the exe's address in each
/// name). A refactor that breaks one changes what scripts read or what is drawn.
#[cfg(test)]
mod creature_tests {
    use crate::math::Vec3;
    use crate::scripting::commands::names::{GET_NAME, SET_LOC_NAME, SET_STEALTH_ENABLED};
    use crate::world::World;
    use crate::world::creature::tests_support::creature;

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
