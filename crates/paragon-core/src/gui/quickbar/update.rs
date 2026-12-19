use super::{ErrorKey, QUICKSLOTS, has_party_data, refresh_queued_abilities};
use crate::game::Game;
use crate::game::combat::is_creature;
use crate::game::party::membership;
use crate::tables::abi_base;
use crate::world::World;

// Item restrictions can run scripts that change slots or membership during the pass.
enum Snapshot<T, const N: usize> {
    Inline([T; N], usize),
    Overflow(Vec<T>),
}

impl<T: Copy + Default, const N: usize> Snapshot<T, N> {
    fn new(mut items: impl Iterator<Item = T>) -> Self {
        let mut inline = [T::default(); N];
        for (index, slot) in inline.iter_mut().enumerate() {
            let Some(item) = items.next() else {
                return Self::Inline(inline, index);
            };
            *slot = item;
        }
        match items.next() {
            Some(first) => {
                let mut overflow = Vec::with_capacity((N * 2).max(N + 1 + items.size_hint().0));
                overflow.extend_from_slice(&inline);
                overflow.push(first);
                overflow.extend(items);
                Self::Overflow(overflow)
            }
            None => Self::Inline(inline, N),
        }
    }

    fn as_mut_slice(&mut self) -> &mut [T] {
        match self {
            Self::Inline(items, len) => &mut items[..*len],
            Self::Overflow(items) => items,
        }
    }
}

// CanUseAbility can run item scripts, so the tag must survive changes to the slot in the world.
struct SlotTag {
    inline: [u8; 64],
    overflow: String,
}

impl SlotTag {
    fn new() -> Self {
        Self {
            inline: [0; 64],
            overflow: String::new(),
        }
    }

    fn copy(&mut self, tag: &str) -> &str {
        if tag.is_empty() {
            return "";
        }
        if let Some(bytes) = self.inline.get_mut(..tag.len()) {
            bytes.copy_from_slice(tag.as_bytes());
            return str::from_utf8(bytes).expect("copied from a string");
        }
        self.overflow.clear();
        self.overflow.push_str(tag);
        &self.overflow
    }
}

/// Whether the slot `slot` of `o`'s current bar may be used now, as the quickbar's refresh asks it (0x0071D1B0 for one
/// record, stepped round-robin by 0x0071D4A0; DAOLib dev/GUI.md, "Which slots are usable"): `CanUseAbility` for the
/// slot's ability with the slot's own tag (the record's +4, pushed as the tag by 0x0071D1B0;
/// [`crate::game::abilities::gate::can_use_ability`], whose order is the exe's). Err is the reason the record keeps at
/// +0x64 (a talk-table id; none where nothing was written, such as a cooldown with no stray reason of the conditions);
/// an empty slot, or a creature without bars, answers Err(None). A usable slot's record keeps a stray reason too, which
/// nothing shows for a usable slot, so Ok carries none.
pub fn quickslot_usable(f: &mut Game<'_>, o: u32, slot: i32) -> Result<(), Option<i32>> {
    let bar = f.world.interface().quickbars.get(&o).ok_or(None)?;
    let s = bar.slots.get(&(bar.current, slot)).ok_or(None)?;
    if s.ability == 0 {
        return Err(None);
    }
    let mut tag = SlotTag::new();
    let (ability, tag) = (s.ability, tag.copy(&s.tag));
    crate::game::abilities::gate::can_use_ability(f, o, ability, Some(tag))
        .map(|_| ())
        .map_err(|r| r.reason)
}

