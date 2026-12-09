use bevy::ecs::world::World;
use paragon_assets::save::{Meta, Save};
use paragon_core::game::abilities::gate::CURRENT_CLASS;
use paragon_core::game::creature_update::LEVEL;
use paragon_core::gui::hero_stats::BACKGROUND;
use paragon_core::world::World as RulesWorld;
use paragon_core::world::area_list::ModuleLists;
use paragon_core::world::plots::Plots;
use paragon_core::world::properties::PropertyValue;

pub(super) fn prepare(world: &World, save: &mut Save) -> Meta {
    let current = current_module(world);
    let module = current.as_ref().map(|(name, tag)| (*name, tag.as_str()));
    let meta = meta_of(world, save, module); // WriteMetadata's call, 0x006C699E
    with_current_module(save, module);
    meta
}

/// What the load list shows of the running game (the engine's `.das.met`, 0x00648110: the character, the area's name,
/// the class, the level (`GetLevel` 0x00630460, its total truncated), the race and gender of the hero, the
/// background; `ui/saves.rs` `write_meta` keeps the same for Paragon's own).
///
/// The hero's name is the text of its name LocString (+0xD4; `GetText`, called at 0x006481A4): the name a script or the
/// player gave it, else its string id's text, empty where it has neither. The module list and the override list are the
/// hero's own with the module being played added (`GetModuleListWithCurrent` called at 0x00648225,
/// `GetModuleOverrideListWithCurrent` at 0x00648267; [`paragon_core::gui::panels::saves`]). The story (0x407F) is the
/// text of the journal's LocString at +0x1A4 (`GetText`, called at 0x00648330), which `Journal::SetStoryText`
/// (0x006EAF40, from `PlotManager::SetFlag`) sets to a plot flag's story string: core's `journal.story_text`, empty
/// where no story was set.
fn meta_of(world: &World, save: &Save, module: Option<(&str, &str)>) -> Meta {
    let w = RulesWorld::from_ecs(world);
    let h = w.hero();
    let name_of = |o: &paragon_core::world::state::object::Object| {
        o.name.text.clone().unwrap_or_else(|| {
            let id = o.name.strref.filter(|id| *id > 0);
            id.zip(world.get_resource::<crate::conversation::dialogue::talks::Talks>())
                .and_then(|(id, talks)| talks.string(id as u32))
                .unwrap_or_default()
        })
    };
    let character = w.get(h).map_or_default(name_of);
    let (modules, module_overrides) = module_lists(save, module);
    // The area the player's controlled creature is in (`GetControlledCreatureAreaId` 0x0069D320, then `GetAreaById`):
    // the text of its name LocString, empty with no area (the local `LocString` left as made).
    let area = w
        .get(paragon_core::game::party::player::controlled_area(w))
        .filter(|a| a.kind == paragon_core::world::state::object::ObjectType::Area)
        .map_or_default(name_of);
    Meta {
        area,
        character,
        name: String::new(),
        seconds_played: w.play_time() as i32,
        level: w.property(h, LEVEL, PropertyValue::Total) as i32,
        class: w.property(h, CURRENT_CLASS, PropertyValue::Total) as i32,
        gender: paragon_core::world::creature::appearance::gender(w.creature(h)),
        race: w.creature(h).map_or(0, |o| o.identity.race),
        background: w.property(h, BACKGROUND, PropertyValue::Total) as i32,
        story: Some(world.resource::<Plots>().journal.story_text)
            .filter(|&id| id != u32::MAX)
            .zip(world.get_resource::<crate::conversation::dialogue::talks::Talks>())
            .and_then(|(id, talks)| talks.string(id))
            .unwrap_or_default(),
        modules,
        module_overrides,
    }
}

/// The metadata's ModuleList (0x41A9) and ModuleOverrides (0x41AA) of the game being saved: the hero's lists in `save`
/// with the module being played added ([`paragon_core::gui::panels::saves::get_module_list_with_current`], the override
/// list with the module's tag, `module_override_tag`). Neither is written where no module is being played (0x006481F9,
/// 0x00648206): both empty, which leaves the file's. The separator the engine stores back into the hero's list changes
/// neither answer, so the lists are read from the hero's stored ones as captured, before [`with_current_module`] writes
/// the creatures' own.
fn module_lists(save: &Save, module: Option<(&str, &str)>) -> (String, String) {
    let Some((module, tag)) = module else {
        return Default::default();
    };
    paragon_core::gui::panels::saves::save_quickbars_module_lists(
        &save.hero.module_names,
        &save.hero.module_overrides,
        module,
        tag,
    )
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

/// The lists `CreatureAbilities::SaveQuickbars` (0x0062B1E0) writes for a creature with party data (its quick bars
/// written, `SaveToStruct` 0x0071BCC7): [`paragon_core::gui::panels::saves::save_quickbars_module_lists`]. The
/// metadata's lists ([`module_lists`]) are read from the stored ones before this. Nothing where no module is being
/// played.
fn with_current_module(save: &mut Save, module: Option<(&str, &str)>) {
    let Some((module, tag)) = module else {
        return;
    };
    for c in std::iter::once(&mut save.hero).chain(save.party.pool.iter_mut()) {
        if c.has_quickbar {
            (c.module_names, c.module_overrides) = paragon_core::gui::panels::saves::save_quickbars_module_lists(
                &c.module_names,
                &c.module_overrides,
                module,
                tag,
            );
        }
    }
}
