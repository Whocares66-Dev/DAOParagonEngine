use paragon_assets::save::{Save, SavedCreature, SavedItem};

fn clear_default_tag(tag: &mut String, template: &str) {
    if *tag == template {
        tag.clear();
    }
}

fn item_quirks(items: &mut [SavedItem]) {
    for i in items {
        clear_default_tag(&mut i.tag, &i.template);
    }
}

fn creature_quirks(c: &mut SavedCreature, deactivating: &dyn Fn(u32) -> bool) {
    clear_default_tag(&mut c.tag, &c.template);
    c.active = c.active && !deactivating(c.id);
    item_quirks(&mut c.equipment);
    item_quirks(&mut c.backpack);
    item_quirks(&mut c.plot_items);
}

/// The engine's write quirks over the model: Tag "" when it equals the template, Active && !deactivating (the
/// exe's 0x00697EE0: an object about to deactivate is saved inactive). `deactivating` says whether an object (by id)
/// has a deactivation pending.
///
/// ObjectLoopingAnimation (0x3F80, the base's +0x140, `CCObject::SaveToStruct` 0x00697FB2 to 0x00697FF2), which
/// DAOLib's native writer does not carry, is written over its file by paragon-data's `write_looping_animations` from
/// the model's (the capture's `LoopingNow`, #571).
///
/// Left of `CCObject::SaveToStruct` (0x00697EE0):
/// - The event script's set byte (+0x288, 0x006980ED): the script is written whether set over the template's or not,
///   and a load leaves one equal to the script the object has (`CCObject::LoadFromStruct` 0x0069919B).
/// - The branch that writes no commands and a blank action queue (0x006982F7 to 0x0069834D), taken where the loading
///   state's task (+0x70, which `GameModeLoadingState::Begin` 0x006C50B0 zeroes) is 0: a save's objects are written by
///   `GameModeLoading::Worker` (0x006C6520) under its tasks 2 to 5, never 0.
/// - A pending deactivation on a trigger or a waypoint: +0x421 is set by a move or an animation, which neither has.
pub fn quirks(save: &mut Save, deactivating: &dyn Fn(u32) -> bool) {
    creature_quirks(&mut save.hero, deactivating);
    for c in &mut save.party.pool {
        creature_quirks(c, deactivating);
    }
    item_quirks(&mut save.party.backpack);
    item_quirks(&mut save.party.plot_items);
    for a in &mut save.areas {
        for c in &mut a.creatures {
            creature_quirks(c, deactivating);
        }
        for p in &mut a.placeables {
            clear_default_tag(&mut p.tag, &p.template);
            p.active = p.active && !deactivating(p.id);
            item_quirks(&mut p.items);
        }
        for t in &mut a.triggers {
            clear_default_tag(&mut t.tag, &t.template);
        }
        for s in &mut a.stores {
            clear_default_tag(&mut s.tag, &s.template);
            item_quirks(&mut s.items);
        }
    }
}

/// The save's areas held whole, so that the quirks reach them: the areas the model reads from the base file are
/// taken in, each once.
pub(crate) fn with_areas(save: &mut Save) {
    let held = save.areas.len();
    for tag in &save.area_tags {
        if !save.areas[..held].iter().any(|a| a.tag.eq_ignore_ascii_case(tag))
            && let Some(a) = save.area(tag)
        {
            save.areas.push(a);
        }
    }
}
