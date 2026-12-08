use super::{NO_OBJECT, Save, fmt};
use crate::save::{SavedCreature, SavedItem};
use std::collections::HashSet;

pub(super) const OBJECT_IDS: std::ops::Range<u32> = 1..0x3FFF_FFFF;

/// Tracks the highest object id and allocates fresh ids for newly created objects (`id == 0`).
pub(super) struct IdAlloc {
    pub(super) last_id: u32,
    pub(super) allocated: u32,
}

impl IdAlloc {
    fn bump(last_id: &mut u32, id: u32) {
        if id != 0 && id != NO_OBJECT && OBJECT_IDS.contains(&id) {
            *last_id = (*last_id).max(id);
        }
    }

    fn scan_items(last_id: &mut u32, items: &[SavedItem]) {
        for i in items {
            Self::bump(last_id, i.id);
        }
    }

    fn scan_creature(last_id: &mut u32, c: &SavedCreature) {
        Self::bump(last_id, c.id);
        Self::scan_items(last_id, &c.equipment);
        Self::scan_items(last_id, &c.backpack);
        Self::scan_items(last_id, &c.plot_items);
    }

    pub(super) fn new(save: &Save, base: &fmt::Save) -> Self {
        let mut last_id = save.last_object_id.max(base.last_object_id());
        Self::scan_creature(&mut last_id, &save.hero);
        for c in &save.party.pool {
            Self::scan_creature(&mut last_id, c);
        }
        Self::scan_items(&mut last_id, &save.party.backpack);
        Self::scan_items(&mut last_id, &save.party.plot_items);
        for a in &save.areas {
            Self::bump(&mut last_id, a.id);
            for c in &a.creatures {
                Self::scan_creature(&mut last_id, c);
            }
            for p in &a.placeables {
                Self::bump(&mut last_id, p.id);
                Self::scan_items(&mut last_id, &p.items);
            }
            for t in &a.triggers {
                Self::bump(&mut last_id, t.id);
            }
            for w in &a.waypoints {
                Self::bump(&mut last_id, w.id);
            }
            for s in &a.stores {
                Self::bump(&mut last_id, s.id);
                Self::scan_items(&mut last_id, &s.items);
            }
            for s in &a.sound_objects {
                Self::bump(&mut last_id, s.id);
            }
            for e in &a.aoe_objects {
                Self::bump(&mut last_id, e.id);
            }
        }
        Self { last_id, allocated: 0 }
    }

    pub(super) fn next(&mut self) -> u32 {
        self.last_id = self.last_id.saturating_add(1);
        self.allocated += 1;
        self.last_id
    }
}

fn visit_id(seen: &mut HashSet<u32>, dups: &mut Vec<u32>, id: Option<u32>) {
    if let Some(id) = id
        && id != 0
        && id != NO_OBJECT
        && !seen.insert(id)
        && !dups.contains(&id)
    {
        dups.push(id);
    }
}

fn visit_item_ids(seen: &mut HashSet<u32>, dups: &mut Vec<u32>, items: &[fmt::item::SavedItem]) {
    for i in items {
        visit_id(seen, dups, i.id);
    }
}

fn visit_creature_ids(seen: &mut HashSet<u32>, dups: &mut Vec<u32>, c: &fmt::creature::SavedCreature) {
    visit_id(seen, dups, c.id);
    if let Some(eq) = &c.equipment {
        visit_item_ids(seen, dups, eq);
    }
    if let Some(bp) = &c.backpack {
        visit_item_ids(seen, dups, bp);
    }
    if let Some(pi) = &c.plot_items {
        visit_item_ids(seen, dups, pi);
    }
}

pub(super) fn collect_duplicate_ids(save: &fmt::Save) -> Vec<u32> {
    let mut seen = HashSet::new();
    let mut dups = Vec::new();
    if let Some(h) = &save.hero {
        visit_creature_ids(&mut seen, &mut dups, h);
    }
    if let Some(p) = &save.party {
        for c in &p.pool {
            visit_creature_ids(&mut seen, &mut dups, c);
        }
        if let Some(bp) = &p.backpack {
            visit_item_ids(&mut seen, &mut dups, bp);
        }
        if let Some(pi) = &p.plot_items {
            visit_item_ids(&mut seen, &mut dups, pi);
        }
    }
    for a in &save.areas {
        for c in &a.creatures {
            visit_creature_ids(&mut seen, &mut dups, c);
        }
        for p in &a.placeables {
            visit_id(&mut seen, &mut dups, p.id);
            visit_item_ids(&mut seen, &mut dups, &p.items);
        }
        for s in &a.stores {
            visit_item_ids(&mut seen, &mut dups, &s.items);
        }
    }
    dups
}
