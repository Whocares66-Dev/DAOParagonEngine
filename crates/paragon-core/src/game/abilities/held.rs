//! The abilities a creature holds.
//!
//! The creature's stats keep one list of abilities per type: talents, spells, skills and the abilities its items give
//! (stats +0x150, +0x160, +0x170, +0x180; `GetAbilityVector` 0x007199D0). Each list is in the order its abilities were
//! given: a new one is appended (`ECDynArray::FindOrAppend` 0x0076B540) and a taken one erased with the others keeping
//! their places (`Core::VectorRemoveValue` 0x004E9640). An ability is filed under the type abi_base gives it, never the
//! type a caller names (`AddAbility` 0x0071EAC0 asks `GetAbilityType(ability, 0)`), so an ability is in at most one
//! list, once.
//!
//! Beside the lists the stats keep what follows from them, which this type holds with them: the timers of the
//! abilities' cooldowns ([`super::cooldowns`]), the weapon style the passives were last put on for
//! ([`super::passives`]), and how many held abilities ask for each animation tree (stats +0x108, [`super::giving`]).
//! Only the area's own flows write any of it; everyone else reads.

use super::cooldowns::Cooldowns;
use super::passives::WeaponStyle;
use crate::tables::abi_base;
use crate::world::World;
use crate::world::game::Data;
use std::collections::BTreeMap;
use std::sync::Arc;

/// The numbers a script and the interface see for the types (script.ldf's `ABILITY_TYPE_TALENT`, `_SPELL`, `_SKILL`,
/// `_ITEM`).
pub(crate) const TALENT: i32 = 1;
pub(crate) const SPELL: i32 = 2;
pub(crate) const SKILL: i32 = 3;
pub const ITEM: i32 = 4;

/// The type of an ability, abi_base's `AbilityType` (script.ldf's `ABILITY_TYPE_*`): the list the stats keep it in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AbilityType {
    /// 1: a warrior's or a rogue's ability, and the specialisations.
    Talent,
    /// 2: a mage's.
    Spell,
    /// 3: a skill (Coercion, Herbalism, Combat Training...).
    Skill,
    /// 4: an ability an item gives while the party carries it (a potion, a poultice, a grenade).
    Item,
}

impl AbilityType {
    /// The four lists in the order the stats walk them (`ReapplyPassivesForCondition` 0x0071B970, `SaveToStruct`
    /// 0x0071BA40).
    pub const ALL: [Self; 4] = [Self::Talent, Self::Spell, Self::Skill, Self::Item];
    /// The three a save writes and the tactics list, in that order: every type but the items'.
    pub(crate) const NOT_ITEMS: [Self; 3] = [Self::Talent, Self::Spell, Self::Skill];

    /// The list a type number picks (`GetAbilityVector` 0x007199D0): 1 to 4 their own, any other number the talents'.
    /// Type 0 is no type: `AddAbility` gives nothing for it (0x0071EB07), and `None` says so.
    pub(crate) fn of_number(number: i32) -> Option<Self> {
        match number {
            0 => None,
            SPELL => Some(Self::Spell),
            SKILL => Some(Self::Skill),
            ITEM => Some(Self::Item),
            _ => Some(Self::Talent),
        }
    }

    /// The number a script sees (`ABILITY_TYPE_*`).
    pub fn number(self) -> i32 {
        match self {
            Self::Talent => TALENT,
            Self::Spell => SPELL,
            Self::Skill => SKILL,
            Self::Item => ITEM,
        }
    }

    /// The type abi_base gives an ability (`ScriptBackend::GetAbilityType(ability, 0)` 0x00719990: the `AbilityType`
    /// column, [`abi_base::ability_type`], 0 where absent at 0x007199BC); none for a type that is none of the four.
    pub(crate) fn of_ability(tables: &dyn Data, ability: i32) -> Option<Self> {
        Self::of_number(abi_base::ability_type(tables, ability).unwrap_or(0))
    }
}

