//! An ability given to a creature, and an ability taken from it.
//!
//! Every way a creature comes by an ability goes through [`add_ability`] (`CCCreatureStats::AddAbility`
//! 0x0071EAC0): the scripts' AddAbility, a template's lists, a save's lists, an item's ability the party's pack gives,
//! the hero's item abilities given to a joiner. In order:
//! 1. the type is abi_base's, whatever the caller says; an ability of no type is not given;
//! 2. an ability already held changes nothing, except an item ability given with an item, which goes on to step 5;
//! 3. a new ability is appended to its type's list, and the party's tracking is worked out again for a party member;
//! 4. its animation tree is asked applied when no held ability asked for it yet, and counted;
//! 5. its cooldown timer for the item's tag (or none) is made, or held again with its time left;
//! 6. for an item ability, the interface's instance is made or given the item;
//! 7. a new ability, unless the creature is being read from a save: its passive goes on for the weapon style, and an
//!    item ability tells the creature's script (EVENT_TYPE_ABILITY_ACQUIRED, queued).
//!
//! Every way one is taken goes through [`remove_ability`] (`CCCreatureStats::RemoveAbility` 0x0071EF00):
//! the scripts' RemoveAbility, character creation's clearing of a list, the party's pack losing an item. Nothing for an
//! ability not held. Unless the ability is kept ([`Removal::KeepAbility`]): an item ability tells the script; the
//! passive comes off; the cooldown timer is let go (a running one runs out); the ability leaves its list; the party's
//! tracking is worked out again; the tree's count goes down and the tree is asked removed at 0; the quickbar lets go of
//! it. Then, in every mode, the creature's queued uses of the ability are dropped.

use super::held::AbilityType;
use super::passives::Direction;
use crate::game::Game;
use crate::game::abilities::passives;
use crate::game::combat::perception;
use crate::game::party::item_abilities;
use crate::game::party::membership;
use crate::gui::quickbar;
use crate::scripting::value::OBJECT_INVALID;
use crate::tables::{abi_base, guitypes};
use crate::world::World;
use crate::world::game::Data;
use crate::world::properties::TreeOrder;
use crate::world::state::object::ObjectType;
use std::collections::btree_map::Entry;

/// Whether the creature is being read from a save (creature +0xC58, set by `CCCreature::Load` 0x006ABDC0 across the
/// template's lists and the save's): an ability given then adds no passive and tells no script.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Acquisition {
    Live,
    FromSave,
}

/// How an ability is taken (`RemoveAbility`'s mode).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Removal {
    /// Mode 1, character creation's clearing of a list (`CharGen_ClearAbilityList` 0x0071F160): the ability goes.
    CharGenClear,
    /// Mode 2, the party's when another item still gives the ability (`CCCreature::RemoveAbility` 0x006A8A40): the
    /// ability stays held; only the interface's instance for the tag and the queued uses go.
    KeepAbility,
    /// Mode 3, the scripts' RemoveAbility and the party's last item of an ability gone: the ability goes.
    Whole,
}

/// script.ldf's `EVENT_TYPE_ABILITY_ACQUIRED`.
#[cfg(test)]
pub(crate) const ABILITY_ACQUIRED: i32 = crate::scripting::event_types::ability_acquired::KIND;

/// The event's first int for an ability given (`AddAbility` passes 1) and one taken (`RemoveAbility` passes -1).
pub(crate) const ACQUIRED: i32 = 1;
pub(crate) const LOST: i32 = -1;

/// `CCCreatureStats::QueueAbilityAcquiredEvent` (0x0071A450), for an item ability only: EVENT_TYPE_ABILITY_ACQUIRED
/// queued to the creature with no delay (`AIMaster::AddEventDeltaTime` 0x0064ACE0), its creator the
/// creature, no target, objects the creature and the item, ints `sign` and the ability.
fn queue_ability_acquired(world: &mut World, creature: u32, ability: i32, item: u32, sign: i32) {
    let event = crate::scripting::event_types::ability_acquired::item_ability(creature, sign, ability, item);
    world.add_event_now(creature, event);
}

/// The weapon style `creature`'s passives stand put on for (no style for an object with no abilities).
fn held_style(world: &World, creature: u32) -> passives::WeaponStyle {
    world
        .abilities(creature)
        .map_or_default(crate::game::abilities::held::Abilities::weapon_style)
}

/// The animation tree an ability asks for: guitypes' `BlendTree` at abi_base's `GUIType` (0x0071EBB0..0x0071EBC8).
fn ability_tree(tables: &dyn Data, ability: i32) -> String {
    guitypes::blend_tree(tables, abi_base::gui_type(tables, ability).unwrap_or(0))
}

