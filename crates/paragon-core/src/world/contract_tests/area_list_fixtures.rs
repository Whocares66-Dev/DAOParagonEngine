//! Area-list registration, loading, and per-frame updates.

use super::{area, bare_world, functions};
use crate::world::World;

/// The module's area lists, each area tag with the list `list` holding it, as the campaign's lists give them.
pub(super) fn area_lists(w: &mut World, tags: &[&str], list: &str) {
    w.set_area_lists(tags.iter().map(|t| (t.to_string(), list.to_string())));
}

/// The campaign's area lists as the module reads them (`CSAreaList::ReadAreas` 0x006FBFF0): each entry (area tag, list,
/// Area_ID) in the read order, none of their areas built.
pub(super) fn lists(w: &mut World, entries: &[(&str, &str, Option<u32>)]) {
    w.module_lists_mut().list_order = crate::world::transition::ListOrder(
        entries
            .iter()
            .map(|&(a, l, id)| crate::world::transition::ListEntry::read(a, l, id))
            .collect(),
    );
    w.set_area_lists(entries.iter().map(|&(a, l, _)| (a.to_string(), l.to_string())));
}

/// `area` entered by the party (`CCModule::SetCurrentArea`, its list made the current one).
pub(super) fn entered(w: &mut World, area: u32) {
    w.enter(area);
}

/// Lists "l" (a, b) and "m" (d), the party in a, so "l" is the list in memory: (world, a).
pub(super) fn in_list_l() -> (World, u32) {
    let mut w = bare_world();
    lists(&mut w, &[("a", "l", None), ("b", "l", None), ("d", "m", None)]);
    let a = area(&mut w, "a");
    entered(&mut w, a);
    (w, a)
}

/// `area` holding a timed effect that ends at its next step.
pub(super) fn due_effect(w: &mut World, area: u32) {
    w.effects_mut(area)
        .expect("the area")
        .push(crate::game::effects::EffectData {
            id: 7,
            duration_type: crate::game::effects::DURATION_TEMPORARY,
            ..Default::default()
        });
}

/// Whether `area` still holds an effect.
pub(super) fn holds_effect(w: &World, area: u32) -> bool {
    !w.effects(area).expect("the area").is_empty()
}

/// One step of the area list (`CCModule::UpdateAreaList` 0x005FE200 -> `CSAreaList::UpdateStep` 0x006FA700): whether an
/// entry was stepped.
pub(super) fn list_step(w: &mut World) -> bool {
    crate::frame::update_step(&mut functions(w).game, &mut Default::default())
}

/// The area list's step cursor (`CSAreaList` +0xC4).
pub(super) fn list_cursor(w: &World) -> usize {
    w.module_lists().area_cursor
}

/// The area of the list made as `CSAreaList::LoadAreas` (0x006FABB0) makes it: under the id asked for it, the save
/// tree's id `saved` where it holds one.
pub(super) fn list_area_made(w: &mut World, tag: &str, saved: Option<u32>) -> u32 {
    let asked = crate::world::transition::area_id_asked(w, tag, saved);
    crate::world::area::add_area_object(w, asked, tag, "", Default::default(), None)
}

/// The id the list's load asks for `tag`'s area, the save tree's `saved` where it holds one.
pub(super) fn area_id_asked(w: &World, tag: &str, saved: Option<u32>) -> Option<u32> {
    crate::world::transition::area_id_asked(w, tag, saved)
}

/// The areas the list's load still builds for an arrival in `arrived`, in the order built.
pub(super) fn areas_to_build(w: &World, arrived: &str) -> Vec<String> {
    crate::world::transition::areas_to_build(w, arrived)
}

/// The areas a transition to `target` lets go, in the order written to the save tree.
pub(super) fn areas_to_let_go(w: &World, target: &str) -> Vec<u32> {
    crate::world::transition::areas_to_let_go(w, target)
}

/// The built area of `tag`, if any.
pub(super) fn area_named(w: &World, tag: &str) -> Option<u32> {
    crate::world::transition::area_named(w, tag)
}

/// `areas` let go with their contents, as the swap's drop and unload let them go (`CSAreaList::~CSAreaList` 0x006FBEE0,
/// `CCArea::DestroyContents` 0x00684760).
pub(super) fn let_go(w: &mut World, areas: &[u32]) {
    let mut gone: Vec<u32> = w
        .ids()
        .into_iter()
        .filter(|id| w.place(*id).is_some_and(|o| areas.contains(&o.area)))
        .collect();
    gone.extend(areas);
    w.unload(&gone);
}

/// The current list's entries' area tags.
pub(super) fn list_entries(w: &World) -> Vec<String> {
    w.current_list_entries().into_iter().map(str::to_owned).collect()
}

/// An Area_List element of a list's file: its Area_Name and Area_ID where it has them.
pub(super) fn element(name: Option<&str>, id: Option<u32>) -> (Option<String>, Option<u32>) {
    (name.map(str::to_owned), id)
}

/// A list's file read (`CSAreaList::ReadAreas` 0x006FBFF0) with the save tree's tags `tags` (the lowered name to the
/// tree's tag): each entry's (area, Area_ID, list).
pub(super) fn read_areas(
    elements: &[(Option<String>, Option<u32>)],
    tags: impl Fn(&str) -> Option<String>,
) -> Vec<(String, Option<u32>, String)> {
    crate::world::transition::read_areas("l", elements, tags)
        .into_iter()
        .map(|e| (e.area, e.id, e.list))
        .collect()
}

/// The list "l" read anew from `elements` (the module's read of its file), replacing what it held.
pub(super) fn list_read(w: &mut World, elements: &[(Option<String>, Option<u32>)]) {
    w.module_lists_mut().list_order =
        crate::world::transition::ListOrder(crate::world::transition::read_areas("l", elements, |_| None));
}