/// A creature's abilities: the four lists, and the state the stats keep with them.
///
/// What `CCCreatureStats` keeps at +0x150 to +0x180 and beside them, a component of the object's entity beside its
/// [`Object`](crate::world::state::object::Object) (#532, the objects' plan, step B5). Every object is made with an
/// empty one ([`World::add_as`]), as every object held it while it was a field of `Object`. The rules reach it by the
/// object's id ([`World::abilities`], [`World::abilities_mut`]); a host through `Query<&Abilities>` on the object's
/// entity, which a drawing's `Draws` names. A write marks this component changed, not the object.
#[derive(Clone, Debug, Default, PartialEq, bevy_ecs::component::Component)]
pub struct Abilities {
    lists: Option<Arc<[Vec<i32>; 4]>>,
    /// The cooldowns' timers (stats +0xF4).
    pub(super) cooldowns: Cooldowns,
    /// The weapon style the passives stand put on for (stats +0x1B8; the constructor's 0xFF, no style, at 0x0071EA8F).
    pub(super) style: WeaponStyle,
    /// How many held abilities ask for each animation tree, by the tree's name, an empty name counted like any other
    /// (stats +0x108, a hash map; kept here in name order, [`reapply_animation_trees`]).
    pub(super) trees: BTreeMap<String, i32>,
}

/// `CCCreatureStats::ReapplyAnimationTrees` (0x0071C990): each tree the creature's held abilities ask for (stats
/// +0x108, its element list walked 0x0071C9B0..0x0071C9F6) asked applied again, `ApplyAnimationTree(0, name, 0)` (CALL
/// 0x006B5B30 at 0x0071C9CE), as `CCCreature::BuildModel` (0x006BDC70) does once a rebuilt model has loaded its
/// appearance's trees (`LoadAppearanceTree` four times, then this call, CCCreature.cpp:13061). The exe's rebuild keeps
/// the abilities' trees in the set it changes in place, so there the asks change nothing; Paragon's host builds each
/// figure's set anew ([`crate::animation::trees::built_trees`]) and asks these of every new figure, without which a
/// creature drawn again for a new appearance lost its abilities' trees. Answered as orders, in name order: the exe
/// walks the hash map's element list, whose order follows the names' hashes and is not reproduced; kind 0 keeps a tree
/// the set has where it is, so the order counts only among the trees a new set lacks. An empty name asks nothing
/// (0x006B5B3E).
pub fn reapply_animation_trees(world: &World, creature: u32) -> Vec<crate::world::properties::TreeOrder> {
    world.abilities(creature).map_or_else(Vec::new, |o| {
        o.trees
            .keys()
            .filter(|name| !name.is_empty())
            .map(|name| crate::world::properties::TreeOrder::Apply {
                kind: crate::animation::trees::APPLY,
                name: name.clone(),
            })
            .collect()
    })
}

