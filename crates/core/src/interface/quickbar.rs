//! The quickbars: a party member's slots, what a slot holds and whether it can be used, and the scripts' commands on
//! them.

use crate::vm::functions::Functions;
use crate::vm::machine::Machine;
use crate::vm::value::{OBJECT_INVALID, Value};
use crate::world::ObjectType;
use std::collections::HashMap;

/// Functions of systems Paragon does not have, by number and argument count: their arguments
/// taken, nothing done, nothing returned.
/// A creature's quickbars as its stats' party data keeps them (DAOLib dev/script_commands/inventory.md, SetQuickslot 748 to
/// LockQuickslotBar 329): five bars of 50 slots, each an ability and the item it is used from (OBJECT_INVALID for none),
/// the current bar (+0x1B0) and the lock (the party data's own attribute).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Quickbar {
    /// (bar, slot) to the slot's one record.
    pub slots: HashMap<(i32, i32), QuickSlot>,
    pub current: i32,
    pub locked: bool,
}

impl Quickbar {
    /// `CreatureAbilities::HasQuickslotFor` (0x0062ACA0): whether the CURRENT bar has a slot of `ability` (a call by
    /// `SetQuickslot`'s first-free search, 0x0071F32D) that is for the item tag given, an empty tag matching any slot of the
    /// ability, a given one the slot's tag, compared exactly (the exe's wide-string `==`, case-sensitive).
    pub fn has_quickslot_for(&self, ability: i32, tag: &str) -> bool {
        self.slots
            .iter()
            .any(|(&(bar, _), s)| bar == self.current && s.ability == ability && (tag.is_empty() || s.tag == tag))
    }
}

/// A quickbar slot, the GUI ability record's one record (DAOLib dev/GUI.md, "The quickbar: ... a slot's item"): its
/// ability, the item it is used from by object id (`SourceItem` +0xB8), and an item slot's copies of that item's tag
/// (+0xC8) and template (+0x118). 0x0062D760 rewrites the copies only while the item exists, so a gone item's stay and
/// its id is kept; the icon (+0x140) and name (+0xF0) the record also copies are the template's (its .uti), read by the
/// interface from `template`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuickSlot {
    pub ability: i32,
    /// `OBJECT_INVALID` for none, or for a loaded slot whose item was not found.
    pub item: u32,
    /// Empty for an ability not an item's.
    pub tag: String,
    pub template: String,
    /// Whether the slot is written with its number: a slot loaded without one (keyed by its index in its list, as the
    /// load 0x0062C3D0 keys it; DAOLib #248) is written back without one; a slot made here always has one, as the
    /// game's writer 0x0062B1E0 writes it.
    pub numbered: bool,
}

impl QuickSlot {
    /// A slot of `ability` used from no item.
    pub fn ability(ability: i32) -> Self {
        Self {
            ability,
            item: OBJECT_INVALID,
            tag: String::new(),
            template: String::new(),
            numbered: true,
        }
    }

    /// Whether the slot is an item's (it has its item's copies), the item there or gone.
    pub fn is_item(&self) -> bool {
        !self.tag.is_empty()
    }
}

/// Whether the slot `slot` of `o`'s current bar may be used now, as the quickbar's refresh asks it (0x0071D1B0 for one
/// record, stepped round-robin by 0x0071D4A0; DAOLib dev/GUI.md, "Which slots are usable"): `CanUseAbility` for the
/// slot's ability with the slot's own tag (the record's +4, pushed as the tag by 0x0071D1B0;
/// [`crate::combat::ability::can_use_ability`], whose order is the exe's). Err is the reason the record keeps at +0x64 (a
/// talk-table id; none where nothing was written, such as a cooldown with no stray reason of the conditions); an empty
/// slot, or a creature without bars, answers Err(None). A usable slot's record keeps a stray reason too, which nothing
/// shows for a usable slot, so Ok carries none. `conjuring` is the ability the creature's use is conjuring (the host's).
pub fn quickslot_usable(
    f: &mut crate::vm::functions::Functions<'_>,
    o: u32,
    slot: i32,
    conjuring: Option<i32>,
) -> Result<(), Option<i32>> {
    let bar = f.world.interface.quickbars.get(&o).ok_or(None)?;
    let s = bar.slots.get(&(bar.current, slot)).ok_or(None)?;
    if s.ability == 0 {
        return Err(None);
    }
    let (ability, tag) = (s.ability, s.tag.clone());
    crate::combat::ability::can_use_ability(f, o, ability, &tag, conjuring)
        .map(|_| ())
        .map_err(|r| r.reason)
}

