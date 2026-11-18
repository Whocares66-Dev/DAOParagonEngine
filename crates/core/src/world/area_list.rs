//! `CSAreaList`: the campaign's area lists and the current one.

use crate::world::World;
use crate::world::state::object::ObjectType;

impl World {
    /// The campaign's area lists (the host's, from its .cif): each area's resref and tag with the
    /// list (the tree's top-level group) it belongs to. Areas already added take theirs.
    pub fn set_area_lists(&mut self, areas: impl IntoIterator<Item = (String, String)>) {
        self.area_lists = areas.into_iter().map(|(a, l)| (a.to_ascii_lowercase(), l)).collect();
        let lists: Vec<(u32, String)> = self
            .objects
            .values()
            .filter(|o| o.kind == ObjectType::Area)
            .map(|o| {
                let list = self.list_named(&o.resref).or_else(|| self.list_named(&o.tag));
                (o.id, list.unwrap_or_default())
            })
            .collect();
        for (id, list) in lists {
            if let Some(o) = self.objects.get_mut(&id) {
                o.list = list;
            }
        }
    }

    /// Whether the module has an area of this tag, as `CCModule::ForScript_DoAreaTransition` (0x00600A40) asks it: the
    /// campaign's areas (`set_area_lists`, each by its tag and resref) and the areas made, the tag compared without case
    /// (the engine's area map is keyed by tag).
    pub fn module_has_area(&self, tag: &str) -> bool {
        self.area_lists.contains_key(&tag.to_ascii_lowercase())
            || self
                .objects
                .values()
                .any(|o| o.kind == ObjectType::Area && o.tag.eq_ignore_ascii_case(tag))
    }

    /// The area list an area is in (`al_*.rim`, the campaign's), by its resref or tag.
    pub fn list_of(&self, area: &str) -> Option<String> {
        self.list_named(area)
    }

    /// The entries of the current list, by area tag, the ones `CSAreaList::UpdateStep` (0x006FA700) walks (+0xB8 to +0xBC,
    /// 0x48 bytes each, the area id first): in the order `CSAreaList::ReadAreas` (0x006FBFF0) pushed them, which is not the
    /// order the areas were made in (the host makes the area arrived in before the rest of the list). An entry names its
    /// area whether or not it is made; `transition::area_named` finds it. None while no list is current: no step is made.
    pub fn current_list_entries(&self) -> Vec<&str> {
        let Some(list) = self.current_list.as_deref() else {
            return Vec::new();
        };
        self.list_order.areas(list)
    }

    /// The list of the area the party is in.
    pub fn current_list(&self) -> Option<&str> {
        self.current_list.as_deref()
    }

    pub(super) fn list_named(&self, area: &str) -> Option<String> {
        self.area_lists.get(&area.to_ascii_lowercase()).cloned()
    }

    /// The party entered an area: its list becomes the current one (none for an area of no known
    /// list, and then `by_tag` searches everything).
    pub fn enter(&mut self, area: u32) {
        self.current_list = self.get(area).map(|a| a.list.clone()).filter(|l| !l.is_empty());
        // A list other than the one the party was in is a new `CSAreaList`, whose scripts run once (list_scripts.rs);
        // the shared character stage is none.
        let stage = self
            .get(area)
            .is_some_and(|a| crate::scripting::list_scripts::is_shared_stage(&a.tag));
        let list = self.current_list.clone().filter(|_| !stage);
        // A new list's step starts at its first entry: the constructor 0x006FBE50 zeroes the cursor +0xC4 (0x006FBEA7), and
        // `CSAreaList::ReadAreas` (0x006FBFF0) zeroes it again with the load cursor +0xC8 once the entries are read (0x006FC361).
        if self.list_scripts.entered(list) {
            self.area_cursor = 0;
        }
    }
}