impl Abilities {
    /// Animation tree apply orders for every non-empty tree held by this creature's abilities.
    pub fn reapply_tree_orders(&self) -> impl Iterator<Item = crate::world::properties::TreeOrder> + '_ {
        self.trees
            .keys()
            .filter(|name| !name.is_empty())
            .map(|name| crate::world::properties::TreeOrder::Apply {
                kind: crate::animation::trees::APPLY,
                name: name.clone(),
            })
    }

    /// One type's list, in the order given.
    pub fn of_type(&self, kind: AbilityType) -> &[i32] {
        self.lists
            .as_deref()
            .map_or(&[], |lists| lists[kind as usize].as_slice())
    }

    fn of_type_mut(&mut self, kind: AbilityType) -> &mut Vec<i32> {
        &mut Arc::make_mut(self.lists.get_or_insert_with(Default::default))[kind as usize]
    }

    /// Keep the original lists while a passive update can call back into the world.
    pub(super) fn snapshot(&self) -> Option<Arc<[Vec<i32>; 4]>> {
        self.lists.clone()
    }

    /// Whether the creature holds the ability (`HasAbility` 0x0071BEC0 asked with the ability's own type: an ability is
    /// only ever filed under its own, so every list may be searched).
    pub fn holds(&self, ability: i32) -> bool {
        AbilityType::ALL
            .into_iter()
            .any(|kind| self.of_type(kind).contains(&ability))
    }

    /// Every ability held: the talents, then the spells, the skills and the item abilities, each list in its order.
    pub fn iter(&self) -> impl Iterator<Item = &i32> + '_ {
        AbilityType::ALL
            .into_iter()
            .flat_map(move |kind| self.of_type(kind).iter())
    }

    /// The talents, then the spells, then the skills (`GetAbilityList` 0x0071D920's type 0; the tactics' list
    /// 0x007AED50).
    pub(crate) fn talents_spells_skills(&self) -> Vec<i32> {
        let lists = AbilityType::NOT_ITEMS.map(|kind| self.of_type(kind));
        let mut abilities = Vec::with_capacity(lists.iter().map(|list| list.len()).sum());
        for list in lists {
            abilities.extend_from_slice(list);
        }
        abilities
    }

    /// The ability appended to its type's list after the caller checked that it is new.
    /// This is the list's own step only: a creature is given an ability through [`super::giving`], which does the rest.
    pub(super) fn push(&mut self, kind: AbilityType, ability: i32) {
        self.of_type_mut(kind).push(ability);
    }

    /// A test's creature given an ability as `AddAbility` files it, in its type's list with its timer, and nothing else
    /// of the flow (no passive, no tree, no party tracking).
    #[cfg(test)]
    pub(crate) fn give(&mut self, kind: AbilityType, ability: i32) {
        if !self.of_type(kind).contains(&ability) {
            self.push(kind, ability);
            self.cooldowns.find_or_create(ability, "");
        }
    }

    /// A test's creature given an ability as `AddAbility` files it by abi_base's type in `data` (none for no type).
    #[cfg(test)]
    pub(crate) fn give_by_table(&mut self, data: &dyn crate::world::game::Data, ability: i32) {
        if let Some(kind) = AbilityType::of_ability(data, ability) {
            self.give(kind, ability);
        }
    }

    /// A test's creature whose passives stand put on for `style`.
    #[cfg(test)]
    pub(crate) fn stand_at(&mut self, style: WeaponStyle) {
        self.style = style;
    }

    /// A test's creature losing an ability from its list alone.
    #[cfg(test)]
    pub(crate) fn take(&mut self, kind: AbilityType, ability: i32) {
        self.erase(kind, ability);
    }

    /// The ability erased from its type's list, the others keeping their order (`VectorRemoveValue` 0x004E9640);
    /// whether it was there.
    pub(super) fn erase(&mut self, kind: AbilityType, ability: i32) -> bool {
        let Some(index) = self.of_type(kind).iter().position(|&a| a == ability) else {
            return false;
        };
        let list = self.of_type_mut(kind);
        list.remove(index);
        if self.iter().next().is_none() {
            self.lists = None;
        }
        true
    }

    /// The cooldowns' timers, for the readers: the scripts, the gate, the quickbar.
    pub fn cooldowns(&self) -> &Cooldowns {
        &self.cooldowns
    }

    /// The cooldowns' timers, for their writers: the scripts' SetCooldown and the creature's update.
    pub(crate) fn cooldowns_mut(&mut self) -> &mut Cooldowns {
        &mut self.cooldowns
    }

    /// The weapon style the passives stand put on for.
    pub fn weapon_style(&self) -> WeaponStyle {
        self.style
    }
}

impl World {
    /// The abilities of the object of id `id`, whatever its kind; none for an id naming no object.
    pub fn abilities(&self, id: u32) -> Option<&Abilities> {
        let entity = self.entity_of(id)?;
        self.ecs().get::<Abilities>(entity)
    }

    /// [`World::abilities`], to change them.
    pub(crate) fn abilities_mut(&mut self, id: u32) -> Option<&mut Abilities> {
        let entity = self.entity_of(id)?;
        self.ecs_mut()
            .get_mut::<Abilities>(entity)
            .map(bevy_ecs::change_detection::Mut::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::world::state::object::ObjectType;

    /// Fixture: the talent an object is given.
    const GIVEN: i32 = 7;

    /// When an object is made it shall hold no ability; one it is given shall be found by the object's id, on the
    /// object's own entity and in a world the object is moved into; once the object is destroyed its id shall find
    /// none.
    #[test]
    fn an_objects_abilities_are_found_by_its_id_until_it_is_gone() {
        let mut made = World::default();
        let p = made.add(ObjectType::Placeable, "p", "", OBJECT_INVALID, Vec3::ZERO);
        assert!(made.abilities(p).is_some_and(|x| !x.holds(GIVEN)), "made without it");
        made.abilities_mut(p).unwrap().give(AbilityType::Talent, GIVEN);
        let entity = made.entity_of(p).unwrap();
        assert!(
            made.ecs().get::<Abilities>(entity).is_some_and(|x| x.holds(GIVEN)),
            "on its entity"
        );
        let mut ecs = bevy_ecs::world::World::new();
        World::install(&mut ecs);
        let w = made.move_into(&mut ecs);
        assert!(
            w.abilities(p).is_some_and(|x| x.holds(GIVEN)),
            "moved in with the object"
        );
        w.destroy(p);
        assert!(w.abilities(p).is_none(), "gone with the object");
    }
}