/// Whether a creature has the party's per-member data (`CCCreatureStats`+0x1B4: its quickbars, and what IsAbilityAvailable
/// asks for): made when it joins the pool (0x0071CCD0 from `CCParty` 0x0063A020, DAOLib dev/script_commands/inventory.md
/// and stats.md), and kept after, as its quickbars here (whether leaving the pool deletes it was not read).
pub(crate) fn has_party_data(world: &crate::world::World, o: u32) -> bool {
    world.get(o).is_some_and(|c| c.kind == ObjectType::Creature)
        && (world.interface.quickbars.contains_key(&o) || crate::party::in_pool(world, o))
}

/// SetQuickslot's rule (CCCreatureStats 0x0071F230), the script command's (748, 0x0066B690) and the interface's
/// (`GUI.SelectedChar.SetQuickslot`, CCCreature::HandleMessage(SetQuickslotMessage) 0x006A74B0, reached from `GameModeExplore::HandleMessage_SetQuickslotMessage` 0x0070BE30) alike: on the creature's
/// current bar, `slot` (-1 the first free: `CreatureAbilities::NextFreeQuickslot` 0x0062AD80, the smallest slot at or above
/// the start that the bar does not hold) holds `ability`, used from the item of `tag` in its backpack (empty: none).
pub fn set_quickslot(
    world: &mut crate::world::World,
    data: Option<&dyn crate::world::game::Data>,
    o: u32,
    slot: i32,
    ability: i32,
    tag: &str,
) {
    // A tag finds the item in the creature's backpack (0x006A6400, by ability and tag); none, nothing.
    let item = if tag.is_empty() || ability == 0 {
        OBJECT_INVALID
    } else {
        // `CCCreature::FindAbilityItem` (0x006A6400, called by 0x0071F230): the first item of the ability whose tag matches
        // without case, else the first item of the ability. The script command (0x0066B690) passes no template, so a tag with
        // no such item is a slot not set (0x0071F2D7: no template, nothing).
        let of_ability = |i: &&u32| {
            world
                .get(**i)
                .is_some_and(|i| i.item.as_ref().is_some_and(|d| d.ability == ability))
        };
        let pack = world.backpack(o);
        let found = pack
            .iter()
            .filter(of_ability)
            .find(|&&i| world.get(i).is_some_and(|i| i.tag.eq_ignore_ascii_case(tag)))
            .or_else(|| pack.iter().find(of_ability))
            .copied();
        match found {
            Some(i) => i,
            None => return,
        }
    };
    // abi_base's UseType 3 (passive) is refused; AbilityType 3 (a skill) is put from slot 9.
    let int = |c: &str| data.and_then(|d| d.m2da_int(1, c, ability, "")).unwrap_or(0);
    let (passive, skill) = (int("UseType") == 3, int("AbilityType") == 3);
    // The item's copies (none for an ability not an item's).
    let mut record = QuickSlot::ability(ability);
    if let Some(i) = (item != OBJECT_INVALID).then(|| world.get(item)).flatten() {
        // The slot keeps the tag as given (the entry's string is the argument, 0x0071F458), which `has_quickslot_for` compares
        // exactly; the template is the found item's (0x0071F2C0).
        record.tag = tag.to_owned();
        record.template = i.resref.clone();
    }
    record.item = item;
    let Some(bar) = party_quickbar(world, o) else { return };
    let current = bar.current;
    if ability == 0 {
        // Ability 0 empties the slot (0x0062C0F0).
        bar.slots.remove(&(current, slot));
        return;
    }
    if passive {
        return;
    }
    let slot = if slot == -1 {
        // Nothing if the bar holds the ability (for that item's tag) already, else the first free slot.
        if bar.has_quickslot_for(ability, tag) {
            return;
        }
        let from = if skill { 9 } else { 0 };
        match (from..QUICKSLOTS).find(|s| !bar.slots.contains_key(&(current, *s))) {
            Some(s) => s,
            None => return,
        }
    } else if slot as u32 >= QUICKSLOTS as u32 {
        return;
    } else {
        slot
    };
    bar.slots.insert((current, slot), record);
}

