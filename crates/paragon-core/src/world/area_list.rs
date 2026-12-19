//! `CSAreaList`: the campaign's area lists and the current one.

use std::collections::HashMap;

use crate::world::World;
use crate::world::resources::AreaListIndex;
use crate::world::state::object::{Object, ObjectType};
use bevy_ecs::change_detection::Mut;

/// Case-insensitive ASCII lookup into the lowercase-keyed area list index without heap allocation for lowercase or
/// short (<= 64-byte) names.
fn lookup_area_list<'a>(index: &'a HashMap<String, String>, name: &str) -> Option<&'a str> {
    if !name.bytes().any(|b| b.is_ascii_uppercase()) {
        return index.get(name).map(String::as_str);
    }
    if name.len() <= 64 {
        let mut buf = [0u8; 64];
        for (dst, b) in buf[..name.len()].iter_mut().zip(name.bytes()) {
            *dst = b.to_ascii_lowercase();
        }
        return std::str::from_utf8(&buf[..name.len()])
            .ok()
            .and_then(|lower| index.get(lower).map(String::as_str));
    }
    index.get(&name.to_ascii_lowercase()).map(String::as_str)
}

/// The module's area lists as they are played: the campaign's tree, the list the party is in with its scripts and its
/// update cursor, the module's name and its shared character stage. A resource of the rules' world, reached through
/// [`World::module_lists`] and [`World::module_lists_mut`].
#[derive(Clone, Debug, Default, bevy_ecs::resource::Resource)]
pub struct ModuleLists {
    /// The campaign's areas in its tree's order, each by its tag with its list (the host's, from its .cif).
    pub list_order: crate::world::transition::ListOrder,
    /// The area list the party is in: the list of the area last entered (`enter`); none where the
    /// lists are not known, and then `by_tag` searches every object.
    pub current_list: Option<String>,
    /// The add-in scripts the current area list runs once (list_scripts.rs: `CSAreaList` +0xCC/+0xDC).
    pub list_scripts: crate::scripting::list_scripts::ListScripts,
    /// The current area list's update cursor (`CSAreaList` +0xC4, 0x006FA700): the index of the area its next step
    /// updates.
    pub area_cursor: usize,
    /// The module's name, `CCModule::ForScript_GetName` 0x0051B370 (module +0x230): the start menu's LoadModule
    /// argument, "single player", which the host gives. The list scripts' runner tests it without case (0x006FBC3C,
    /// 0x004C0350).
    pub module_name: String,
    /// The campaign `.cif`'s entry area (label 17101), starting position (17102), and facing vector (17103) for
    /// campaigns that enter gameplay directly without character creation (e.g. `dao_prc_lel`, `dao_prc_drk`).
    pub entry_area: String,
    pub entry_position: Option<[f32; 3]>,
    pub entry_orientation: Option<[f32; 3]>,
    /// Scripts from enabled campaign extensions, in add-in order (CCModule +0x26C, `CCModule::ReadCifAreaLists`
    /// 0x006048B0).
    pub add_in_scripts: Vec<String>,
    /// The campaign `.cif`'s client script (label 17105, `CampaignCIFEntryClientScript`, `CCModule::LoadCampaignCif`
    /// 0x00604E30), empty where the file names none.
    pub client_script: String,
    /// Client scripts (label 17105) from enabled campaign extensions, in add-in order (`CCModule::ReadCifAreaLists`
    /// 0x006048B0).
    pub add_in_client_scripts: Vec<String>,
    /// The module's shared character stage while it is switched to (`CCModule` +0x388 non-null and its byte +0x45C set,
    /// by 0x00707040, for character creation and the party picker): its area. `CCModule::CurrentArea` (0x005FE470)
    /// answers it first.
    pub stage_area: Option<u32>,
}

impl ModuleLists {
    /// Non-empty `.cif` field `17105` client scripts in `CCModule::LoadCampaignCif` (`0x00604E30`) order: the base
    /// campaign's own, then each enabled add-in's (`CCModule::ReadCifAreaLists` `0x006048B0`).
    pub fn client_scripts(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.client_script.as_str())
            .chain(self.add_in_client_scripts.iter().map(String::as_str))
            .filter(|name| !name.is_empty())
    }
}

impl World {
    /// CCModule::RunEventScripts (0x005FEB00) calls the base script first, followed by the
    /// loaded extensions. Snapshot names so scripts can mutate the world during delivery.
    pub(crate) fn module_event_scripts(&self) -> Vec<String> {
        self.script_state(self.module())
            .map(|s| &s.script)
            .into_iter()
            .chain(&self.module_lists().add_in_scripts)
            .filter(|name| !name.is_empty())
            .cloned()
            .collect()
    }

    /// The module's area lists as played ([`ModuleLists`]), a resource of the rules' world.
    pub fn module_lists(&self) -> &ModuleLists {
        self.ecs().resource::<ModuleLists>()
    }

    /// [`Self::module_lists`], to change it.
    pub fn module_lists_mut(&mut self) -> &mut ModuleLists {
        self.ecs_mut().resource_mut::<ModuleLists>().into_inner()
    }
}

