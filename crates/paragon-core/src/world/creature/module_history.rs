//! The modules a party member has been played in (`CreatureAbilities`' module list +0x104 and override list +0x120,
//! kept with its quick bars): the hero's history a save's metadata shows and the hero import reads to leave a hero out
//! of a campaign it has played (`SaveLoadProxy::RefreshHeroes` 0x006CFB60). A save keeps both in the creature's stats
//! (0x3FD3, "single player;", and 0x3FD4, "SP;").

use crate::world::World;
use bevy_ecs::component::Component;

/// A party member's module history as its record stores it, before the module being played is added at a save
/// ([`crate::gui::panels::saves::save_quickbars_module_lists`]). A creature holds this once a save gave it a list; one
/// without it has both lists empty, as its party data's making leaves them.
#[derive(Component, Clone, Debug, Default, PartialEq, Eq)]
pub struct ModuleHistory {
    /// The modules' names, each followed by ';' (+0x104, the save's 0x3FD3).
    pub names: String,
    /// The modules' override tags, each followed by ';' (+0x120, the save's 0x3FD4).
    pub overrides: String,
}

impl World {
    /// The module history of the creature of id `id`: none for one no save gave a list, and for no creature.
    pub fn module_history(&self, id: u32) -> Option<&ModuleHistory> {
        self.part(id)
    }
}

/// Part of `CreatureAbilities::LoadQuickbars` (0x0062C3D0): the module lists' read, its last two fields. Each list is
/// taken from the save's struct where that has its field (`HasField` 0x3FD3, then 0x3FD4), an empty one too; a field
/// the struct lacks leaves the creature's list. The read is the stats' own, whatever the load is for: a hero imported
/// into a new campaign brings its history with it, and the campaign's first save adds its module to it. Not a
/// creature: nothing.
pub fn load_module_history(world: &mut World, id: u32, names: Option<&str>, overrides: Option<&str>) {
    if (names.is_none() && overrides.is_none()) || world.creature(id).is_none() {
        return;
    }
    let mut history = world.module_history(id).cloned().unwrap_or_default();
    if let Some(names) = names {
        names.clone_into(&mut history.names);
    }
    if let Some(overrides) = overrides {
        overrides.clone_into(&mut history.overrides);
    }
    world.insert_part(id, history);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::world::state::object::ObjectType;

    fn history(names: &str, overrides: &str) -> ModuleHistory {
        ModuleHistory {
            names: names.into(),
            overrides: overrides.into(),
        }
    }

    /// When a save's stats have a module list, the load shall store it on the creature as written; a list the stats
    /// lack shall leave the creature's. [`LoadQuickbars` 0x0062C3D0: each list read under its own `HasField`, 0x3FD3
    /// and 0x3FD4]
    #[test]
    fn load_stores_each_list_the_save_has_and_leaves_the_one_it_lacks() {
        let mut world = World::default();
        let hero = world.hero();
        load_module_history(&mut world, hero, None, None);
        assert_eq!(world.module_history(hero), None, "a save with neither list gives none");
        load_module_history(&mut world, hero, Some("single player;"), Some("SP;"));
        assert_eq!(world.module_history(hero), Some(&history("single player;", "SP;")));
        load_module_history(&mut world, hero, Some("single player;DAO_PRC_EP_1;"), None);
        assert_eq!(
            world.module_history(hero),
            Some(&history("single player;DAO_PRC_EP_1;", "SP;"))
        );
        load_module_history(&mut world, hero, None, Some(""));
        assert_eq!(
            world.module_history(hero),
            Some(&history("single player;DAO_PRC_EP_1;", "")),
            "a list present and empty is taken"
        );
    }

    /// An id that names no creature is given no module history.
    #[test]
    fn no_creature_is_given_no_history() {
        let mut world = World::default();
        let module = world.module();
        load_module_history(&mut world, module, Some("single player;"), Some("SP;"));
        assert_eq!(world.module_history(module), None);
        let c = world.add(ObjectType::Creature, "c", "c", u32::MAX, Vec3::ZERO);
        assert_eq!(world.module_history(c), None);
    }
}