/// An ability given to a creature (the module's head; `CCCreatureStats::AddAbility` 0x0071EAC0), `item` the item it
/// comes from; whether it is new.
pub fn add_ability(game: &mut Game<'_>, creature: u32, ability: i32, item: Option<u32>, how: Acquisition) -> bool {
    if !crate::game::combat::is_creature(game.world, creature) {
        return false;
    }
    let Some(kind) = AbilityType::of_ability(game.tables, ability) else {
        return false; // JZ at 0x0071EB07
    };
    let held = game
        .world
        .abilities(creature)
        .is_some_and(|o| o.of_type(kind).contains(&ability));
    if held && !(kind == AbilityType::Item && item.is_some()) {
        return false; // 0x0071EB1E..0x0071EB34
    }
    if !held {
        if let Some(o) = game.world.abilities_mut(creature) {
            o.push(kind, ability); // CALL 0x0076B540
        }
        if membership::in_party(game.world, creature) {
            perception::refresh_survival(game.world, game.tables); // CALL 0x00631F30 at 0x0071EB7F
        }
        let tables = game.tables;
        count_tree_in(game.world, creature, tables, ability);
    }
    // The item's tag, empty where the item is not one (0x0071EC16..0x0071EC2C).
    let item_tag = item
        .and_then(|i| game.world.get(i).filter(|o| o.kind == ObjectType::Item))
        .map(|o| o.tag.clone());
    if let Some(o) = game.world.abilities_mut(creature) {
        o.cooldowns.find_or_create(ability, item_tag.as_deref().unwrap_or("")); // CALL 0x0071D6D0
    }
    if kind == AbilityType::Item && quickbar::has_party_data(game.world, creature) {
        let source = item.zip(item_tag.as_deref());
        item_abilities::add_or_update_instance(game.world, creature, ability, source); // 0x0071EC68
    }
    if !held && how == Acquisition::Live {
        let style = held_style(game.world, creature);
        passives::apply_passive(game, creature, ability, style, Direction::On); // CALL 0x0071B600 at 0x0071EC8C
        if kind == AbilityType::Item {
            queue_ability_acquired(game.world, creature, ability, item.unwrap_or(OBJECT_INVALID), ACQUIRED);
        }
    }
    !held
}

/// An ability's tree counted for one more holder among `creature`'s abilities, and asked of the creature applied for
/// the first (0x0071EBCF..0x0071EC0A).
fn count_tree_in(world: &mut World, creature: u32, tables: &dyn Data, ability: i32) {
    let name = ability_tree(tables, ability);
    let Some(abilities) = world.abilities_mut(creature) else {
        return;
    };
    let name = match abilities.trees.entry(name) {
        Entry::Occupied(mut entry) => {
            *entry.get_mut() += 1;
            if *entry.get() != 1 {
                return;
            }
            entry.key().clone()
        }
        Entry::Vacant(entry) => {
            let name = entry.key().clone();
            entry.insert(1);
            name
        }
    };
    crate::animation::body_trees::apply_tree_order(world, tables, creature, TreeOrder::Apply { kind: 0, name });
}

/// An ability's tree counted for one holder fewer among `creature`'s abilities, and asked of the creature removed with
/// the last (0x0071EFE4..0x0071F05D).
fn count_tree_out(world: &mut World, creature: u32, tables: &dyn Data, ability: i32) {
    let name = ability_tree(tables, ability);
    let Some(abilities) = world.abilities_mut(creature) else {
        return;
    };
    let Entry::Occupied(mut tree) = abilities.trees.entry(name) else {
        return;
    };
    *tree.get_mut() -= 1;
    if *tree.get() != 0 {
        return;
    }
    let (name, _) = tree.remove_entry();
    crate::animation::body_trees::apply_tree_order(world, tables, creature, TreeOrder::Apply { kind: 2, name });
}

/// Removes an ability from `creature` using the full rules removal pipeline (`Removal::Whole`).
pub fn remove_creature_ability(game: &mut Game<'_>, creature: u32, ability: i32) {
    if !crate::game::combat::is_creature(game.world, creature) {
        return;
    }
    let Some(kind) = AbilityType::of_ability(game.tables, ability) else {
        return;
    };
    remove_ability(game, creature, ability, kind, "", Removal::Whole);
}

/// An ability of type `kind` taken from a creature, `tag` the item tag it was given under (empty for none), in the
/// mode `how` (the module's head; `CCCreatureStats::RemoveAbility` 0x0071EF00).
pub(crate) fn remove_ability(
    game: &mut Game<'_>,
    creature: u32,
    ability: i32,
    kind: AbilityType,
    tag: &str,
    how: Removal,
) {
    if !game
        .world
        .abilities(creature)
        .is_some_and(|o| o.of_type(kind).contains(&ability))
    {
        return;
    }
    if how != Removal::KeepAbility {
        if kind == AbilityType::Item {
            queue_ability_acquired(game.world, creature, ability, OBJECT_INVALID, LOST); // 0x0071EF73
        }
        let style = held_style(game.world, creature);
        passives::apply_passive(game, creature, ability, style, Direction::Off); // 0x0071EF84
        if let Some(o) = game.world.abilities_mut(creature) {
            o.cooldowns.forget(ability, tag); // 0x0071EFB7
            o.erase(kind, ability); // 0x0071EFD5
        }
        if membership::in_party(game.world, creature) {
            perception::refresh_survival(game.world, game.tables); // 0x0071F002
        }
        let tables = game.tables;
        count_tree_out(game.world, creature, tables, ability);
    }
    // The interface: a talent's, spell's or skill's quickslots emptied (`RemoveQuickslotsFor` for mode 1,
    // `CreatureAbilities::RemoveAbility` 0x0062CF60 otherwise); an item ability's instance let go.
    match (kind, how) {
        (AbilityType::Item, Removal::CharGenClear) => {}
        (AbilityType::Item, _) => item_abilities::remove_instance(game.world, creature, ability, tag),
        _ => quickbar::remove_quickslots_for(game.world, creature, ability, None),
    }
    game.world.remove_queued_ability_commands(creature, ability); // CALL 0x0071E0D0
}