impl World {
    /// The campaign's area lists (the host's, from its .cif): each area's resref and tag with the
    /// list (the tree's top-level group) it belongs to. Areas already added take theirs.
    pub fn set_area_lists(&mut self, areas: impl IntoIterator<Item = (String, String)>) {
        self.area_list_index_mut().0 = areas
            .into_iter()
            .map(|(mut a, l)| {
                a.make_ascii_lowercase();
                (a, l)
            })
            .collect();
        let ecs = self.ecs_mut();
        ecs.resource_scope(|ecs, index: Mut<AreaListIndex>| {
            let mut query = ecs.query::<&mut Object>();
            for mut o in query.iter_mut(ecs) {
                if o.kind == ObjectType::Area {
                    let list = lookup_area_list(&index.0, &o.resref)
                        .or_else(|| lookup_area_list(&index.0, &o.tag))
                        .unwrap_or("");
                    o.list.clear();
                    o.list.push_str(list);
                }
            }
        });
    }

    /// Whether the module has an area of this tag, as `CCModule::ForScript_DoAreaTransition` (0x00600A40) asks it: the
    /// campaign's areas (`set_area_lists`, each by its tag and resref) and the areas made, the tag compared without
    /// case (the engine's area map is keyed by tag).
    pub fn module_has_area(&self, tag: &str) -> bool {
        lookup_area_list(&self.area_list_index().0, tag).is_some()
            || self
                .objects()
                .any(|o| o.kind == ObjectType::Area && o.tag.eq_ignore_ascii_case(tag))
    }

    /// The area list an area is in (`al_*.rim`, the campaign's), by its resref or tag.
    pub fn list_of(&self, area: &str) -> Option<String> {
        self.list_named(area)
    }

    /// The entries of the current list, by area tag, the ones `CSAreaList::UpdateStep` (0x006FA700) walks (+0xB8 to
    /// +0xBC, 0x48 bytes each, the area id first): in the order `CSAreaList::ReadAreas` (0x006FBFF0) pushed them, which
    /// is not the order the areas were made in (the host makes the area arrived in before the rest of the list). An
    /// entry names its area whether or not it is made; `transition::area_named` finds it. None while no list is
    /// current: no step is made.
    pub fn current_list_entries(&self) -> Vec<&str> {
        let Some(list) = self.module_lists().current_list.as_deref() else {
            return Vec::new();
        };
        self.module_lists().list_order.areas(list)
    }

    /// The list of the area the party is in.
    pub fn current_list(&self) -> Option<&str> {
        self.module_lists().current_list.as_deref()
    }

    pub(super) fn list_named(&self, area: &str) -> Option<String> {
        lookup_area_list(&self.area_list_index().0, area).map(str::to_owned)
    }

    /// The party entered an area: its list becomes the current one (none for an area of no known
    /// list, and then `by_tag` searches everything).
    pub fn enter(&mut self, area: u32) {
        // The area's list by name, "" where the campaign's tree names none for it, and whether the area is the
        // module's shared character stage; nothing for an id that names no object.
        let entered = self.get(area).map(|a| {
            (
                a.list.clone(),
                crate::scripting::list_scripts::is_shared_stage(self, &a.tag),
            )
        });
        let current = entered
            .as_ref()
            .map(|(list, _)| list)
            .filter(|list| !list.is_empty())
            .cloned();
        // A list other than the one the party was in is a new `CSAreaList`, whose scripts run once (list_scripts.rs):
        // the list of no name too, which collects the rows of "any" (`CSAreaList::ReadAreas` 0x006FBFF0 collects before
        // it reads a `.lst`). The shared character stage is none.
        let list = entered.and_then(|(list, stage)| (!stage).then_some(list));
        let lists = self.module_lists_mut();
        lists.current_list = current;
        // A new list's step starts at its first entry: the constructor 0x006FBE50 zeroes the cursor +0xC4 (0x006FBEA7),
        // and `CSAreaList::ReadAreas` (0x006FBFF0) zeroes it again with the load cursor +0xC8 once the entries are read
        // (0x006FC361).
        if lists.list_scripts.entered(list) {
            lists.area_cursor = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ForScript_DoAreaTransition (0x00600A40) needs to resolve campaign tags before the area is built.
    #[test]
    fn area_list_lookups_match_case_insensitively_for_short_and_long_names() {
        let mut w = World::default();
        let long_name = format!("ArEa_{}", "X".repeat(80));
        w.set_area_lists([
            ("Ost100ar_Camp".into(), "ostagar".into()),
            (long_name.clone(), "deep".into()),
        ]);
        assert!(w.module_has_area("ost100ar_camp"));
        assert!(w.module_has_area("OST100AR_CAMP"));
        assert_eq!(w.list_of("Ost100Ar_Camp").as_deref(), Some("ostagar"));
        assert!(w.module_has_area(&long_name.to_ascii_lowercase()));
        assert_eq!(w.list_of(&long_name).as_deref(), Some("deep"));
        assert!(!w.module_has_area("missing_area"));
    }
}