/// `AbilityChains::RebuildMovieQuickSlots` (0x0062E680, through `CCCreatureStats::RebuildQuickbar` 0x00719AB0, which
/// `SetSelectedChar` 0x0060C830, the SetQuickslot message's handler 0x006A74B0 and the creature's per-frame
/// `RefreshIsInParty` 0x006BD4D0 call): only while the party data is dirty (0x0062E688), which it clears (0x0062E7B9),
/// each slot of the current bar with an ability finds its (ability, tag) instance (`FindInstance`) and, where there is
/// none and the slot's resref (+0x20, the template of its item) is not empty (`CResRef::IsNotEmpty` 0x0062E750), makes
/// it (`CreateAbilityInstance` 0x0062D960 with the slot's ability, tag and resref). The instance is made in the list of
/// the ability's type, the item abilities' ([`crate::game::party::item_abilities::create_ability_instance`]), with no
/// source item; a later slot of the same ability and tag finds it. So an item slot without a template and with no
/// instance from the pack never gets one, and the reasons published for it (`PublishQuickslotReasons`) reach nothing.
///
/// Left: `CreateAbilityInstance` makes the instance in the list of any type (`GetInstanceList` 0x00629F90 at
/// 0x0062DA3F), so a spell, talent or skill the creature does not have, in a slot with a resref, would get one too.
/// Only an item's slot has a resref: the script's SetQuickslot passes none (0x0066B690) and `SetQuickslot` (0x0071F230)
/// finds one only for a tag, a save holds the slot's own, and the movie's message gives a slot's `RefTemplate`, which
/// only an item slot has. Those three lists are the creature's own abilities here, not instances, so none is made. Also
/// left: the movie's `QuickSlots` entry n written with the instance or null (the virtual call at 0x0062E796); the tree
/// reads each slot from the bar.
pub fn rebuild_movie_quick_slots(f: &mut Game<'_>, o: u32) {
    let Some(mut keys) = f
        .world
        .interface()
        .quickbars
        .get(&o)
        .filter(|b| b.dirty)
        .map(|bar| Snapshot::<_, { QUICKSLOTS as usize }>::new(bar.current_slots()))
    else {
        return;
    };
    let mut tag = SlotTag::new();
    for &key in keys.as_mut_slice().iter() {
        let s = &f.world.interface().quickbars[&o].slots[&key];
        let ability = s.ability;
        // 0x0062E72D, 0x0062E735: a record with an ability; `FindInstance` at 0x0062E740.
        if ability == 0 || crate::game::combat::ability::find_instance(f.world, f.tables, o, ability, &s.tag).is_some()
        {
            continue;
        }
        let kind = abi_base::ability_type(f.tables, ability).unwrap_or(0);
        // 0x0062E750: the resref not empty; then `CreateAbilityInstance` (0x0062E763), an item ability's in its list.
        if !s.template.is_empty() && kind == crate::game::combat::ability::ITEM_TYPE {
            let tag = tag.copy(&s.tag);
            crate::game::party::item_abilities::create_ability_instance(f.world, o, ability, tag);
        }
    }
    if let Some(bar) = f.world.interface_mut().quickbars.get_mut(&o) {
        bar.dirty = false; // 0x0062E7B9
    }
}

/// `CCCreatureStats::UpdateQuickbarUsable` (0x0071D4A0), one step of the quickbar's usable marks, called by the party's
/// per-frame GUI pass for each member ([`update_quickbars`]) and by an equip, an unequip, a drop, a quickslot set and a
/// weapon-set switch (`CCCreature::Equip` 0x006BC7F0, `Unequip` 0x006B7690, the messages' handlers 0x006A72E0,
/// 0x006A74B0, 0x006AB380):
/// - nothing for a creature without the party's data (+0x1B4, 0x0071D4B4), nor for one that is neither the controlled
///   creature (0x0071D4F3) nor the interface's selected character (0x0071D4F7, 0x0071D50F);
/// - the one slot at the cursor's position in the current bar refreshed (`RefreshQuickslotUsable(0)`);
/// - the cursor moved on while it is below the bar's slot count less one (an unsigned compare, 0x0071D53E: an empty
///   bar's cursor only counts on); else the reasons published (`PublishQuickslotReasons`) and the cursor put back to 0.
///
/// So the marks the movie reads lag behind: a slot's reason is asked once a cycle, and all are shown at its end.
pub fn update_quickbar_usable(f: &mut Game<'_>, o: u32) {
    if !has_party_data(f.world, o) {
        return;
    }
    let controlled = crate::game::party::selection::controlled(f.world.party_state());
    if controlled != o && f.world.interface().selected_char != Some(o) {
        return;
    }
    let cursor = f.world.interface().quickbar_cursor.get(&o).copied().unwrap_or(0);
    let mut tag = SlotTag::new();
    refresh_quickslot_usable(f, o, Some(cursor), &mut tag);
    let count = f
        .world
        .interface()
        .quickbars
        .get(&o)
        .map_or(0, |b| b.current_slots().count()) as u32;
    let next = if cursor < count.wrapping_sub(1) {
        cursor + 1
    } else {
        publish_quickslot_reasons(f, o, &mut tag);
        0
    };
    f.world.interface_mut().quickbar_cursor.insert(o, next);
}

