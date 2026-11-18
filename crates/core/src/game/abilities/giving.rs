//! An ability given to a creature, and an ability taken from it.
//!
//! Every way a creature comes by an ability goes through [`Functions::add_ability`] (`CCCreatureStats::AddAbility`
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
//! Every way one is taken goes through [`Functions::remove_ability`] (`CCCreatureStats::RemoveAbility` 0x0071EF00):
//! the scripts' RemoveAbility, character creation's clearing of a list, the party's pack losing an item. Nothing for an
//! ability not held. Unless the ability is kept ([`Removal::KeepAbility`]): an item ability tells the script; the passive
//! comes off; the cooldown timer is let go (a running one runs out); the ability leaves its list; the party's tracking is
//! worked out again; the tree's count goes down and the tree is asked removed at 0; the quickbar lets go of it. Then, in
//! every mode, the creature's queued uses of the ability are dropped.

use super::held::AbilityType;
use super::passives::Direction;
use crate::scripting::commands::Functions;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::properties::TreeOrder;
use crate::world::state::object::ObjectType;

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
pub(crate) const ABILITY_ACQUIRED: i32 = 73;

/// The event's first int for an ability given (`AddAbility` passes 1) and one taken (`RemoveAbility` passes -1).
pub(crate) const ACQUIRED: i32 = 1;
pub(crate) const LOST: i32 = -1;

/// guitypes among the rules tables (0x6F), whose `BlendTree` names an ability's animation tree.
const TABLE_GUI_TYPES: i32 = 111;

/// `CCCreatureStats::QueueAbilityAcquiredEvent` (0x0071A450), for an item ability only: EVENT_TYPE_ABILITY_ACQUIRED
/// queued to the creature with no delay (`AIMaster::AddEventDeltaTime` 0x0064ACE0), its creator and target the creature,
/// objects the creature and the item, ints `sign` and the ability.
fn queue_ability_acquired(world: &mut World, creature: u32, ability: i32, item: u32, sign: i32) {
    let mut event = crate::scripting::events::EventData::new(ABILITY_ACQUIRED);
    event.creator = creature;
    event.target = creature;
    event.data.set_objects(vec![creature, item]);
    event.data.set_ints(vec![sign, ability]);
    let at = world.now;
    world.queue_delayed(crate::scripting::events::Queued {
        at,
        event,
        script: None,
    });
}

