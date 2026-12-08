use super::{QUICKBARS, QuickSlot, Quickbar};
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;

/// A slot as a save's quick bar lists hold it: its ability, its item's tag and template (empty for an ability not an
/// item's), its slot number (none for a slot saved without one, DAOLib #248) and its bar (0 to 4: the list it is in,
/// SavegameQuickslots and SavegameQuickslots1 to 4).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SavedQuickslot {
    pub ability: i32,
    pub item_tag: String,
    pub template: String,
    pub number: Option<i32>,
    pub bar: i32,
}

/// A party member's quick bars as the stats' load puts them (`CreatureAbilities::LoadQuickbars` 0x0062C3D0, read for
/// #196): each of the five lists is its bar, each slot keyed by its SavegameQuickslotNumber (the writer 0x0062B1E0
/// always writes it; the load takes the list index where it is absent) and kept the first where two share a key (the
/// map's insert); the bar shown (SavegameCurentQbar) where below 5, and the lock. A slot used from an item names the
/// item by tag and template: the slot keeps them as its copies, and its item is the one of that tag in the backpack
/// (the GUI ability record found by tag, 0x0062A300), or none where it is gone, the slot kept and greyed
/// (CanUseAbility's 244342; DAOLib dev/GUI.md, "The quickbar: ... a slot's item"). The party data's auto level-up
/// (16329) is read by the same load.
pub fn load_quickbars(
    world: &mut World,
    id: u32,
    slots: &[SavedQuickslot],
    current: i32,
    locked: bool,
    auto_level_up: i32,
) {
    let mut bar = Quickbar::default();
    // A slot without a number is keyed by its index in its bar's list (0x0062C3D0; DAOLib #248, dev/GUI.md:1714).
    let mut index = [0; QUICKBARS as usize];
    for q in slots {
        if !(0..QUICKBARS).contains(&q.bar) {
            continue;
        }
        let place = &mut index[q.bar as usize];
        let at = *place;
        // The index advances for every element, an ability-less one too (0x0062C3D0: `index` is the loop's counter).
        *place += 1;
        // An element whose ability (0x3fb7) is 0 makes no entry (0x0062C486: `if (iVar4 != 0)`).
        if q.ability == 0 {
            continue;
        }
        let key = (q.bar, q.number.unwrap_or(at));
        if bar.slots.contains_key(&key) {
            continue;
        }
        let mut slot = QuickSlot::ability(q.ability);
        // The tag (0x3fb8) is always assigned and the template (0x3fbf) always set lowercased, whether or not the tag
        // is empty (0x0062C3D0, CResRef::SetFromWideCString at 0x0062C486 on).
        slot.tag = q.item_tag.clone();
        slot.template = q.template.to_ascii_lowercase();
        if !q.item_tag.is_empty() {
            let found = world
                .backpack(id)
                .iter()
                .copied()
                .find(|&i| world.get(i).is_some_and(|o| o.tag.eq_ignore_ascii_case(&q.item_tag)));
            slot.item = found.unwrap_or(OBJECT_INVALID);
        }
        bar.slots.insert(key, slot);
    }
    // SavegameCurentQbar is taken where below 5 (a signed test, as SetQuickslotBar's).
    if current < QUICKBARS {
        bar.current = current;
    }
    bar.locked = locked;
    world.interface_mut().quickbars.insert(id, bar);
    // The party data's auto level-up (16329, read as a signed byte by `LoadQuickbars` 0x0062C3D0 and set on +0x30): 0,
    // 1 or 2 (forced), what GetAutoLevelUp answers and the level-up screen reads.
    world.interface_mut().auto_level_up.insert(id, auto_level_up);
}

/// A creature's quick bars as the writer 0x0062B1E0 puts them: per bar its list (SavegameQuickslots, then 1 to 4), each
/// slot its ability, its item's tag and template (an item used from: the slot's copies, kept when the item is gone;
/// DAOLib dev/GUI.md, "The quickbar: ... a slot's item"), and its slot number (the bar's map key, always written), in
/// slot order. Empty for a creature without party data.
pub fn save_quickbars(world: &World, id: u32) -> Vec<SavedQuickslot> {
    let Some(bars) = world.interface().quickbars.get(&id) else {
        return Vec::new();
    };
    bars.slots
        .iter()
        .map(|(&(bar, number), s)| {
            // The copies, rewritten from the item while it exists (0x0062D760).
            let live = s.is_item().then(|| world.get(s.item)).flatten();
            SavedQuickslot {
                ability: s.ability,
                item_tag: live.map_or_else(|| s.tag.clone(), |i| i.tag.clone()),
                template: live.map_or_else(|| s.template.clone(), |i| i.resref.clone()),
                // The key (node+0xC) of every slot, a slot loaded without a number too, which the load keyed by its
                // index in its list (0x0062B1E0 at 0x0062B36C writes it whenever the struct has the field, as it does).
                number: Some(number),
                bar,
            }
        })
        .collect()
}

/// What `CreatureAbilities::SaveQuickbars` (0x0062B1E0) writes on the creature's struct beside its bars' lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SavedQuickbarState {
    /// The bar shown (0x3FBD, +0x1B0; 0x0062B407).
    pub current: i32,
    /// The lock (0x3FBE; 0x0062B434).
    pub locked: bool,
    /// The auto level-up (0x3FC9, +0x30, written as a signed byte; 0x0062B461).
    pub auto_level_up: i32,
}

/// The bar shown, the lock and the auto level-up as `CreatureAbilities::SaveQuickbars` (0x0062B1E0,
/// 0x0062B3F3..0x0062B476) writes them; none for a creature without party data, which writes no quick bar
/// (`SaveToStruct` tests +0x1B4 at 0x0071BCC7).
pub fn save_quickbars_state(world: &World, id: u32) -> Option<SavedQuickbarState> {
    let bar = world.interface().quickbars.get(&id)?;
    Some(SavedQuickbarState {
        current: bar.current,
        locked: bar.locked,
        auto_level_up: world.interface().auto_level_up.get(&id).copied().unwrap_or(0),
    })
}