/// Part of `GUI::DragonAgeGUISystem::SetSelectedChar` (0x0060C830), the world's half: the GUI system's `SelectedChar`
/// attribute (+0x15C, set through its slot 0x54 at 0x0060C847) made `creature`, the interface's selected character;
/// then, for a creature the app has (`GetCreatureById` 0x005D58C0, JZ at 0x0060C85E), its stats' quickbar: one step of
/// the usable marks ([`update_quickbar_usable`], 0x0060C873, which the new selection lets through) and the bar's
/// rebuild ([`rebuild_movie_quick_slots`] through `RebuildQuickbar` 0x00719AB0, 0x0060C87A); both do nothing for a
/// creature without the party's data, as an id the app does not have. The third call, `RefreshCreatureAttributes`
/// (0x0071E300, 0x0060C881), keeps nothing here: the stats' attribute mirror is worked out where it is read
/// (perception.rs). The tree's side, the screens' creature, is [`crate::gui::tree::Tree::set_selected_char`], which
/// asks for this ([`crate::gui::tree::Tree::selected_asks`]).
pub fn set_selected_char(game: &mut Game<'_>, creature: u32) {
    game.world.interface_mut().selected_char = Some(creature);
    update_quickbar_usable(game, creature);
    rebuild_movie_quick_slots(game, creature);
}

/// The quickbar part of the creature's client update (slot 0x160, `CCCreature::RefreshIsInParty` 0x006BD4D0), once a
/// frame for every creature whose client update runs this frame ([`crate::world::World::client_secs`]: on
/// `ClientAIMaster`'s list and past the throttle) and gets into its Combatant = 0 block
/// ([`crate::game::creature_update::client_update_combatant_block`]): one step of the usable marks
/// ([`update_quickbar_usable`], CALL 0x006BD6B0), then the bar's rebuild ([`rebuild_movie_quick_slots`], CALL
/// 0x006BD6BE). Both do nothing for a creature without the party's data. So the controlled creature and the selected
/// character, shown, take two steps a frame where the party's GUI pass runs too ([`update_quickbars`]), and one in the
/// modes where it does not. `seconds` is the frame's, asked of the client pass only for whether the creature's update
/// runs.
pub fn update_quickbars_in_client_update(f: &mut Game<'_>, seconds: f32) {
    let world = &*f.world;
    let mut ids = Snapshot::<_, 16>::new(
        world
            .interface()
            .quickbars
            .keys()
            .copied()
            .filter(|&id| is_creature(world, id)),
    );
    let ids = ids.as_mut_slice();
    ids.sort_unstable();
    for &o in ids.iter() {
        if f.world.client_secs(o, seconds).is_some()
            && crate::game::creature_update::client_update_combatant_block(f.world, o)
        {
            update_quickbar_usable(f, o); // CALL 0x006BD6B0
            rebuild_movie_quick_slots(f, o); // CALL 0x006BD6BE
        }
    }
}

/// The quickbar part of `CCParty::UpdateMemberGuiStats` (0x0062FD60, each frame of the explore, combat, GUI and
/// creation modes' updates: `GameModeExplore::Update` 0x00712F90, which `GameModeCombat::Update` 0x0076E6C0 calls,
/// `GameModeGUI` 0x00717FA0, `GameModeCharGen` 0x007193C0): [`update_quickbar_usable`] for each member of the active
/// party in its order, or of the pool while the party is in camp, then its pool member's state
/// ([`crate::game::creature_update::refresh_pool_member_state`]); and the party's purse, told to the module when
/// written (0x0062FE98). The other calls of the pass keep nothing here: the stats' attribute mirror
/// (`RefreshCreatureAttributes` 0x0071E300, CALL 0x0062FE15) is worked out where it is read (perception.rs), the
/// command strings (`RefreshCommandDisplayStrings` 0x006AE550, CALL 0x0062FF67) by the tree's refresh, and the
/// observers of the inventory's attributes (0x0062FE4C, 0x0062FE73, 0x0062FEA6) are the tree's own polling. Last for
/// each member, the uses it has queued mark their abilities pending ([`refresh_queued_abilities`], CALL 0x0062FF80).
/// The pass does not rebuild a bar: only `UpdateQuickbarUsable` is called here (CCParty.cpp:862). The rebuild is the
/// creature's own update's ([`update_quickbars_in_client_update`]), the selected character's set
/// ([`set_selected_char`]) and the SetQuickslot message's.
pub fn update_quickbars(f: &mut Game<'_>) {
    let membership = &f.world.party_state().membership;
    let members = if membership::in_camp(f.world) {
        membership.pool()
    } else {
        membership.active()
    };
    let mut members = Snapshot::<_, 16>::new(members.iter().copied());
    // The once flag of the money event (0x0062FEBB): set at the first member whose purse was written.
    let mut money_told = false;
    for &o in members.as_mut_slice().iter() {
        if f.world.get(o).is_some() {
            update_quickbar_usable(f, o); // CALL 0x0062FE23
            // The pool member's state, whatever the creature's own update does (CALL 0x0062FE2A): the GUI mode, whose
            // world stands still, takes a member's changed effects here.
            crate::game::creature_update::refresh_pool_member_state(f.world, f.tables, o);
            // 0x0062FE98: the Money attribute's change byte, cleared as it is tested; the event once per pass.
            if crate::game::party::member_gui_stats::take_money_changed(f.world, o) && !money_told {
                money_told = true;
                crate::game::party::member_gui_stats::announce_money(f.world, o);
            }
            refresh_queued_abilities(f, o); // CALL 0x0062FF80
        }
    }
}