impl Functions<'_> {
    /// The type an ability is given as: abi_base's ([`AbilityType::of_ability`]); with no tables, an item's ability
    /// where an item gives it.
    fn type_given(&self, ability: i32, item: Option<u32>) -> Option<AbilityType> {
        match (self.game.tables, item) {
            (None, Some(_)) => Some(AbilityType::Item),
            _ => AbilityType::of_ability(self.game.tables, ability),
        }
    }

    /// The animation tree an ability asks for: guitypes' `BlendTree` at abi_base's `GUIType`; a missing cell reads as
    /// row 0 and an empty name, as `CRules::GetInt` and `GetString` leave their outputs (0x0071EBB0..0x0071EBC8).
    fn ability_tree(&self, ability: i32) -> String {
        let Some(data) = self.game.tables else {
            return String::new();
        };
        let row = data
            .m2da_int(crate::TABLE_ABILITIES, "GUIType", ability, "")
            .unwrap_or(0);
        data.m2da_string(TABLE_GUI_TYPES, "BlendTree", row, "")
            .unwrap_or_default()
    }

    /// An ability given to a creature (the module's head; `CCCreatureStats::AddAbility` 0x0071EAC0), `item` the item it
    /// comes from; whether it is new.
    pub fn add_ability(&mut self, creature: u32, ability: i32, item: Option<u32>, how: Acquisition) -> bool {
        if !self
            .game
            .world
            .get(creature)
            .is_some_and(|o| o.kind == ObjectType::Creature)
        {
            return false;
        }
        let Some(kind) = self.type_given(ability, item) else {
            return false; // JZ at 0x0071EB07
        };
        let held = self
            .game
            .world
            .get(creature)
            .is_some_and(|o| o.abilities.of_type(kind).contains(&ability));
        if held && !(kind == AbilityType::Item && item.is_some()) {
            return false; // 0x0071EB1E..0x0071EB34
        }
        if !held {
            if let Some(o) = self.game.world.get_mut(creature) {
                o.abilities.push(kind, ability); // CALL 0x0076B540
            }
            if crate::game::party::membership::in_party(self.game.world, creature) {
                crate::game::combat::perception::refresh_survival(self.game.world, self.game.tables()); // CALL 0x00631F30 at 0x0071EB7F
            }
            self.count_tree_in(creature, ability);
        }
        // The item's tag, empty where the item is not one (0x0071EC16..0x0071EC2C).
        let item_tag = item
            .and_then(|i| self.game.world.get(i).filter(|o| o.kind == ObjectType::Item))
            .map(|o| o.tag.clone());
        if let Some(o) = self.game.world.get_mut(creature) {
            o.abilities
                .cooldowns
                .find_or_create(ability, item_tag.as_deref().unwrap_or("")); // CALL 0x0071D6D0
        }
        if kind == AbilityType::Item && crate::gui::quickbar::has_party_data(self.game.world, creature) {
            let source = item.zip(item_tag.as_deref());
            crate::game::party::item_abilities::add_or_update_instance(self.game.world, creature, ability, source); // 0x0071EC68
        }
        if !held && how == Acquisition::Live {
            let style = self
                .game
                .world
                .get(creature)
                .map(|o| o.abilities.weapon_style())
                .unwrap_or_default();
            self.apply_passive(creature, ability, style, Direction::On); // CALL 0x0071B600 at 0x0071EC8C
            if kind == AbilityType::Item {
                queue_ability_acquired(
                    self.game.world,
                    creature,
                    ability,
                    item.unwrap_or(OBJECT_INVALID),
                    ACQUIRED,
                );
            }
        }
        !held
    }

    /// An ability's tree counted for one more holder, and asked applied for the first (0x0071EBCF..0x0071EC0A).
    fn count_tree_in(&mut self, creature: u32, ability: i32) {
        let name = self.ability_tree(ability);
        let Some(o) = self.game.world.get_mut(creature) else {
            return;
        };
        let count = o.abilities.trees.entry(name.clone()).or_insert(0);
        *count += 1;
        if *count == 1 {
            o.creature.tree_orders.push(TreeOrder::Apply { kind: 0, name });
        }
    }

    /// An ability's tree counted for one holder fewer, and asked removed with the last (0x0071EFE4..0x0071F05D).
    fn count_tree_out(&mut self, creature: u32, ability: i32) {
        let name = self.ability_tree(ability);
        let Some(o) = self.game.world.get_mut(creature) else {
            return;
        };
        let Some(count) = o.abilities.trees.get_mut(&name) else {
            return;
        };
        *count -= 1;
        if *count == 0 {
            o.abilities.trees.remove(&name);
            o.creature.tree_orders.push(TreeOrder::Apply { kind: 2, name });
        }
    }

    /// An ability of type `kind` taken from a creature, `tag` the item tag it was given under (empty for none), in the
    /// mode `how` (the module's head; `CCCreatureStats::RemoveAbility` 0x0071EF00).
    pub(crate) fn remove_ability(&mut self, creature: u32, ability: i32, kind: AbilityType, tag: &str, how: Removal) {
        if !self
            .game
            .world
            .get(creature)
            .is_some_and(|o| o.abilities.of_type(kind).contains(&ability))
        {
            return;
        }
        if how != Removal::KeepAbility {
            if kind == AbilityType::Item {
                queue_ability_acquired(self.game.world, creature, ability, OBJECT_INVALID, LOST); // 0x0071EF73
            }
            let style = self
                .game
                .world
                .get(creature)
                .map(|o| o.abilities.weapon_style())
                .unwrap_or_default();
            self.apply_passive(creature, ability, style, Direction::Off); // 0x0071EF84
            if let Some(o) = self.game.world.get_mut(creature) {
                o.abilities.cooldowns.forget(ability, tag); // 0x0071EFB7
                o.abilities.erase(kind, ability); // 0x0071EFD5
            }
            if crate::game::party::membership::in_party(self.game.world, creature) {
                crate::game::combat::perception::refresh_survival(self.game.world, self.game.tables()); // 0x0071F002
            }
            self.count_tree_out(creature, ability);
        }
        // The interface: a talent's, spell's or skill's quickslots emptied (`RemoveQuickslotsFor` for mode 1,
        // `CreatureAbilities::RemoveAbility` 0x0062CF60 otherwise); an item ability's instance let go.
        match (kind, how) {
            (AbilityType::Item, Removal::CharGenClear) => {}
            (AbilityType::Item, _) => {
                crate::game::party::item_abilities::remove_instance(self.game.world, creature, ability, tag)
            }
            _ => crate::gui::quickbar::remove_quickslots_for(self.game.world, creature, ability, None),
        }
        self.game.world.remove_queued_ability_commands(creature, ability); // CALL 0x0071E0D0
    }
}
