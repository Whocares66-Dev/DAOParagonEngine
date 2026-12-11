use bevy::ecs::world::World;
use paragon_core::world::World as RulesWorld;
use paragon_core::world::area_list::ModuleLists;
use paragon_formats::save::{Meta, Save};

pub(super) fn prepare(world: &World, save: &mut Save) -> Meta {
    let current = current_module(world);
    let module = current.as_ref().map(|(name, tag)| (*name, tag.as_str()));
    let talks = world
        .get_resource::<crate::conversation::dialogue::talks::Talks>()
        .map(std::ops::Deref::deref);
    paragon_data::save::savewrite::metadata::prepare(RulesWorld::from_ecs(world), save, module, talks)
}

/// The module being played and its override tag ([`paragon_core::gui::panels::saves::module_override_tag`]); none where
/// no module is.
fn current_module(world: &World) -> Option<(&str, String)> {
    let module = world.resource::<ModuleLists>().module_name.as_str();
    if module.is_empty() {
        return None;
    }
    #[cfg(feature = "gui")]
    let table = world
        .get_resource::<crate::world::level::Install>()
        .and_then(|i| paragon_data::install_data::module_override_tags(&i.0));
    #[cfg(not(feature = "gui"))]
    let table: Option<Vec<(String, String)>> = None;
    let tag = paragon_core::gui::panels::saves::module_override_tag(module, table.as_deref());
    Some((module, tag))
}
