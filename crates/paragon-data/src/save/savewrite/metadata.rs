use paragon_core::game::abilities::gate::CURRENT_CLASS;
use paragon_core::game::creature_update::LEVEL;
use paragon_core::gui::hero_stats::BACKGROUND;
use paragon_core::world::World;
use paragon_core::world::plots::Plots;
use paragon_core::world::properties::PropertyValue;
use paragon_formats::save::{Meta, Save};

pub fn prepare(
    world: &World,
    save: &mut Save,
    module: Option<(&str, &str)>,
    talks: Option<&crate::talk_tables::Talks>,
) -> Meta {
    let meta = meta_of(world, save, module, talks); // WriteMetadata's call, 0x006C699E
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
fn meta_of(
    world: &World,
    save: &Save,
    module: Option<(&str, &str)>,
    talks: Option<&crate::talk_tables::Talks>,
) -> Meta {
    let w = world;
    let h = w.hero();
    let name_of = |o: &paragon_core::world::state::object::Object| {
        o.name.text.clone().unwrap_or_else(|| {
            let id = o.name.strref.filter(|id| *id > 0);
            id.zip(talks)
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
        story: Some(world.ecs().resource::<Plots>().journal.story_text)
            .filter(|&id| id != u32::MAX)
            .zip(talks)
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
    let names = save.hero.as_ref().and_then(|h| h.module_names.as_deref()).unwrap_or("");
    let overrides = save
        .hero
        .as_ref()
        .and_then(|h| h.module_overrides.as_deref())
        .unwrap_or("");
    paragon_core::gui::panels::saves::save_quickbars_module_lists(names, overrides, module, tag)
}

/// The lists `CreatureAbilities::SaveQuickbars` (0x0062B1E0) writes for a creature with party data (its quick bars
/// written, `SaveToStruct` 0x0071BCC7): [`paragon_core::gui::panels::saves::save_quickbars_module_lists`]. The
/// metadata's lists ([`module_lists`]) are read from the stored ones before this. Nothing where no module is being
/// played.
fn with_current_module(save: &mut Save, module: Option<(&str, &str)>) {
    let Some((module, tag)) = module else {
        return;
    };
    let party_pool = save.party.iter_mut().flat_map(|p| p.pool.iter_mut());
    for c in save.hero.iter_mut().chain(party_pool) {
        if c.has_quickbar {
            let (names, overrides) = paragon_core::gui::panels::saves::save_quickbars_module_lists(
                c.module_names.as_deref().unwrap_or(""),
                c.module_overrides.as_deref().unwrap_or(""),
                module,
                tag,
            );
            c.module_names = Some(names);
            c.module_overrides = Some(overrides);
        }
    }
}