/// A creature's quickbars, where it has them (`has_party_data`).
fn party_quickbar(world: &mut crate::world::World, o: u32) -> Option<&mut Quickbar> {
    if !has_party_data(world, o) {
        return None;
    }
    Some(world.interface.quickbars.entry(o).or_default())
}

/// `CreatureAbilities::RemoveQuickslotsFor` (0x0062BFA0), which `PartyData::RemoveAbility` (0x0062CF60) runs for an ability lost: in
/// the creature's CURRENT bar (+0x1B0) only, each slot whose instance is `ability` (and, given a tag, an item ability of that tag)
/// is emptied. A creature without party data has no bars to clear.
pub fn remove_quickslots_for(world: &mut crate::world::World, o: u32, ability: i32, tag: Option<&str>) {
    let Some(bar) = party_quickbar(world, o) else { return };
    let current = bar.current;
    bar.slots
        .retain(|&(b, _), s| b != current || s.ability != ability || tag.is_some_and(|t| s.tag != t));
}

/// The bars and the slots in each (party data +0x14C + 20 x bar, `jge 5`; a slot above 49 refused).
pub const QUICKBARS: i32 = 5;
pub const QUICKSLOTS: i32 = 50;

impl Functions<'_> {
    /// An interface, sound or meta function by its number (one `arity` lists).
    /// A creature's quickbars, where it has them (`has_party_data`).
    fn quickbar(&mut self, o: u32) -> Option<&mut Quickbar> {
        if !has_party_data(self.world, o) {
            return None;
        }
        Some(self.world.interface.quickbars.entry(o).or_default())
    }

    /// SetQuickslot (748), GetQuickslot (330), SetQuickslotBar (328) and LockQuickslotBar (329), as DAOLib
    /// dev/script_commands/inventory.md reads them; a creature that never joined the pool (no party data) is ignored.
    pub(super) fn quickslot_command(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        match command {
            748 => {
                // SetQuickslot (0x0066B690 to CCCreatureStats 0x0071F230): object, slot, ability, the item's tag.
                let o = m.pop_object()?;
                let slot = m.pop_int()?;
                let ability = m.pop_int()?;
                let tag = m.pop_string()?;
                set_quickslot(self.world, self.data, o, slot, ability, &tag);
            }
            330 => {
                // GetQuickslot (0x0066B800, ForScript_GetQuickslot 0x0071C620): the current bar's ability, 0 if none.
                let o = m.pop_object()?;
                let slot = m.pop_int()?;
                let ability = self
                    .quickbar(o)
                    .and_then(|b| b.slots.get(&(b.current, slot)).map(|v| v.ability))
                    .unwrap_or(0);
                m.push(Value::Int(ability));
            }
            328 => {
                // SetQuickslotBar (0x0066BE50 case 0x148, 0x00719AE0): the current bar, when it differs and is below 5
                // (a signed test: a negative bar is stored).
                let o = m.pop_object()?;
                let n = m.pop_int()?;
                if let Some(b) = self.quickbar(o)
                    && n != b.current
                    && n < QUICKBARS
                {
                    b.current = n;
                }
            }
            _ => {
                // LockQuickslotBar (0x0066BE50 case 0x149, 0x00719AC0): locked when bLock > 0.
                let o = m.pop_object()?;
                let lock = m.pop_int()?;
                if let Some(b) = self.quickbar(o) {
                    b.locked = lock > 0;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bar already holding an ability does not take it again: for no item tag any slot of the ability counts, for a tag
    /// only a slot of that tag does, and only the current bar is looked in (`CreatureAbilities::HasQuickslotFor`
    /// 0x0062ACA0).
    #[test]
    fn a_bar_holding_the_ability_for_that_item_is_not_given_it_twice() {
        let mut bar = Quickbar::default();
        let mut potion = QuickSlot::ability(7);
        potion.tag = "gen_im_potion".into();
        bar.slots.insert((0, 3), potion);
        bar.slots.insert((1, 0), QuickSlot::ability(9));
        assert!(bar.has_quickslot_for(7, ""), "no tag: any slot of the ability");
        assert!(bar.has_quickslot_for(7, "gen_im_potion"));
        assert!(!bar.has_quickslot_for(7, "GEN_IM_POTION"), "the tag compare is exact");
        assert!(
            !bar.has_quickslot_for(7, "gen_im_other"),
            "another item's slot is not this item's"
        );
        assert!(!bar.has_quickslot_for(9, ""), "the other bar is not the current one");
    }
}
