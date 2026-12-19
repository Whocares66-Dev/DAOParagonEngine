//! Script functions of an object's own state (dev/plan.md, workstream 3): its group and team,
//! combat state, rank, plot flag, AI level, weapon set, interactivity, its template's gender,
//! race and packages; distances, group hostility, roaming, `RandomFloat`. Each value is the
//! template's where it has one (the host sets them), else as scripts set it, else its default.
//!
//! `CCCreature` methods whose rule the core keeps in another module (each checked against its function, 2026-11):
//! `ConsumeAmmunition` 0x006A6740 is `shot_fired` (items/equipment.rs); `GetWeaponCombatRating` 0x006A8680,
//! `GetWeaponBaseDamage` 0x006A86F0 and `GetHandWeaponArmourPenetration` 0x006A87E0 are `weapon_column` (the same
//! file), `GetHandItems` 0x006A2B40 its `hands`; `FindItemByTag` 0x006A2E60, `CountItemsByTag` 0x006A2EA0 and
//! `TakeItemsByTag` 0x006B3410 are the arms 675, 380 and 379 (scripting/commands/items/inventory.rs);
//! `ForScript_EndHeartbeat` 0x0069F460 is the arm 343 (party.rs); `GetHealth` 0x006AB4B0 is
//! [`crate::world::World::health_of`] and `SetCurrentHealth` 0x006A7DD0 `World::set_property` of the current health
//! (the spawn-dead creature's death, effects/death.rs); `AddAbility` 0x006A8A70 and `RemoveAbility` 0x006A8A40, the
//! party's per-member item-ability instances, are party/item_abilities.rs (called from 0x0062FB25, 0x0062FC4F,
//! 0x0062FCAC); `ForScript_GetClassRank` 0x006B1560 and `ForScript_SetClassRank` 0x006B6120 are the arms 623 and 325
//! below.

use crate::game::combat;
use crate::math::Vec3;
use crate::scripting::value::Value;
use crate::world::World;
use crate::world::area_index;
use crate::world::creature::nearest::Nearest;
use crate::world::game::Data;

pub mod appearance;
pub mod char_type;
#[cfg(test)]
mod contract_tests;
pub mod drawn_weapons;
pub mod effect_queries;
pub mod gore;
pub mod group_hostility;
pub mod immortal;
pub mod item_events;
pub mod life;
pub mod minimap;
pub mod minimized_headers;
pub mod model_loaded;
pub mod module_history;
pub mod nearest;
pub mod pickable;
pub mod portrait;
pub mod records;
pub mod restore_state;
pub mod room_visibility;
pub mod selection_ring;
pub mod set_sound_set;
pub mod setters;
#[cfg(test)]
pub(crate) mod tests_support;

