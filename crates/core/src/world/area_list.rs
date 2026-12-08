//! `CSAreaList`: the campaign's area lists and the current one.

use crate::world::World;
use crate::world::state::object::ObjectType;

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
    /// The module's shared character stage while it is switched to (`CCModule` +0x388 non-null and its byte +0x45C set,
    /// by 0x00707040, for character creation and the party picker): its area. `CCModule::CurrentArea` (0x005FE470)
    /// answers it first.
    pub stage_area: Option<u32>,
}

impl World {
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
        self.area_list_index_mut().0 = areas.into_iter().map(|(a, l)| (a.to_ascii_lowercase(), l)).collect();
        let lists: Vec<(u32, String)> = self
            .objects()
            .filter(|o| o.kind == ObjectType::Area)
            .map(|o| {
                let list = self.list_named(&o.resref).or_else(|| self.list_named(&o.tag));
                (o.id, list.unwrap_or_default())
            })
            .collect();
        for (id, list) in lists {
            if let Some(o) = self.get_mut(id) {
                o.list = list;
            }
        }
    }

    /// Whether the module has an area of this tag, as `CCModule::ForScript_DoAreaTransition` (0x00600A40) asks it: the
    /// campaign's areas (`set_area_lists`, each by its tag and resref) and the areas made, the tag compared without
    /// case (the engine's area map is keyed by tag).
    pub fn module_has_area(&self, tag: &str) -> bool {
        self.area_list_index().0.contains_key(&tag.to_ascii_lowercase())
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
        self.area_list_index().0.get(&area.to_ascii_lowercase()).cloned()
    }

    /// The party entered an area: its list becomes the current one (none for an area of no known
    /// list, and then `by_tag` searches everything).
    pub fn enter(&mut self, area: u32) {
        self.module_lists_mut().current_list = self.get(area).map(|a| a.list.clone()).filter(|l| !l.is_empty());
        // A list other than the one the party was in is a new `CSAreaList`, whose scripts run once (list_scripts.rs);
        // the shared character stage is none.
        let stage = self
            .get(area)
            .is_some_and(|a| crate::scripting::list_scripts::is_shared_stage(&a.tag));
        let list = self.module_lists().current_list.clone().filter(|_| !stage);
        // A new list's step starts at its first entry: the constructor 0x006FBE50 zeroes the cursor +0xC4 (0x006FBEA7),
        // and `CSAreaList::ReadAreas` (0x006FBFF0) zeroes it again with the load cursor +0xC8 once the entries are read
        // (0x006FC361).
        if self.module_lists_mut().list_scripts.entered(list) {
            self.module_lists_mut().area_cursor = 0;
        }
    }
}
