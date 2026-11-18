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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;

    fn area_lists(w: &mut World, tags: &[&str]) {
        w.set_area_lists(tags.iter().map(|t| (t.to_string(), "l".to_string())));
    }

    /// `CCModule::ForScript_DoAreaTransition` (0x00600A40): a tag in the module's own area map (the find at 0x00600A89,
    /// the compare at 0x00600AA3) is an area the module has, no area list holding it.
    #[test]
    fn for_script_do_area_transition_0x00600a40_an_area_of_the_module_is_had() {
        let mut w = World::default();
        let module = w.module();
        w.add(ObjectType::Area, "made", "made", module, Vec3::ZERO);
        assert!(w.module_has_area("made"));
    }

    /// `CCModule::ForScript_DoAreaTransition` (0x00600A40): a tag the module's map lacks but an area list (+0x300, the
    /// find at 0x00600B2D, the flag at 0x00600B4D) holds is had too.
    #[test]
    fn for_script_do_area_transition_0x00600a40_an_area_of_a_list_is_had() {
        let mut w = World::default();
        area_lists(&mut w, &["one", "listed"]);
        assert!(w.module_has_area("listed"));
        assert!(w.module_has_area("one"));
    }

    /// `CCModule::ForScript_DoAreaTransition` (0x00600A40): a tag neither the module nor any list holds answers false
    /// (`XOR AL, AL` at 0x00600B66).
    #[test]
    fn for_script_do_area_transition_0x00600a40_an_area_nobody_holds_is_not_had() {
        let mut w = World::default();
        assert!(!w.module_has_area("nowhere"));
        let module = w.module();
        w.add(ObjectType::Area, "made", "made", module, Vec3::ZERO);
        area_lists(&mut w, &["listed"]);
        assert!(!w.module_has_area("nowhere"));
    }

    /// `CCModule::ForScript_DoAreaTransition` (0x00600A40): the tag is looked up as given, with no test before
    /// (0x00600A69..0x00600A89): an empty tag the module lacks answers false, one a list holds true.
    #[test]
    fn for_script_do_area_transition_0x00600a40_the_empty_tag_is_looked_up_as_given() {
        let mut w = World::default();
        area_lists(&mut w, &["listed"]);
        assert!(!w.module_has_area(""));
        area_lists(&mut w, &[""]);
        assert!(w.module_has_area(""));
    }

    /// `CCModule::ForScript_DoAreaTransition` (0x00600A40) through command 745 (0x0065F5F0): an area only a list holds is
    /// requested with the waypoint (`GameModeLoadingData_transition` 0x006C5640 at 0x00600B90, `SetGameMode(9, 1, ..)` at
    /// 0x00600BAC), the answer 1; a tag nobody holds requests nothing, the answer 0.
    #[test]
    fn for_script_do_area_transition_0x00600a40_requests_the_listed_area_with_its_waypoint() {
        use crate::scripting::commands::names::DO_AREA_TRANSITION;
        let s = |t: &str| crate::scripting::value::Value::String(std::sync::Arc::from(t));
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        area_lists(&mut w, &["far"]);
        let stack = crate::test_support::call(&mut w, hero, DO_AREA_TRANSITION, &[s("nowhere"), s("wp")]);
        assert_eq!(stack, [crate::scripting::value::Value::Int(0)]);
        assert!(w.transition_asked().is_none());
        let stack = crate::test_support::call(&mut w, hero, DO_AREA_TRANSITION, &[s("far"), s("wp_gate")]);
        assert_eq!(stack, [crate::scripting::value::Value::Int(1)]);
        assert_eq!(w.transition_asked(), Some(("far".into(), "wp_gate".into())));
    }
}
