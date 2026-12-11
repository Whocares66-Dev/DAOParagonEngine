use paragon_formats::save::{Save, SavedCreature, SavedItem};

fn clear_default_tag(tag: &mut Option<String>, template: Option<&String>) {
    if let (Some(t), Some(tmpl)) = (tag.as_mut(), template)
        && t == tmpl
    {
        t.clear();
    }
}

fn item_quirks(items: &mut [SavedItem]) {
    for i in items {
        clear_default_tag(&mut i.tag, i.template.as_ref());
    }
}

fn creature_quirks(c: &mut SavedCreature, deactivating: &dyn Fn(u32) -> bool) {
    clear_default_tag(&mut c.tag, c.template.as_ref());
    if let Some(active) = &mut c.active {
        *active = *active && !deactivating(c.id.unwrap_or(0));
    }
    if let Some(eq) = &mut c.equipment {
        item_quirks(eq);
    }
    if let Some(bp) = &mut c.backpack {
        item_quirks(bp);
    }
    if let Some(pi) = &mut c.plot_items {
        item_quirks(pi);
    }
}

/// The engine's write quirks over the model: Tag "" when it equals the template, Active && !deactivating (the
/// exe's 0x00697EE0: an object about to deactivate is saved inactive). `deactivating` says whether an object (by id)
/// has a deactivation pending.
///
/// ObjectLoopingAnimation (0x3F80, the base's +0x140, `CCObject::SaveToStruct` 0x00697FB2 to 0x00697FF2) is carried
/// directly on [`SavedCreature::looping_animation`] (populated by `LoopingNow`, #571).
///
/// Left of `CCObject::SaveToStruct` (0x00697EE0):
/// - The event script's set byte (+0x288, 0x006980ED): the script is written whether set over the template's or not,
///   and a load leaves one equal to the script the object has (`CCObject::LoadFromStruct` 0x0069919B).
/// - The branch that writes no commands and a blank action queue (0x006982F7 to 0x0069834D), taken where the loading
///   state's task (+0x70, which `GameModeLoadingState::Begin` 0x006C50B0 zeroes) is 0: a save's objects are written by
///   `GameModeLoading::Worker` (0x006C6520) under its tasks 2 to 5, never 0.
/// - A pending deactivation on a trigger or a waypoint: +0x421 is set by a move or an animation, which neither has.
pub fn quirks(save: &mut Save, deactivating: &dyn Fn(u32) -> bool) {
    if let Some(hero) = &mut save.hero {
        creature_quirks(hero, deactivating);
    }
    if let Some(party) = &mut save.party {
        for c in &mut party.pool {
            creature_quirks(c, deactivating);
        }
        if let Some(bp) = &mut party.backpack {
            item_quirks(bp);
        }
        if let Some(pi) = &mut party.plot_items {
            item_quirks(pi);
        }
    }
    for a in &mut save.areas {
        for c in &mut a.creatures {
            creature_quirks(c, deactivating);
        }
        for p in &mut a.placeables {
            clear_default_tag(&mut p.tag, p.template.as_ref());
            if let Some(active) = &mut p.active {
                *active = *active && !deactivating(p.id.unwrap_or(0));
            }
            item_quirks(&mut p.items);
        }
        for t in &mut a.triggers {
            clear_default_tag(&mut t.tag, t.template.as_ref());
        }
        for s in &mut a.stores {
            clear_default_tag(&mut s.tag, s.template.as_ref());
            item_quirks(&mut s.items);
        }
    }
}