/// `CCCreatureStats::RefreshQuickslotUsable(all)` (0x0071D1B0): each record of the current bar (`Some(at)`: only the
/// one at that position) asked `CanUseAbility` with its ability and tag, a reason of -1 before the ask; the reason kept
/// (+0x64) and the record marked changed where it differs from the one kept before (+0x68). Whether it may be used is
/// not kept: the reason is what is shown.
fn refresh_quickslot_usable(game: &mut Game<'_>, o: u32, at: Option<u32>, tag: &mut SlotTag) {
    let Some(bar) = game.world.interface().quickbars.get(&o) else {
        return;
    };
    if let Some(index) = at {
        let key = bar.current_slots().nth(index as usize);
        if let Some(key) = key {
            refresh_slot_reason(game, o, key, tag);
        }
    } else {
        let mut keys = Snapshot::<_, { QUICKSLOTS as usize }>::new(bar.current_slots());
        for &key in keys.as_mut_slice().iter() {
            refresh_slot_reason(game, o, key, tag);
        }
    }
}

fn refresh_slot_reason(f: &mut Game<'_>, o: u32, key: (i32, i32), tag: &mut SlotTag) {
    let Some(slot) = f.world.interface().quickbars[&o].slots.get(&key) else {
        return;
    };
    let ability = slot.ability;
    let reason = if ability == 0 {
        -1
    } else {
        let tag = tag.copy(&slot.tag);
        crate::game::abilities::gate::can_use_ability(f, o, ability, Some(tag))
            .unwrap_or_else(|refusal| refusal.reason)
            .unwrap_or(-1)
    };
    if let Some(slot) = f
        .world
        .interface_mut()
        .quickbars
        .get_mut(&o)
        .and_then(|bar| bar.slots.get_mut(&key))
    {
        slot.changed = slot.reason != reason;
        slot.reason = reason;
    }
}

/// `CCCreatureStats::PublishQuickslotReasons` (0x0071D2B0): where any record of the current bar is marked changed, all
/// are refreshed first (`RefreshQuickslotUsable(1)` at 0x0071D369); then each record's reason is set on its ability
/// instance (`SetInstanceError` 0x0062AFD0), in the bar's order, so of two records of one instance the later's stands.
fn publish_quickslot_reasons(f: &mut Game<'_>, o: u32, tag: &mut SlotTag) {
    let Some(bar) = f.world.interface().quickbars.get(&o) else {
        return;
    };
    if bar.current_slots().any(|k| bar.slots[&k].changed) {
        refresh_quickslot_usable(f, o, None, tag);
    }
    let Some(bar) = f.world.interface_mut().quickbars.get_mut(&o) else {
        return;
    };
    let mut errors = std::mem::take(&mut bar.errors);
    let world: &World = f.world;
    let bar = &world.interface().quickbars[&o];
    // `SetInstanceError` (0x0062AFD0) resolves via `FindInstance` / `FindInList` (0x0062A300): case-insensitive tag
    // lookup where an empty tag matches the ability's first item instance, skipping item slots without an instance.
    for key in bar.current_slots() {
        let slot = &bar.slots[&key];
        let resolved_tag = crate::game::party::item_abilities::instance_of(world, o, slot.ability, &slot.tag)
            .map(|inst| inst.tag.as_str())
            .or_else(|| slot.tag.is_empty().then_some(""));
        if let Some(resolved_tag) = resolved_tag {
            let exact: &dyn ErrorKey = &(slot.ability, resolved_tag);
            if let Some(reason) = errors.get_mut(exact) {
                *reason = slot.reason;
            } else if let Some((_, reason)) = errors
                .iter_mut()
                .find(|((a, t), _)| *a == slot.ability && t.eq_ignore_ascii_case(resolved_tag))
            {
                *reason = slot.reason;
            } else {
                errors.insert((slot.ability, resolved_tag.to_owned()), slot.reason);
            }
        }
    }
    f.world.interface_mut().quickbars.get_mut(&o).unwrap().errors = errors;
}

#[cfg(test)]
mod tests {
    use super::SlotTag;

    #[test]
    fn slot_tag_preserves_utf8_across_inline_and_overflow_copies() {
        let mut tag = SlotTag::new();
        let boundary = "é".repeat(32);
        let long = "犬".repeat(30);
        for value in [boundary.as_str(), &long, "短い", "", &long] {
            assert_eq!(tag.copy(value), value);
        }
    }
}