/// An ability record's GUIType (+0x1B8) that raises no alert: `AddUberAbilityAlert` skips 0xC (`CMP EAX, 0xC` at
/// 0x0062921A).
const GUI_TYPE_HIDDEN: i32 = 12;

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
/// - the tag, compared without case (`ECString::EqualsNoCase` in the filter 0x0067FEC0, whose body 0x004C0350 lowers
///   A-Z);
/// - the group, unless -1;
/// - hostile to the source by IsObjectHostile's rule (0x0064B900, both creatures), when asked;
/// - living, when asked: the health slot (+0x120) above 0, so an item (-1) never is;
/// - perceived, when asked: in the source creature's perceived set (+0xC18), membership alone
///   (sight and stealth decide what goes in the set, perception.rs). A source that is not a
///   creature dereferences null in the exe; here it perceives nothing.
///
/// The source itself only with `include_self`. Equal distances keep the exe's scan order, the
/// area's list sorted by x walked outward from the source (0x006849C0, as `World::objects_by_x` holds it).
pub(crate) fn get_nearest_objects(
    world: &World,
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
    use crate::world::state::{
        activity::Activity,
        object::{Object, ObjectType, place::Place},
        standing::Standing,
    };
    let perception = perceived.then(|| world.creature(from)).flatten().map(|c| &c.perception);
    if perceived && perception.is_none() {
        return Vec::new();
    }
    let ecs = world.ecs();
    let objects = ecs.resource::<crate::world::state::object_table::Objects>();
    let has_tag = !what.tag.is_empty();
    let hostility = if what.hostile {
        let Some(source) = world.get(from).zip(world.standing(from)) else {
            return Vec::new();
        };
        Some((world.group_hostility(), source))
    } else {
        None
    };
    let position = |id| {
        let entity = ecs.get_entity(objects.entity(id)?).ok()?;
        let o = entity.get::<Object>()?;
        let passes = (kind == -1 || o.kind.bit() & kind != 0)
            && (!has_tag || o.tag.eq_ignore_ascii_case(what.tag))
            && perception.is_none_or(|p| p.perceives(o.id))
            && (has_tag || entity.get::<Activity>().is_some_and(Activity::is_active))
            && (what.group == -1
                || entity
                    .get::<Standing>()
                    .is_some_and(|s| s.allegiance.group == what.group))
            && (!living
                || match o.kind {
                    ObjectType::Creature => crate::world::properties::health_from_properties(entity.get()) > 0,
                    ObjectType::Placeable => entity
                        .get::<crate::world::objects::placeable::Placeable>()
                        .is_some_and(|h| h.durability.health > 0),
                    ObjectType::Waypoint => true,
                    _ => false,
                })
            && hostility.is_none_or(|(groups, source)| {
                entity
                    .get::<Standing>()
                    .is_some_and(|s| combat::hostile_to_components(groups, (o, s), source))
            });
        if !passes {
            return None;
        }
        Some(entity.get::<Place>()?.position)
    };
    // Skip distance ordering for a single tag match. The module index can cheaply tell us
    // to expect repeats. Its keys are case sensitive and truncated to 64 UTF-16 units,
    // so only live matches in the area can decide the result.
    if has_tag && world.by_tag(what.tag, 1).is_none() {
        let Some(list) = world.area_lists(area) else {
            return Vec::new();
        };
        if !list.statics().contains(&from) && !list.mobiles().contains(&from) {
            return Vec::new();
        }
        let mut matching = list
            .statics()
            .iter()
            .chain(list.mobiles())
            .copied()
            .filter(|&id| (include_self || id != from) && position(id).is_some());
        let Some(first) = matching.next() else {
            return Vec::new();
        };
        if matching.next().is_none() {
            return vec![Value::Object(first)];
        }
    }
    // GetNearestObjects (0x006849C0): the area's list sorted by x, the source found in it (0x00684AEE and 0x00684B02:
    // none, no result), the source first at distance 0 with include_self when it passes the filter, then the list
    // walked outward from the source's index. Only objects passing the filter can stop the walk.
    let sorted = world.objects_by_x(area);
    let Some(start) = sorted.iter().position(|&id| id == from) else {
        return Vec::new();
    };
    let wanted = count.max(1) as usize; // 0x00671510 clamps the count to at least 1 before the call
    let mut found: Vec<(f32, u32)> = Vec::with_capacity(wanted.min(sorted.len()));
    if include_self && position(from).is_some() {
        found.push((0.0, from));
    }
    // The walk from the source's index (0x00684D71-0x00684DA3, one code with 0x00684DD0's: `area_index::walk_nearest`),
    // the ends of the list at 0x00684B8F and 0x00684BB7, the stop test at 0x00684CAD, the insertion at 0x00684D2F.
    let found = area_index::walk_nearest(&sorted, start, at, wanted, found, position);
    found.into_iter().map(|(_, id)| Value::Object(id)).collect()
}

/// The banner of an ability given (`Notifications::AddUberAbilityAlert` 0x006291C0): only when the ability's GUI record
/// (`GuiAbilityRecords::Find` 0x0062C730: here an abi_base row) exists and its GUIType (+0x1B8) is not 12; the record's
/// name (+0x1C8, `NameStrRef`, hash 0x3273F70D, read at 0x0062CA5B) and icon (+0xD0, `Icon`) go with it. The record is
/// an abi_base row: `GuiAbilityRecords::Find` (0x0062C730) reads each field of it from table 1 by column hash (GUIType
/// 0xDE32796D into +0x1B8 at 0x0062C97D).
pub(crate) fn alert_ability_given(world: &mut World, tables: &dyn Data, creature: u32, ability: i32, kind: i32) {
    use crate::tables::abi_base;
    let Some(ability_type) = abi_base::ability_type(tables, ability) else {
        return;
    };
    if abi_base::gui_type(tables, ability).unwrap_or(0) == GUI_TYPE_HIDDEN {
        return;
    }
    let name = abi_base::name_str_ref(tables, ability);
    let icon = abi_base::icon(tables, ability);
    world.tell(crate::gui::AlertRequest::UberAbility {
        creature,
        ability,
        kind,
        name,
        icon,
        ability_type,
    });
}
