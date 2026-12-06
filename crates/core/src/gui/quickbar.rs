//! The quickbars: a party member's slots, what a slot holds and whether it can be used, and the scripts' commands on
//! them.

use crate::scripting::commands::Functions;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::object::ObjectType;
use std::collections::HashMap;

/// Functions of systems Paragon does not have, by number and argument count: their arguments taken, nothing done,
/// nothing returned. A creature's quickbars as its stats' party data keeps them (DAOLib
/// dev/script_commands/inventory.md, SetQuickslot 748 to LockQuickslotBar 329): five bars of 50 slots, each an ability
/// and the item it is used from (OBJECT_INVALID for none), the current bar (+0x1B0) and the lock (the party data's own
/// attribute).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quickbar {
    /// (bar, slot) to the slot's one record.
    pub slots: HashMap<(i32, i32), QuickSlot>,
    pub current: i32,
    pub locked: bool,
    /// The ability instances' `Error` (AbilityInstance +0x88, its `IsError` +0x78 being it other than -1), by the
    /// instance's ability and item tag, as `PublishQuickslotReasons` (0x0071D2B0) last set them through
    /// `CreatureAbilities::SetInstanceError` (0x0062AFD0): what the movie's `QuickSlots` entries read, entry n being
    /// the instance `FindInstance` gives for slot n's ability and tag (`RebuildMovieQuickSlots` 0x0062E680). An
    /// instance no publish has reached is the constructor's (0x0075A230): `IsError` 0, `Error` -1, as [`Self::error`]
    /// answers.
    pub errors: HashMap<(i32, String), i32>,
    /// The ability instances whose `PendingActivation` (AbilityInstance +0x168) is set, by the instance's ability and
    /// item tag as [`Self::errors`] is keyed: what [`refresh_queued_abilities`] last left (`RefreshReadyFlags`
    /// 0x0062E7D0). An instance no pass has reached is the constructor's, not pending.
    pub pending: Vec<(i32, String)>,
    /// The uses the last pass found queued or under way (the party data's own list, copied from the pass's at
    /// 0x0062E7D0's end): each use-ability command's ability (its int 0) and item (its object 1).
    pub last_queued: Vec<(i32, u32)>,
    /// The party data's dirty byte (+0x2C): set by the constructor (0x0062E4D0), a load (`LoadQuickbars` 0x0062C554),
    /// `SetQuickslotBar` (0x00719B07) and `SetQuickslot` (0x0071F47C); [`rebuild_movie_quick_slots`] clears it.
    pub dirty: bool,
}

impl Default for Quickbar {
    /// The party data's constructor (0x0062E4D0): dirty, so the first rebuild runs.
    fn default() -> Self {
        Self {
            slots: HashMap::new(),
            current: 0,
            locked: false,
            errors: HashMap::new(),
            pending: Vec::new(),
            last_queued: Vec::new(),
            dirty: true,
        }
    }
}

impl Quickbar {
    /// `CreatureAbilities::HasQuickslotFor` (0x0062ACA0): whether the CURRENT bar has a slot of `ability` (a call by
    /// `SetQuickslot`'s first-free search, 0x0071F32D) that is for the item tag given, an empty tag matching any slot
    /// of the ability, a given one the slot's tag, compared exactly (the exe's wide-string `==`, case-sensitive).
    pub fn has_quickslot_for(&self, ability: i32, tag: &str) -> bool {
        self.slots
            .iter()
            .any(|(&(bar, _), s)| bar == self.current && s.ability == ability && (tag.is_empty() || s.tag == tag))
    }

    /// The `Error` the instance of `ability` used from the item of `tag` shows: the last published, else -1 (none).
    pub fn error(&self, ability: i32, tag: &str) -> i32 {
        self.errors.get(&(ability, tag.to_owned())).copied().unwrap_or(-1)
    }

    /// Whether the instance of `ability` used from the item of `tag` shows `PendingActivation`: as the party's pass
    /// last left it ([`refresh_queued_abilities`]), not pending where no pass set it.
    pub fn pending(&self, ability: i32, tag: &str) -> bool {
        self.pending.iter().any(|(a, t)| *a == ability && t == tag)
    }

    /// The current bar's slots in the bar's order (a `std::map` by slot number, walked from its first by the refresh
    /// 0x0071D1B0 and the publish 0x0071D2B0): the order is the round-robin's, so it is kept.
    fn current_slots(&self) -> Vec<(i32, i32)> {
        let mut keys: Vec<(i32, i32)> = self.slots.keys().filter(|(b, _)| *b == self.current).copied().collect();
        keys.sort_unstable();
        keys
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
    /// The reason `CanUseAbility` last gave for the slot (+0x64, a talk-table id; -1 for none), as the refresh
    /// (0x0071D1B0) keeps it. Not saved: a loaded or new record starts at -1.
    pub reason: i32,
    /// The last refresh changed `reason` (+0x68): a publish with any record so marked refreshes them all first. A
    /// loaded or new record starts marked (0x00629FD0).
    pub changed: bool,
}

impl QuickSlot {
    /// A slot of `ability` used from no item: `QuickslotEntry::QuickslotEntry` (0x00629FD0, the record `LoadQuickbars`
    /// 0x0062C3D0 and `SetQuickslot` 0x0071F230 make), its reason -1 (0x0062A01B) and marked changed (0x0062A022).
    pub fn ability(ability: i32) -> Self {
        Self {
            ability,
            item: OBJECT_INVALID,
            tag: String::new(),
            template: String::new(),
            reason: -1,
            changed: true,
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
/// [`crate::game::abilities::gate::can_use_ability`], whose order is the exe's). Err is the reason the record keeps at
/// +0x64 (a talk-table id; none where nothing was written, such as a cooldown with no stray reason of the conditions);
/// an empty slot, or a creature without bars, answers Err(None). A usable slot's record keeps a stray reason too, which
/// nothing shows for a usable slot, so Ok carries none.
pub fn quickslot_usable(
    f: &mut crate::scripting::commands::Functions<'_>,
    o: u32,
    slot: i32,
) -> Result<(), Option<i32>> {
    let bar = f.game.world.interface().quickbars.get(&o).ok_or(None)?;
    let s = bar.slots.get(&(bar.current, slot)).ok_or(None)?;
    if s.ability == 0 {
        return Err(None);
    }
    let (ability, tag) = (s.ability, s.tag.clone());
    crate::game::abilities::gate::can_use_ability(&mut f.game, o, ability, &tag)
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
pub fn rebuild_movie_quick_slots(f: &mut Functions<'_>, o: u32) {
    let Some(keys) = f
        .game
        .world
        .interface()
        .quickbars
        .get(&o)
        .filter(|b| b.dirty)
        .map(Quickbar::current_slots)
    else {
        return;
    };
    for key in keys {
        let s = &f.game.world.interface().quickbars[&o].slots[&key];
        let (ability, tag, has_resref) = (s.ability, s.tag.clone(), !s.template.is_empty());
        // 0x0062E72D, 0x0062E735: a record with an ability; `FindInstance` at 0x0062E740.
        if ability == 0
            || crate::game::combat::ability::find_instance_for(f.game.world, f.game.tables(), o, ability, &tag)
                .is_some()
        {
            continue;
        }
        let kind = f
            .game
            .tables
            .and_then(|d| d.m2da_int(crate::TABLE_ABILITIES, "AbilityType", ability, ""))
            .unwrap_or(0);
        // 0x0062E750: the resref not empty; then `CreateAbilityInstance` (0x0062E763), an item ability's in its list.
        if has_resref && kind == crate::game::combat::ability::ITEM_TYPE {
            crate::game::party::item_abilities::create_ability_instance(f.game.world, o, ability, &tag);
        }
    }
    if let Some(bar) = f.game.world.interface_mut().quickbars.get_mut(&o) {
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
pub fn update_quickbar_usable(f: &mut Functions<'_>, o: u32) {
    if !has_party_data(f.game.world, o) {
        return;
    }
    let controlled = crate::game::party::selection::controlled(f.game.world.party_state());
    if controlled != o && f.game.world.interface().selected_char != Some(o) {
        return;
    }
    let cursor = f.game.world.interface().quickbar_cursor.get(&o).copied().unwrap_or(0);
    refresh_quickslot_usable(f, o, Some(cursor));
    let count = f
        .game
        .world
        .interface()
        .quickbars
        .get(&o)
        .map_or(0, |b| b.current_slots().len()) as u32;
    let next = if cursor < count.wrapping_sub(1) {
        cursor + 1
    } else {
        publish_quickslot_reasons(f, o);
        0
    };
    f.game.world.interface_mut().quickbar_cursor.insert(o, next);
}

/// `GUI::DragonAgeGUISystem::SetSelectedChar` (0x0060C830) as the world takes it: the GUI system's `SelectedChar`
/// attribute (+0x15C, set through its slot 0x54 at 0x0060C847) made `creature`, the interface's selected character;
/// then, for a creature the app has (`GetCreatureById` 0x005D58C0, JZ at 0x0060C85E), its stats' quickbar: one step of
/// the usable marks ([`update_quickbar_usable`], 0x0060C873, which the new selection lets through) and the bar's
/// rebuild ([`rebuild_movie_quick_slots`] through `RebuildQuickbar` 0x00719AB0, 0x0060C87A); both do nothing for a
/// creature without the party's data, as an id the app does not have. The third call, `RefreshCreatureAttributes`
/// (0x0071E300, 0x0060C881), keeps nothing here: the stats' attribute mirror is worked out where it is read
/// (perception.rs). The tree's side, the screens' creature, is [`super::tree::Tree::set_selected_char`], which asks for
/// this ([`super::tree::Tree::selected_asks`]).
pub fn set_selected_char(f: &mut Functions<'_>, creature: u32) {
    f.game.world.interface_mut().selected_char = Some(creature);
    update_quickbar_usable(f, creature);
    rebuild_movie_quick_slots(f, creature);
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
pub fn update_quickbars_in_client_update(f: &mut Functions<'_>, seconds: f32) {
    let ids: Vec<u32> = f
        .game
        .world
        .ids()
        .into_iter()
        .filter(|&o| has_party_data(f.game.world, o))
        .collect();
    for o in ids {
        if f.game.world.client_secs(o, seconds).is_some()
            && crate::game::creature_update::client_update_combatant_block(f.game.world, o)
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
pub fn update_quickbars(f: &mut Functions<'_>) {
    let members = if crate::game::party::membership::in_camp(f.game.world) {
        crate::game::party::membership::pool(f.game.world)
    } else {
        crate::game::party::membership::members(f.game.world)
    };
    // The once flag of the money event (0x0062FEBB): set at the first member whose purse was written.
    let mut money_told = false;
    for o in members {
        if f.game.world.get(o).is_some() {
            update_quickbar_usable(f, o); // CALL 0x0062FE23
            // The pool member's state, whatever the creature's own update does (CALL 0x0062FE2A): the GUI mode, whose
            // world stands still, takes a member's changed effects here.
            crate::game::creature_update::refresh_pool_member_state(f.game.world, f.game.tables, o);
            // 0x0062FE98: the Money attribute's change byte, cleared as it is tested; the event once per pass.
            if crate::game::party::member_gui_stats::take_money_changed(f.game.world, o) && !money_told {
                money_told = true;
                crate::game::party::member_gui_stats::announce_money(f.game.world, o);
            }
            refresh_queued_abilities(f, o); // CALL 0x0062FF80
        }
    }
}

/// `CCCreatureStats::RefreshQueuedAbilities` (0x0071E1D0, the last call of `CCParty::UpdateMemberGuiStats` for each
/// member, 0x0062FF80) with `CreatureAbilities::RefreshReadyFlags` (0x0062E7D0): nothing for stats without their party
/// data (+0x1B4 null). The uses are gathered: each use-ability command (type 0x19) in the creature's queue, then the
/// command under way where it is one, by its ability (the command's int 0) and its item (its object 1). For each, the
/// ability instance `FindInstance` gives for the ability and the item's tag (no tag where the id names no item,
/// `QueuedItemTag`) has its `PendingActivation` (+0x168) set to whether its cooldown's time left is exactly 0 (no timer
/// counts as 0), its Status is 0 and its IsError (+0x78) is 0; IsWarning (+0x98), the fourth term, is written by
/// nothing in the exe and stays the constructor's 0. Then each use of the last pass's list that is not in this one
/// (`AbilityChains::CollectEntriesNotIn` 0x0062E2C0, compared by ability and item id) has its instance's flag cleared,
/// and this pass's list is kept for the next. So a use still queued whose ability is cooling, switched on or refused
/// shows no pending mark, and an ability whose use ended or was removed loses its mark at the next pass.
///
/// The instance is keyed as [`Quickbar::errors`] keys it: the ability, and the tag of the item instance found (empty
/// for one of the creature's own abilities).
pub fn refresh_queued_abilities(f: &mut Functions<'_>, o: u32) {
    if !has_party_data(f.game.world, o) {
        return;
    }
    let data = f.game.tables();
    let world: &World = f.game.world;
    let Some(abilities) = world.abilities(o) else {
        return;
    };
    let Some(orders) = world.orders(o) else {
        return;
    };
    let use_of = |c: &crate::game::commands::CommandData| {
        (c.kind == crate::game::commands::USE_ABILITY).then(|| {
            (
                c.ints.first().copied().unwrap_or(0),
                c.objects.get(1).copied().unwrap_or(OBJECT_INVALID),
            )
        })
    };
    let list: Vec<(i32, u32)> = orders
        .commands
        .iter()
        .filter_map(use_of)
        .chain(orders.current.as_ref().and_then(use_of))
        .collect();
    // `FindInstance(ability, QueuedItemTag(item))`: the instance's key, none where the creature has no such instance.
    let instance = |ability: i32, item: u32| -> Option<(i32, String)> {
        let asked = world
            .get(item)
            .filter(|i| i.kind == ObjectType::Item)
            .map_or("", |i| i.tag.as_str());
        crate::game::combat::ability::find_instance_for(world, data, o, ability, asked)?;
        let tag = crate::game::party::item_abilities::instance_of(world, o, ability, asked)
            .map(|i| i.tag.clone())
            .unwrap_or_default();
        Some((ability, tag))
    };
    let Some(bar) = world.interface().quickbars.get(&o) else {
        return;
    };
    let status = |ability: i32| world.creature(o).map_or(0, |c| c.ability_status(ability));
    let set: Vec<((i32, String), bool)> = list
        .iter()
        .filter_map(|&(ability, item)| {
            let key = instance(ability, item)?;
            let ready = abilities.cooldowns().remaining(key.0, &key.1) == 0.0
                && status(key.0) == 0
                && bar.error(key.0, &key.1) == -1;
            Some((key, ready))
        })
        .collect();
    let gone: Vec<(i32, String)> = bar
        .last_queued
        .iter()
        .filter(|last| !list.contains(*last))
        .filter_map(|&(ability, item)| instance(ability, item))
        .collect();
    let Some(bar) = f.game.world.interface_mut().quickbars.get_mut(&o) else {
        return;
    };
    for (key, ready) in set {
        bar.pending.retain(|k| *k != key);
        if ready {
            bar.pending.push(key);
        }
    }
    bar.pending.retain(|k| !gone.contains(k));
    bar.last_queued = list;
}

/// `CCCreatureStats::RefreshQuickslotUsable(all)` (0x0071D1B0): each record of the current bar (`Some(at)`: only the
/// one at that position) asked `CanUseAbility` with its ability and tag, a reason of -1 before the ask; the reason kept
/// (+0x64) and the record marked changed where it differs from the one kept before (+0x68). Whether it may be used is
/// not kept: the reason is what is shown.
fn refresh_quickslot_usable(f: &mut Functions<'_>, o: u32, at: Option<u32>) {
    let Some(keys) = f.game.world.interface().quickbars.get(&o).map(Quickbar::current_slots) else {
        return;
    };
    for (n, key) in keys.into_iter().enumerate() {
        if at.is_some_and(|at| at as usize != n) {
            continue;
        }
        let Some((ability, tag)) = f.game.world.interface().quickbars[&o]
            .slots
            .get(&key)
            .map(|s| (s.ability, s.tag.clone()))
        else {
            continue;
        };
        let reason = crate::game::abilities::gate::can_use_ability(&mut f.game, o, ability, &tag)
            .unwrap_or_else(|refusal| refusal.reason)
            .unwrap_or(-1);
        if let Some(s) = f
            .game
            .world
            .interface_mut()
            .quickbars
            .get_mut(&o)
            .and_then(|b| b.slots.get_mut(&key))
        {
            s.changed = s.reason != reason;
            s.reason = reason;
        }
    }
}

/// `CCCreatureStats::PublishQuickslotReasons` (0x0071D2B0): where any record of the current bar is marked changed, all
/// are refreshed first (`RefreshQuickslotUsable(1)` at 0x0071D369); then each record's reason is set on its ability
/// instance (`SetInstanceError` 0x0062AFD0), in the bar's order, so of two records of one instance the later's stands.
fn publish_quickslot_reasons(f: &mut Functions<'_>, o: u32) {
    let Some(bar) = f.game.world.interface().quickbars.get(&o) else {
        return;
    };
    if bar.current_slots().iter().any(|k| bar.slots[k].changed) {
        refresh_quickslot_usable(f, o, None);
    }
    let world: &World = f.game.world;
    let Some(bar) = world.interface().quickbars.get(&o) else {
        return;
    };
    // `SetInstanceError` sets nothing where `FindInstance` finds no instance (0x0062AFD8): a creature's own ability (an
    // empty tag) has its instance from its ability list, an item's is one of the creature's item-ability instances.
    let found: Vec<((i32, String), i32)> = bar
        .current_slots()
        .iter()
        .map(|key| &bar.slots[key])
        .filter(|s| {
            s.tag.is_empty() || crate::game::party::item_abilities::instance_of(world, o, s.ability, &s.tag).is_some()
        })
        .map(|s| ((s.ability, s.tag.clone()), s.reason))
        .collect();
    if let Some(bar) = f.game.world.interface_mut().quickbars.get_mut(&o) {
        bar.errors.extend(found);
    }
}

/// Whether a creature has the party's per-member data (`CCCreatureStats`+0x1B4: its quickbars, and what
/// IsAbilityAvailable asks for): the party data is the quickbars here, made by [`ensure_party_data`] where a creature
/// joins the pool and dropped where it leaves ([`crate::game::party::item_abilities::on_leave_pool`]), so a creature in
/// the pool without it is one whose join did not run (a test's).
pub(crate) fn has_party_data(world: &World, o: u32) -> bool {
    world.get(o).is_some_and(|c| c.kind == ObjectType::Creature) && world.interface().quickbars.contains_key(&o)
}

/// `CCCreatureStats::EnsurePartyData` (0x0071CCD0, the CALL in `CCParty::AddToPool` at 0x0063A11C): a creature with no
/// party data is given it, the constructor's (0x0062E4D0, [`Quickbar::default`]: dirty, so the first rebuild runs); one
/// that has it (the pointer at +0x1B4 not null, 0x0071CD0C) is left as it is. Nothing for anything but a creature. The
/// instances the exe seeds from the creature's four ability lists (`AddOrUpdateInstance`, 0x0062D760) are not a list
/// here: a creature's own ability has its instance whatever the bars did, and the item abilities' are the party's
/// `item_abilities`, made by the pack ([`crate::game::party::item_abilities`]) and the rebuild
/// ([`rebuild_movie_quick_slots`]). The creature's heroic properties are made with it (`LoadHeroicDefinitions`,
/// 0x007966D0).
pub(crate) fn ensure_party_data(world: &mut World, o: u32) {
    if world.get(o).is_some_and(|c| c.kind == ObjectType::Creature) && !world.interface().quickbars.contains_key(&o) {
        world.interface_mut().quickbars.insert(o, Default::default());
        // Its heroic properties made with the party data (`LoadHeroicDefinitions` 0x007966D0, the CALL at 0x0071CE34).
        if let Some(c) = world.properties_mut(o) {
            c.load_heroic_definitions();
        }
    }
}

/// SetQuickslot's rule (CCCreatureStats 0x0071F230), the script command's (748, 0x0066B690, which passes no template),
/// the interface's (`GUI.SelectedChar.SetQuickslot`, CCCreature::HandleMessage(SetQuickslotMessage) 0x006A74B0, reached
/// from `GameModeExplore::HandleMessage_SetQuickslotMessage` 0x0070BE30, which passes the message's template) alike. In
/// the exe's order, for a creature with party data (0x0071F278):
/// 1. ability 0 empties `slot` (`ClearQuickslot` 0x0062C0F0) and nothing more (0x0071F287);
/// 2. given a tag and no template, the item of the ability and tag is found in the creature's backpack
///    (`CCCreature::FindAbilityItem` 0x006A6400) and its template is the slot's (0x0071F2C0); none found, the slot is
///    not set (0x0071F2E5). A given template is taken as it is, whether or not an item is held;
/// 3. a passive ability (abi_base UseType 3) is refused (0x0071F30C);
/// 4. `slot` -1 is the first free: nothing if the current bar holds the ability for the tag (`HasQuickslotFor`
///    0x0062ACA0, 0x0071F334), else `NextFreeQuickslot` 0x0062AD80 from 9 for a skill (AbilityType 3) and 0 for any
///    other;
/// 5. a slot above 49 is refused (0x0071F363);
/// 6. given a tag, the tutorial control hears event 0x428 (0x0071F3A6), before the slot changes;
/// 7. the slot holds `ability` and the tag as given and the template lower-cased (0x0071F458..0x0071F46F), a record
///    already in the slot keeping its reason and changed mark (0x0071F3EE), a new one the constructor's (0x00629FD0,
///    marked changed), and the bar is to be rebuilt (0x0071F47C);
/// 8. the ability it held before, an item ability (type 4) the creature has no source for any more, is let go of
///    (0x0071F4A5, `RemoveAbility(ability, 4, tag, 2)`, [`drop_item_ability`]).
pub fn set_quickslot(f: &mut Functions<'_>, o: u32, slot: i32, ability: i32, tag: &str, template: &str) {
    if !has_party_data(f.game.world, o) {
        return;
    }
    if ability == 0 {
        // 0x0062C0F0: a slot below 50 only; none above it holds anything.
        let bar = f.game.world.interface_mut().quickbars.entry(o).or_default();
        let current = bar.current;
        bar.slots.remove(&(current, slot));
        return;
    }
    // The item the slot is used from: the pack's, found by its ability and tag (`FindAbilityItem` 0x006A6400: the first
    // item of the ability whose tag matches without case, else the first item of the ability). The exe keeps only its
    // template; the item's id is the slot's record here (what the interface reads of an item that may be gone), so it
    // is found whenever a tag is given.
    let item = if tag.is_empty() {
        OBJECT_INVALID
    } else {
        crate::game::combat::ability::find_ability_item(f.game.world, o, ability, tag, false).unwrap_or(OBJECT_INVALID)
    };
    let template = if !tag.is_empty() && template.is_empty() {
        // 0x0071F296: no template given, so the found item's (0x0071F2C0); none, nothing (0x0071F2D7).
        match f.game.world.get(item).map(|i| i.resref.clone()) {
            Some(resref) if !resref.is_empty() => resref,
            _ => return,
        }
    } else {
        template.to_owned()
    };
    // abi_base's UseType 3 (passive) is refused; AbilityType 3 (a skill) is put from slot 9.
    let data = f.game.tables;
    let int = |c: &str| data.and_then(|d| d.m2da_int(1, c, ability, "")).unwrap_or(0);
    let (passive, skill) = (int("UseType") == 3, int("AbilityType") == 3);
    if passive {
        return;
    }
    let bar = f.game.world.interface_mut().quickbars.entry(o).or_default();
    let current = bar.current;
    let slot = if slot == -1 {
        // Nothing if the bar holds the ability (for that item's tag) already, else the first free slot.
        if bar.has_quickslot_for(ability, tag) {
            return;
        }
        let from = if skill { 9 } else { 0 };
        // `NextFreeQuickslot` (0x0062AD80, 0x0062ADDE): an empty bar answers max(from, 1), so slot 0 is only reached
        // when the bar holds keys above it.
        let from = if bar.slots.keys().any(|(b, _)| *b == current) {
            from
        } else {
            from.max(1)
        };
        match (from..QUICKSLOTS).find(|s| !bar.slots.contains_key(&(current, *s))) {
            Some(s) => s,
            None => return,
        }
    } else if slot as u32 >= QUICKSLOTS as u32 {
        return;
    } else {
        slot
    };
    if !tag.is_empty() {
        f.send_training_event(TRAINING_QUICKSLOT, None);
    }
    let Some(bar) = f.game.world.interface_mut().quickbars.get_mut(&o) else {
        return;
    };
    // The slot's record (`MapFindValue` 0x005D0AB0): one there is reused, its ability and tag kept for the end
    // (0x0071F3EE) and its reason and mark (+0x64, +0x68) left as they are; else a new one, the constructor's
    // (0x00629FD0), is put in.
    let key = (current, slot);
    let before = bar.slots.get(&key).map(|r| (r.ability, r.tag.clone()));
    let record = bar.slots.entry(key).or_insert_with(|| QuickSlot::ability(ability));
    // The slot keeps the ability, the tag as given (the entry's string is the argument, 0x0071F458), which
    // `has_quickslot_for` compares exactly, and the template lower-cased whatever the tag (`CResRef::CopyLowered`
    // 0x00A2A090 at 0x0071F46F).
    record.ability = ability;
    record.tag = tag.to_owned();
    record.template = template.to_ascii_lowercase();
    record.item = item;
    // 0x0071F47C: the bar is to be rebuilt.
    bar.dirty = true;
    if let Some((ability, tag)) = before.filter(|(a, _)| *a != 0) {
        drop_item_ability(f, o, ability, &tag);
    }
}

/// `CCCreature::HandleMessage_SetQuickslotMessage` (0x006A74B0), the creature's SetQuickslotMessage (the interface's
/// `GUI.SelectedChar.SetQuickslot`, by `GameModeExplore::HandleMessage_SetQuickslotMessage` 0x0070BE30): SetQuickslot's
/// rule ([`set_quickslot`], 0x006A74F3) with the message's slot (+8), ability (+0xC), tag (+0x10) and template (+0x2C),
/// then the bar's rebuild (`RebuildQuickbar` 0x00719AB0 at 0x006A7501, [`rebuild_movie_quick_slots`]) and one step of
/// its usable marks (`UpdateQuickbarUsable` 0x0071D4A0 at 0x006A750F, [`update_quickbar_usable`]), whether or not the
/// slot was set. The message is always handled (`MOV AL,1` at 0x006A7515).
pub fn handle_message_set_quickslot_message(
    f: &mut Functions<'_>,
    o: u32,
    slot: i32,
    ability: i32,
    tag: &str,
    template: &str,
) {
    set_quickslot(f, o, slot, ability, tag, template);
    rebuild_movie_quick_slots(f, o);
    update_quickbar_usable(f, o);
}

/// `GameModeExplore::HandleMessage_SetQuickslotMessage` (0x0070BE30), the explore mode's SetQuickslotMessage (the
/// interface's `GUI.SelectedChar.SetQuickslot`): the message's creature (+4) is looked up (`GetCreatureById` 0x005D58C0
/// at 0x0070BE3F, an object of that id whose type is creature) and, found, handed the message
/// ([`handle_message_set_quickslot_message`], 0x006A74B0 at 0x0070BE4B); an id that is no creature does nothing, not
/// even the bar's rebuild (the JZ at 0x0070BE46). The message is always handled (`MOV AL,1` at 0x0070BE50): the answer
/// is true.
pub fn game_mode_explore_handle_message_set_quickslot_message(
    f: &mut Functions<'_>,
    o: u32,
    slot: i32,
    ability: i32,
    tag: &str,
    template: &str,
) -> bool {
    if f.game
        .world
        .get(o)
        .is_some_and(|c| c.kind == crate::world::state::object::ObjectType::Creature)
    {
        handle_message_set_quickslot_message(f, o, slot, ability, tag, template);
    }
    true
}

/// `CCCreature::HandleMessage_SwitchWeaponSetMessage` (0x006AB380), the quickbar's swap (the movie's
/// `GUI.SelectedChar.SwitchWeaponSet`): where the command the creature is doing (`GetCurrentCommandType` 0x0073C600, 0
/// for none) is an attack ([`crate::game::commands::ATTACK`], 0x006AB388) or an ability
/// ([`crate::game::commands::USE_ABILITY`], 0x006AB38D), its commands are cleared the hard way (`ClearAllCommands(1,
/// 0)` 0x0073C930 at 0x006AB398: a static one stays); then the next weapon set (`ForScript_SwitchWeaponSet(-1)`
/// 0x006A8FA0 at 0x006AB3A1, `PUSH -0x1` at 0x006AB39D), and one step of the quickbar's usable marks
/// (`UpdateQuickbarUsable` 0x0071D4A0 at 0x006AB3B3). The message is always handled (`MOV AL,1` at 0x006AB3B8).
pub fn handle_message_switch_weapon_set_message(f: &mut Functions<'_>, o: u32) {
    if matches!(
        crate::game::commands::current_command_type(f.game.world, o),
        crate::game::commands::ATTACK | crate::game::commands::USE_ABILITY
    ) {
        let tables = f.game.tables();
        f.game.world.clear_all_commands_hard(tables, o);
    }
    crate::game::items::switch_weapon_set(&mut f.game, o, -1);
    update_quickbar_usable(f, o);
}

/// What `SetQuickslot` does with the ability a slot held (0x0071F480..0x0071F4B1): an item ability (`GetAbilityType`
/// 0x00719990, abi_base AbilityType 4) with no source left (`HasAbilitySource` 0x0071C0A0) goes through
/// `RemoveAbility(ability, 4, tag, 2)` (0x0071EF00): the creature's type-4 vector keeps the ability and only its
/// instance for the tag is let go of ([`crate::game::abilities::giving`]).
fn drop_item_ability(f: &mut Functions<'_>, o: u32, ability: i32, tag: &str) {
    let data = f.game.tables;
    if data
        .and_then(|d| d.m2da_int(1, "AbilityType", ability, ""))
        .unwrap_or(0)
        != crate::game::combat::ability::ITEM_TYPE
        || crate::game::party::item_abilities::has_ability_source(f.game.world, o, ability, tag, None)
    {
        return;
    }
    let kind = crate::game::abilities::held::AbilityType::Item;
    crate::game::abilities::giving::remove_ability(
        &mut f.game,
        o,
        ability,
        kind,
        tag,
        crate::game::abilities::giving::Removal::KeepAbility,
    );
}

/// A creature's quickbars, where it has them (`has_party_data`).
fn party_quickbar(world: &mut World, o: u32) -> Option<&mut Quickbar> {
    if !has_party_data(world, o) {
        return None;
    }
    Some(world.interface_mut().quickbars.entry(o).or_default())
}

/// `CreatureAbilities::RemoveQuickslotsFor` (0x0062BFA0), which `CreatureAbilities::RemoveAbility` (0x0062CF60) runs
/// for an ability lost: in the creature's CURRENT bar (+0x1B0) only, each slot whose instance is `ability` (and, given
/// a tag, an item ability of that tag) is emptied. A creature without party data has no bars to clear.
pub fn remove_quickslots_for(world: &mut World, o: u32, ability: i32, tag: Option<&str>) {
    let Some(bar) = party_quickbar(world, o) else { return };
    let current = bar.current;
    bar.slots
        .retain(|&(b, _), s| b != current || s.ability != ability || tag.is_some_and(|t| s.tag != t));
}

/// The bars and the slots in each (party data +0x14C + 20 x bar, `jge 5`; a slot above 49 refused).
pub const QUICKBARS: i32 = 5;
pub const QUICKSLOTS: i32 = 50;

/// script.ldf's `EVENT_TYPE_TRAINING_QUICKSLOT` (0x428): the training step that waits for a quickslot set (0x0071F3A6).
const TRAINING_QUICKSLOT: i32 = 0x428;

impl Functions<'_> {
    /// A creature's quickbars, where it has them (`has_party_data`).
    pub(crate) fn quickbar(&mut self, o: u32) -> Option<&mut Quickbar> {
        if !has_party_data(self.game.world, o) {
            return None;
        }
        Some(self.game.world.interface_mut().quickbars.entry(o).or_default())
    }
}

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
    let mut slots: Vec<_> = bars.slots.iter().collect();
    slots.sort_unstable_by_key(|(key, _)| **key);
    slots
        .into_iter()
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::abilities::gate::{REASON_MELEE, REASON_NO_ITEM};
    use crate::game::commands::CommandData;
    use crate::game::commands::USE_ABILITY;
    use crate::game::items::ItemData;
    use crate::game::items::ItemTemplate;
    use crate::game::party::item_abilities::ItemInstance;
    use crate::gui::PHYSICS_DISABLED;
    use crate::gui::quickbar::QuickSlot;
    use crate::gui::quickbar::Quickbar;
    use crate::gui::tests::{action, int, run, s};
    use crate::math::Vec3;
    use crate::scripting::commands::names::SET_QUICKSLOT;
    use crate::scripting::commands::names::{GET_CURRENT_EVENT, GET_EVENT_TYPE, SET_LOCAL_INT};
    use crate::scripting::commands::names::{
        GET_QUICKSLOT, LOCK_QUICKSLOT_BAR, SET_PHYSICS_CONTROLLER, SET_QUICKSLOT_BAR,
    };
    use crate::scripting::events::Scripts;
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::Op;
    use crate::scripting::machine::Script;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value;
    use crate::scripting::value::Value::{Object as O, String as S};
    use crate::test_support::world;
    use crate::world::World;
    use crate::world::state::object::ObjectType;
    use std::collections::HashMap;
    use std::sync::Arc;

    /// A slot of `ability` holding `tag`.
    fn tagged(ability: i32, tag: &str) -> QuickSlot {
        let mut s = QuickSlot::ability(ability);
        s.tag = tag.into();
        s
    }

    /// `HasQuickslotFor` 0x0062ACA0 looks in the current bar's map only (+0x14C + 20 x +0x1B0): a slot of the ability
    /// on another bar is not found, and switching to that bar finds it.
    #[test]
    fn has_quickslot_for_0x0062aca0_looks_in_the_current_bar_only() {
        let mut bar = Quickbar::default();
        bar.slots.insert((1, 0), QuickSlot::ability(9));
        bar.slots.insert((2, 4), tagged(9, "gen_im_potion"));
        assert!(!bar.has_quickslot_for(9, ""), "bar 1 is not the current bar 0");
        assert!(!bar.has_quickslot_for(9, "gen_im_potion"));
        bar.current = 1;
        assert!(bar.has_quickslot_for(9, ""));
        assert!(
            !bar.has_quickslot_for(9, "gen_im_potion"),
            "bar 2's slot is not the current bar 1's"
        );
        bar.current = 2;
        assert!(bar.has_quickslot_for(9, "gen_im_potion"));
    }

    /// 0x0062ACB7: a current bar with no slots answers false, for any ability and tag.
    #[test]
    fn has_quickslot_for_0x0062aca0_an_empty_bar_has_none() {
        let bar = Quickbar::default();
        assert!(!bar.has_quickslot_for(7, ""));
        assert!(!bar.has_quickslot_for(7, "gen_im_potion"));
        assert!(!bar.has_quickslot_for(0, ""));
    }

    /// 0x0062AD0C: only a slot of the ability asked for counts, whatever its tag.
    #[test]
    fn has_quickslot_for_0x0062aca0_a_slot_of_another_ability_does_not_count() {
        let mut bar = Quickbar::default();
        bar.slots.insert((0, 0), QuickSlot::ability(8));
        bar.slots.insert((0, 1), tagged(8, "gen_im_potion"));
        assert!(!bar.has_quickslot_for(7, ""));
        assert!(
            !bar.has_quickslot_for(7, "gen_im_potion"),
            "the same tag on another ability's slot"
        );
        assert!(bar.has_quickslot_for(8, "gen_im_potion"));
    }

    /// 0x0062AD14/0x0062AD18: an empty tag matches a slot of the ability whatever tag the slot holds, an item's or
    /// none.
    #[test]
    fn has_quickslot_for_0x0062aca0_an_empty_tag_matches_any_slot_of_the_ability() {
        let mut bar = Quickbar::default();
        bar.slots.insert((0, 3), tagged(7, "gen_im_potion"));
        assert!(bar.has_quickslot_for(7, ""), "an item's slot");
        let mut bar = Quickbar::default();
        bar.slots.insert((0, 3), QuickSlot::ability(7));
        assert!(bar.has_quickslot_for(7, ""), "a slot of no item");
    }

    /// `std::operator==` 0x004C0DE0 (0x0062AD22): a given tag matches only a slot whose tag is the same, character for
    /// character with case; a slot of no item does not match a given tag.
    #[test]
    fn has_quickslot_for_0x0062aca0_a_given_tag_must_equal_the_slots_exactly() {
        let mut bar = Quickbar::default();
        bar.slots.insert((0, 3), tagged(7, "gen_im_potion"));
        bar.slots.insert((0, 4), QuickSlot::ability(7));
        assert!(bar.has_quickslot_for(7, "gen_im_potion"));
        assert!(!bar.has_quickslot_for(7, "GEN_IM_POTION"), "case counts");
        assert!(!bar.has_quickslot_for(7, "gen_im_other"), "another item's tag");
        assert!(!bar.has_quickslot_for(7, "gen_im_potio"), "a prefix is not equal");
        assert!(!bar.has_quickslot_for(7, "gen_im_potion2"), "a longer tag is not equal");
    }

    /// 0x0062AD36..0x0062AD5C: every slot of the current bar is tried, so a match among many non-matching slots, in any
    /// slot number, is found; with none matching the answer is false.
    #[test]
    fn has_quickslot_for_0x0062aca0_walks_every_slot_of_the_bar() {
        let mut bar = Quickbar::default();
        for s in 0..QUICKSLOTS - 1 {
            bar.slots.insert((0, s), tagged(7, &format!("tag{s}")));
        }
        assert!(!bar.has_quickslot_for(7, "wanted"));
        bar.slots.insert((0, QUICKSLOTS - 1), tagged(7, "wanted"));
        assert!(bar.has_quickslot_for(7, "wanted"), "the last slot");
        assert!(bar.has_quickslot_for(7, "tag0"), "the first slot");
        assert!(bar.has_quickslot_for(7, "tag25"));
    }

    /// A creature with party data whose current bar is `current`, holding `slots`.
    fn bar_holding(current: i32, slots: &[((i32, i32), QuickSlot)]) -> (World, u32) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let bar = w.interface_mut().quickbars.entry(c).or_default();
        bar.current = current;
        for (k, s) in slots {
            bar.slots.insert(*k, s.clone());
        }
        (w, c)
    }

    /// The creature's slots left, sorted, as (key, ability, tag).
    fn held(w: &World, c: u32) -> Vec<((i32, i32), i32, String)> {
        let mut v: Vec<_> = w.interface().quickbars[&c]
            .slots
            .iter()
            .map(|(k, s)| (*k, s.ability, s.tag.clone()))
            .collect();
        v.sort();
        v
    }

    /// 0x0062BFAE: only the current bar's map (+0x14C + 20 x +0x1B0) is walked: slots of the ability on other bars
    /// stay.
    #[test]
    fn remove_quickslots_for_0x0062bfa0_clears_the_current_bar_only() {
        let (mut w, c) = bar_holding(
            2,
            &[
                ((0, 1), QuickSlot::ability(7)),
                ((2, 1), QuickSlot::ability(7)),
                ((3, 1), tagged(7, "p")),
            ],
        );
        remove_quickslots_for(&mut w, c, 7, None);
        assert_eq!(held(&w, c), [((0, 1), 7, String::new()), ((3, 1), 7, "p".to_string())]);
    }

    /// 0x0062C018: a slot is emptied only when its ability is the one given; another ability's slot stays, even of the
    /// tag.
    #[test]
    fn remove_quickslots_for_0x0062bfa0_keeps_other_abilities_slots() {
        let (mut w, c) = bar_holding(
            0,
            &[
                ((0, 0), tagged(7, "p")),
                ((0, 1), tagged(8, "p")),
                ((0, 2), QuickSlot::ability(8)),
            ],
        );
        remove_quickslots_for(&mut w, c, 7, Some("p"));
        assert_eq!(held(&w, c), [((0, 1), 8, "p".to_string()), ((0, 2), 8, String::new())]);
    }

    /// `std::operator==` 0x004C0DE0 (0x0062C02C): given a tag, only the ability's slots of exactly that tag go; one of
    /// another tag, of the tag in another case, or of no item stays.
    #[test]
    fn remove_quickslots_for_0x0062bfa0_a_given_tag_must_equal_the_slots() {
        let (mut w, c) = bar_holding(
            0,
            &[
                ((0, 0), tagged(7, "p")),
                ((0, 1), tagged(7, "q")),
                ((0, 2), tagged(7, "P")),
                ((0, 3), QuickSlot::ability(7)),
            ],
        );
        remove_quickslots_for(&mut w, c, 7, Some("p"));
        assert_eq!(
            held(&w, c),
            [
                ((0, 1), 7, "q".to_string()),
                ((0, 2), 7, "P".to_string()),
                ((0, 3), 7, String::new())
            ]
        );
    }

    /// 0x0062C026: with no tag, every slot of the ability goes, an item's of any tag and one of no item alike.
    #[test]
    fn remove_quickslots_for_0x0062bfa0_no_tag_clears_every_slot_of_the_ability() {
        let (mut w, c) = bar_holding(
            0,
            &[
                ((0, 0), tagged(7, "p")),
                ((0, 1), tagged(7, "q")),
                ((0, 2), QuickSlot::ability(7)),
                ((0, 3), QuickSlot::ability(9)),
            ],
        );
        remove_quickslots_for(&mut w, c, 7, None);
        assert_eq!(held(&w, c), [((0, 3), 9, String::new())]);
    }

    /// 0x0062C090..0x0062C0A2: after each erase the walk starts again from the bar's first slot, so every matching slot
    /// goes, not just the first, whether the matches lie together, apart, or fill the bar.
    #[test]
    fn remove_quickslots_for_0x0062bfa0_clears_every_match_not_just_the_first() {
        let mut slots: Vec<_> = (0..QUICKSLOTS).map(|s| ((0, s), QuickSlot::ability(7))).collect();
        let (mut w, c) = bar_holding(0, &slots);
        remove_quickslots_for(&mut w, c, 7, None);
        assert!(held(&w, c).is_empty(), "a bar of nothing but matches is emptied");
        for s in [1, 4, 9] {
            slots[s as usize].1 = QuickSlot::ability(8);
        }
        let (mut w, c) = bar_holding(0, &slots);
        remove_quickslots_for(&mut w, c, 7, None);
        assert_eq!(
            held(&w, c),
            [
                ((0, 1), 8, String::new()),
                ((0, 4), 8, String::new()),
                ((0, 9), 8, String::new())
            ]
        );
    }

    /// `CCCreatureStats::EnsurePartyData` 0x0071CCD0: a creature joining the pool has party data made (0x0071CD0C: none
    /// yet), one that has it keeps what it holds; a creature outside the pool has none, so `IsAbilityAvailable` and
    /// `SetAutoLevelUp` see none; a thing that is no creature gets none.
    #[test]
    fn ensure_party_data_0x0071ccd0_makes_it_once_and_only_at_the_join() {
        let mut w = crate::world::World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let chest = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        assert!(!has_party_data(&w, c), "in no pool: none");
        ensure_party_data(&mut w, chest);
        assert!(!has_party_data(&w, chest));
        ensure_party_data(&mut w, c);
        assert!(has_party_data(&w, c));
        w.interface_mut().quickbars.get_mut(&c).unwrap().current = 3;
        ensure_party_data(&mut w, c);
        assert_eq!(w.interface().quickbars[&c].current, 3, "present already: left as it is");
        assert!(has_party_data(&w, w.hero()), "the hero's join made its data");
    }

    /// An item ability (abi_base AbilityType 4), an ability of the creature's own, and a passive (UseType 3).
    const POTION: i32 = 500;

    const SPELL: i32 = 501;

    const PASSIVE: i32 = 502;

    /// A skill (abi_base AbilityType 3), put from slot 9 by a first-free set.
    const SKILL: i32 = 505;

    /// abi_base's rows (table 1): the types of the abilities above, every other cell 0.
    const ROWS: crate::test_support::Tables = crate::test_support::Tables {
        ints: &[
            (1, "AbilityType", POTION, 4),
            (1, "AbilityType", SKILL, 3),
            (1, "UseType", PASSIVE, 3),
            (1, crate::test_support::ANY_COLUMN, crate::test_support::ANY, 0),
        ],
        ..crate::test_support::Tables::NONE
    };

    #[derive(Default)]
    struct Table(HashMap<String, Arc<Script>>);

    impl Scripts for Table {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            self.0.get(name).cloned()
        }
    }

    /// A world with the hero (a pool member with a quickbar) and the tutorial script, which keeps the event's type on
    /// the module.
    struct Rig {
        w: World,
        scripts: Table,
        hero: u32,
    }

    impl Rig {
        fn new() -> Self {
            let (mut w, _) = world();
            let hero = w.hero();
            crate::game::party::selection::set_selection(&mut w, hero, false);
            w.interface_mut().quickbars.insert(hero, Quickbar::default());
            let module = w.module();
            // The module's "kind", declared as the campaign declares the module's variables.
            crate::test_support::declare_ints(&mut w, module, &["kind"]);
            let ops = vec![
                // SetLocalInt(module, "kind", GetEventType(GetCurrentEvent()))
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Action {
                    command: GET_EVENT_TYPE,
                    args: 1,
                },
                Op::Const(S(Arc::from("kind"))),
                Op::Const(O(module)),
                Op::Action {
                    command: SET_LOCAL_INT,
                    args: 3,
                },
                Op::Retn,
            ];
            let mut scripts = Table::default();
            scripts.0.insert(
                "genev_tutorial".into(),
                Arc::new(Script::assemble("genev_tutorial", ops)),
            );
            Self { w, scripts, hero }
        }

        /// SetQuickslot on the hero's current bar.
        fn set(&mut self, slot: i32, ability: i32, tag: &str, template: &str) {
            let mut f = crate::scripting::delivery::functions(&mut self.w);
            f.game.tables = Some(&ROWS);
            f.game.scripts = Some(&mut self.scripts);
            crate::gui::quickbar::set_quickslot(&mut f, self.hero, slot, ability, tag, template);
        }

        /// The SetQuickslotMessage's handler for creature `o`.
        fn handle(&mut self, o: u32, slot: i32, ability: i32, tag: &str, template: &str) {
            let mut f = crate::scripting::delivery::functions(&mut self.w);
            f.game.tables = Some(&ROWS);
            f.game.scripts = Some(&mut self.scripts);
            crate::gui::quickbar::handle_message_set_quickslot_message(&mut f, o, slot, ability, tag, template);
        }

        /// The explore mode's SetQuickslotMessage for id `o`, with its answer (handled).
        fn explore(&mut self, o: u32, slot: i32, ability: i32, tag: &str, template: &str) -> bool {
            let mut f = crate::scripting::delivery::functions(&mut self.w);
            f.game.tables = Some(&ROWS);
            f.game.scripts = Some(&mut self.scripts);
            crate::gui::quickbar::game_mode_explore_handle_message_set_quickslot_message(
                &mut f, o, slot, ability, tag, template,
            )
        }

        /// The hero's SwitchWeaponSetMessage, to its handler.
        fn switch(&mut self) {
            let mut f = crate::scripting::delivery::functions(&mut self.w);
            f.game.tables = Some(&ROWS);
            f.game.scripts = Some(&mut self.scripts);
            crate::gui::quickbar::handle_message_switch_weapon_set_message(&mut f, self.hero);
        }

        /// The hero's active weapon set (`ForScript_SwitchWeaponSet`'s, 0 until switched).
        fn weapon_set(&self) -> i32 {
            self.w.creature_data(self.hero).gear.active_weapon_set
        }

        /// The hero doing a command of `kind`, with `queued` behind it.
        fn doing(&mut self, kind: i32, queued: Vec<CommandData>) {
            let o = self.w.orders_mut(self.hero).unwrap();
            o.current = Some(CommandData {
                kind,
                ..CommandData::default()
            });
            o.commands = queued.into();
        }

        fn slot(&self, slot: i32) -> Option<&QuickSlot> {
            self.w.interface().quickbars[&self.hero].slots.get(&(0, slot))
        }

        /// The hero's slot holding the item ability of `tag`, as a loaded bar has one.
        fn put_item_slot(&mut self, slot: i32, tag: &str) {
            let mut s = QuickSlot::ability(POTION);
            s.tag = tag.into();
            s.template = "potion_resref".into();
            self.w
                .interface_mut()
                .quickbars
                .get_mut(&self.hero)
                .unwrap()
                .slots
                .insert((0, slot), s);
        }

        /// The hero's instance of the potion ability (`item` its source item, OBJECT_INVALID for none), the ability in
        /// its type-4 vector as `AddAbility` (0x0071EAC0) left it, and a queued use of it.
        fn hold_instance(&mut self, tag: &str, item: u32) {
            self.w
                .abilities_mut(self.hero)
                .unwrap()
                .give(crate::game::abilities::held::AbilityType::Item, POTION);
            self.w.party_state_mut().item_abilities.insert(
                self.hero,
                vec![ItemInstance {
                    ability: POTION,
                    tag: tag.into(),
                    item,
                }],
            );
            let queued = CommandData {
                kind: USE_ABILITY,
                ints: vec![POTION],
                ..CommandData::default()
            };
            self.w.add_command(self.hero, queued);
        }

        fn instances(&self) -> Vec<(String, u32)> {
            self.w
                .party_state()
                .item_abilities
                .get(&self.hero)
                .map(|l| l.iter().map(|i| (i.tag.clone(), i.item)).collect())
                .unwrap_or_default()
        }

        fn queued_uses(&self) -> usize {
            self.w.orders(self.hero).unwrap().commands.len()
        }

        /// The type of the event genev_tutorial ran for: none where "kind" holds the declared 0, as no event's type is.
        fn heard(&self) -> Option<i32> {
            self.w
                .script_state(self.w.module())
                .unwrap()
                .locals
                .ints
                .get("kind")
                .copied()
                .filter(|kind| *kind != 0)
        }

        fn training(&mut self) {
            self.w.interface_mut().training_mode = 2;
            self.w.interface_mut().tutorials.waiting = Some(crate::gui::tutorials::Waiting {
                step: 1,
                kind: 0x428,
                event: None,
            });
        }
    }

    /// SetQuickslot (0x0071F230) tells the training mode (event 0x428, 0x0071F3A6) when an item's slot is set, once the
    /// slot is accepted, and not for an ability of the creature's own (the send is gated by the tag, 0x0071F369) nor
    /// for a refused set.
    #[test]
    fn set_quickslot_0x0071f230_tells_the_training_of_an_item_slot_only() {
        let mut r = Rig::new();
        r.training();
        r.set(1, SPELL, "", "");
        assert_eq!(r.heard(), None, "an ability of its own");
        r.set(50, POTION, "p", "potion_resref");
        assert_eq!(
            r.heard(),
            None,
            "a slot above 49 is refused before the send (0x0071F363)"
        );
        r.set(2, PASSIVE, "p", "potion_resref");
        assert_eq!(r.heard(), None, "a passive is refused before the send (0x0071F30C)");
        r.set(3, POTION, "p", "potion_resref");
        assert_eq!(r.heard(), Some(0x428));
        assert_eq!(r.slot(3).map(|s| s.ability), Some(POTION));
    }

    /// A given template is the slot's, lower-cased, without an item being held (0x0071F296: only a missing template
    /// sends the search for the item); no template and no item to give one means nothing is set (0x0071F2E5).
    #[test]
    fn set_quickslot_0x0071f230_takes_a_given_template_and_needs_an_item_for_none() {
        let mut r = Rig::new();
        r.set(4, POTION, "Potion", "Potion_Resref");
        let s = r.slot(4).expect("set from the template given");
        assert_eq!((s.tag.as_str(), s.template.as_str()), ("Potion", "potion_resref"));
        assert_eq!(s.item, OBJECT_INVALID);
        r.set(5, POTION, "Potion", "");
        assert!(r.slot(5).is_none(), "no template, no item in the backpack");
        // An item of the tag in the backpack gives its template.
        let item =
            r.w.add(ObjectType::Item, "potion", "gen_im_potion", OBJECT_INVALID, Vec3::ZERO);
        let mut data = ItemData::of(&ItemTemplate {
            stack: 1,
            ..Default::default()
        });
        data.ability = POTION;
        data.owner = r.w.pack_of(r.hero);
        r.w.insert_part(item, data);
        let pack = r.w.pack_of(r.hero);
        r.w.holdings_mut(pack).unwrap().inventory.push(item);
        r.set(5, POTION, "Potion", "");
        assert_eq!(r.slot(5).map(|s| s.template.as_str()), Some("gen_im_potion"));
    }

    /// The ability a slot held, an item ability the creature has no source for (0x0071F4A5: `RemoveAbility(ability, 4,
    /// tag, 2)`): its instance is destroyed with the slot's bar entries (`CreatureAbilities::RemoveAbility`
    /// 0x0062CF60), and its queued uses are dropped (`RemoveQueuedAbilityCommands` 0x0071E0D0). Kind 2 skips the
    /// vector's erase (the jump at 0x0071EF66 past the erase at 0x0071EFD5), so the creature still has the ability.
    #[test]
    fn set_quickslot_0x0071f230_lets_go_of_a_replaced_item_ability_with_no_source() {
        let mut r = Rig::new();
        r.put_item_slot(7, "p");
        r.hold_instance("p", OBJECT_INVALID);
        assert_eq!(r.queued_uses(), 1);
        r.set(7, SPELL, "", "");
        assert_eq!(r.slot(7).map(|s| s.ability), Some(SPELL));
        assert!(r.instances().is_empty(), "the instance is destroyed");
        assert_eq!(r.queued_uses(), 0, "its queued use is dropped");
        assert!(
            r.w.abilities(r.hero).unwrap().holds(POTION),
            "the type-4 vector keeps the ability"
        );
        assert!(
            r.w.interface().quickbars[&r.hero].dirty,
            "the bar is to be rebuilt (0x0071F47C)"
        );
    }

    /// `RemoveAbility` (0x0071EF00) lets go of an item ability a slot held only where it should, a row each: the
    /// instance is only reset (no source item) while another slot of the current bar still shows the ability for the
    /// tag (`CreatureAbilities::RemoveAbility` 0x0062CF60: `HasQuickslotFor` then `ResetAttributes` 0x00759FA0), the
    /// queued uses going all the same; it does nothing at all for an ability the creature's type-4 vector lacks
    /// (`HasAbility` 0x0071BEC0, its answer tested at 0x0071EF5B), so an instance kept for a slot after its ability was
    /// taken as a whole stays when the slot is replaced, and the queued uses stay too; an item ability that still has a
    /// source is not let go of (0x0071F4A1: `HasAbilitySource` true skips the removal).
    #[test]
    fn set_quickslot_0x0071f230_keeps_or_resets_a_replaced_item_abilitys_instance() {
        // (case, the slots holding the item ability, it has a source, the creature lost the ability, queued uses left)
        for (case, slots, source, lost, queued) in [
            ("another slot shows it", &[7, 8][..], false, false, 0),
            ("the creature lost the ability", &[7][..], false, true, 1),
            ("the ability has a source", &[7][..], true, false, 1),
        ] {
            let mut r = Rig::new();
            let item = if source {
                r.w.add(ObjectType::Item, "p", "p", OBJECT_INVALID, Vec3::ZERO)
            } else {
                OBJECT_INVALID
            };
            for slot in slots {
                r.put_item_slot(*slot, "p");
            }
            r.hold_instance("p", item);
            if lost {
                r.w.abilities_mut(r.hero)
                    .unwrap()
                    .take(crate::game::abilities::held::AbilityType::Item, POTION);
            }
            r.set(7, SPELL, "", "");
            assert_eq!(r.instances(), [("p".to_string(), item)], "{case}");
            assert_eq!(r.queued_uses(), queued, "{case}");
        }
    }

    /// An ability that is not an item's is not let go of (0x0071F490: `GetAbilityType` is not 4): a slot of the
    /// creature's own ability replaced leaves an instance without a source and the queue alone.
    #[test]
    fn set_quickslot_0x0071f230_keeps_a_replaced_ability_that_is_not_an_items() {
        let mut r = Rig::new();
        r.hold_instance("p", OBJECT_INVALID);
        r.set(9, SPELL, "", "");
        r.set(9, 504, "", "");
        assert_eq!(r.instances(), [("p".to_string(), OBJECT_INVALID)]);
        assert_eq!(r.queued_uses(), 1);
    }

    /// `NextFreeQuickslot` 0x0062AD80: SetQuickslot with slot -1 answers, for the current bar's keys, (0x0062ADDE) on
    /// an empty bar slot 1 (max(from, 1)), 0 only being reached where the bar holds keys above it; (0x0062ADD3) `from`
    /// itself below the bar's smallest key (a skill's `from` is 9); (0x0062AE97, 0x0062AEAE, 0x0062AEE6) the walk
    /// passes neighbouring keys and gaps at or below `from`, and answers max(from, lower key + 1) at the first gap
    /// above it; (0x0062AF34..0x0062AF43) with no gap above `from`, max(from, largest key + 1), keys at or below a
    /// skill's 9 with nothing above leaving it 9.
    #[test]
    fn next_free_quickslot_0x0062ad80_answers_the_first_free_key_from_from() {
        // (case, the bar's keys, the ability set at slot -1, the slot it lands in)
        for (case, keys, ability, expected) in [
            ("an empty bar", &[][..], SPELL, 1),
            ("the smallest key above from: from itself", &[1, 5][..], SPELL + 20, 0),
            ("from below the smallest key", &[3][..], SPELL + 10, 0),
            ("a skill's from, 9, below the smallest key", &[12][..], SKILL, 9),
            ("the gap after 0, 1, 2", &[0, 1, 2, 5][..], SPELL + 100, 3),
            ("a skill, the gap after 9, 10", &[0, 2, 9, 10, 13][..], SKILL, 11),
            ("a skill inside the gap of 0 and 20", &[0, 20][..], SKILL, 9),
            ("past the last key", &[0, 1, 2, 3][..], SPELL + 100, 4),
            ("a skill past its keys, 9", &[0, 3][..], SKILL, 9),
        ] {
            let mut r = Rig::new();
            for s in keys {
                r.bar().slots.insert((0, *s), QuickSlot::ability(SPELL + s));
            }
            r.set(-1, ability, "", "");
            assert_eq!(r.slot(expected).map(|s| s.ability), Some(ability), "{case}");
            assert_eq!(r.bar().slots.len(), keys.len() + 1, "{case}");
        }
    }

    /// `NextFreeQuickslot` 0x0062AD80 (0x0062AD83..0x0062AD91): only the current bar's keys count; another bar's slots
    /// leave the current one empty, so it answers max(from, 1).
    #[test]
    fn next_free_quickslot_0x0062ad80_reads_the_current_bar_only() {
        let mut r = Rig::new();
        r.bar().slots.insert((0, 1), QuickSlot::ability(SPELL));
        r.bar().slots.insert((0, 2), QuickSlot::ability(SPELL + 1));
        r.bar().current = 2;
        r.set(-1, SPELL + 100, "", "");
        assert_eq!(r.bar().slots.get(&(2, 1)).map(|s| s.ability), Some(SPELL + 100));
        assert!(!r.bar().slots.contains_key(&(2, 0)));
        r.set(-1, SPELL + 101, "", "");
        assert_eq!(
            r.bar().slots.get(&(2, 0)).map(|s| s.ability),
            Some(SPELL + 101),
            "bar 2 holds 1: 0 is below it"
        );
    }

    impl Rig {
        /// An item of `ability` in the hero's backpack, tagged `tag`, of the template `resref`.
        fn pack_item(&mut self, ability: i32, tag: &str, resref: &str) -> u32 {
            let item = self.w.add(ObjectType::Item, tag, resref, OBJECT_INVALID, Vec3::ZERO);
            let mut data = ItemData::of(&ItemTemplate {
                stack: 1,
                ..Default::default()
            });
            data.ability = ability;
            data.owner = self.w.pack_of(self.hero);
            self.w.insert_part(item, data);
            let pack = self.w.pack_of(self.hero);
            self.w.holdings_mut(pack).unwrap().inventory.push(item);
            item
        }

        fn bar(&mut self) -> &mut Quickbar {
            self.w.interface_mut().quickbars.get_mut(&self.hero).unwrap()
        }
    }

    /// 0x0071F278: a creature without party data (+0x1B4 null) is left as it is: no bar made, no slot set or cleared.
    #[test]
    fn set_quickslot_0x0071f230_leaves_a_creature_without_party_data() {
        let mut r = Rig::new();
        let area = r.w.place(r.hero).unwrap().area;
        let c = r.w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        {
            let mut f = crate::scripting::delivery::functions(&mut r.w);
            f.game.tables = Some(&ROWS);
            crate::gui::quickbar::set_quickslot(&mut f, c, 3, SPELL, "", "");
            crate::gui::quickbar::set_quickslot(&mut f, c, 3, 0, "", "");
        }
        assert!(!r.w.interface().quickbars.contains_key(&c));
    }

    /// 0x0071F287 (`ClearQuickslot` 0x0062C0F0): ability 0 empties the current bar's slot and nothing more: another
    /// bar's slot of that number stays, the bar is not marked dirty, and a slot above 49 or -1 clears nothing
    /// (0x0062C0F8).
    #[test]
    fn set_quickslot_0x0071f230_ability_0_clears_the_current_bars_slot_only() {
        let mut r = Rig::new();
        r.bar().slots.insert((0, 3), QuickSlot::ability(SPELL));
        r.bar().slots.insert((1, 3), QuickSlot::ability(SPELL));
        r.bar().slots.insert((0, 4), QuickSlot::ability(SPELL));
        r.bar().dirty = false;
        r.set(3, 0, "", "");
        assert!(r.slot(3).is_none());
        assert!(r.bar().slots.contains_key(&(1, 3)), "bar 1 is not the current bar");
        assert!(!r.bar().dirty, "a clear marks nothing to rebuild");
        r.set(-1, 0, "", "");
        r.set(QUICKSLOTS, 0, "", "");
        assert_eq!(r.bar().slots.len(), 2);
    }

    /// 0x0071F296..0x0071F2E5: given a tag and no template, the template is the resref of the item `FindAbilityItem`
    /// (0x006A6400) finds for the ability and tag (the tag matched without case), stored lower-cased; with no item of
    /// the ability nothing is set: no slot, no training event, the bar not marked dirty.
    #[test]
    fn set_quickslot_0x0071f230_without_a_template_takes_the_found_items() {
        let mut r = Rig::new();
        r.training();
        r.bar().dirty = false;
        r.set(5, POTION, "Potion", "");
        assert!(r.slot(5).is_none(), "no item in the pack");
        assert_eq!(r.heard(), None);
        assert!(!r.bar().dirty);
        r.pack_item(POTION, "potion", "Gen_Im_Potion");
        r.set(5, POTION, "Potion", "");
        let s = r.slot(5).expect("set from the item's template");
        assert_eq!((s.tag.as_str(), s.template.as_str()), ("Potion", "gen_im_potion"));
        assert_eq!(r.heard(), Some(0x428));
    }

    /// 0x0071F30C: a passive ability (abi_base UseType 3) is refused before anything changes: the slot's record, the
    /// bar's dirty flag and the training are left as they are.
    #[test]
    fn set_quickslot_0x0071f230_refuses_a_passive_ability() {
        let mut r = Rig::new();
        r.training();
        r.bar().slots.insert((0, 2), QuickSlot::ability(SPELL));
        r.bar().dirty = false;
        r.set(2, PASSIVE, "p", "potion_resref");
        r.set(-1, PASSIVE, "", "");
        assert_eq!(r.slot(2).map(|s| s.ability), Some(SPELL));
        assert_eq!(r.bar().slots.len(), 1);
        assert!(!r.bar().dirty);
        assert_eq!(r.heard(), None);
    }

    /// 0x0071F334 (`HasQuickslotFor` 0x0062ACA0): slot -1 sets nothing where the current bar holds the ability for the
    /// tag, an empty tag matching any slot of it; a tag in another case is another slot's, so it is set.
    #[test]
    fn set_quickslot_0x0071f230_first_free_sets_nothing_for_an_ability_held() {
        let mut r = Rig::new();
        r.training();
        r.put_item_slot(2, "p");
        r.bar().dirty = false;
        r.set(-1, POTION, "p", "potion_resref");
        r.set(-1, POTION, "", "");
        assert_eq!(r.bar().slots.len(), 1);
        assert_eq!(r.heard(), None, "nothing set, nothing heard");
        assert!(!r.bar().dirty);
        r.set(-1, POTION, "P", "potion_resref");
        assert_eq!(
            r.slot(0).map(|s| (s.ability, s.tag.clone())),
            Some((POTION, "P".to_string())),
            "the first free slot of a bar holding slot 2"
        );
    }

    /// 0x0071F33C..0x0071F354: slot -1 takes `NextFreeQuickslot` from 9 for a skill (AbilityType 3) and from 0 for any
    /// other: an empty bar's skill goes to 9, the next skill past a held 9 to 10, and another ability to 0 below them.
    #[test]
    fn set_quickslot_0x0071f230_first_free_starts_a_skill_at_9() {
        let mut r = Rig::new();
        r.set(-1, SKILL, "", "");
        assert_eq!(r.slot(9).map(|s| s.ability), Some(SKILL));
        r.set(-1, SKILL + 10, "", "");
        assert_eq!(r.slot(0).map(|s| s.ability), Some(SKILL + 10), "AbilityType 0: from 0");
        let mut r = Rig::new();
        r.bar().slots.insert((0, 9), QuickSlot::ability(SPELL));
        r.set(-1, SKILL, "", "");
        assert_eq!(r.slot(10).map(|s| s.ability), Some(SKILL), "9 held: the next free");
        r.set(-1, SPELL + 10, "", "");
        assert_eq!(r.slot(0).map(|s| s.ability), Some(SPELL + 10));
    }

    /// 0x0071F363 (`JA`, unsigned): a slot above 49, given (50, or a negative one other than -1) or found on a full
    /// bar, is refused, before the training event.
    #[test]
    fn set_quickslot_0x0071f230_refuses_a_slot_above_49() {
        let mut r = Rig::new();
        r.training();
        r.set(QUICKSLOTS, POTION, "p", "potion_resref");
        r.set(-2, POTION, "p", "potion_resref");
        assert!(r.bar().slots.is_empty());
        for s in 0..QUICKSLOTS {
            r.bar().slots.insert((0, s), QuickSlot::ability(SPELL + 100 + s));
        }
        r.bar().dirty = false;
        r.set(-1, POTION, "p", "potion_resref");
        assert_eq!(r.bar().slots.len(), QUICKSLOTS as usize);
        assert!(!r.bar().slots.values().any(|s| s.ability == POTION));
        assert!(!r.bar().dirty);
        assert_eq!(r.heard(), None);
    }

    /// SetQuickslot (0x0071F230) writes the slot's record, each a section: 0x0071F458..0x0071F46F: it holds the
    /// ability, the tag as given (case kept) and the template lower-cased, with a tag or without one;
    /// 0x0071F3EC..0x0071F3FD: a record already in the slot is reused, so its kept reason (+0x64) and changed mark
    /// (+0x68) stay as they were; 0x0071F3FF..0x0071F441 (`QuickslotEntry::QuickslotEntry` 0x00629FD0): a slot with no
    /// record gets a new one, its reason -1 (0x0062A01B) and marked changed (0x0062A022); 0x0071F47C: a set slot marks
    /// the party data dirty (+0x2C), so the bar is rebuilt.
    #[test]
    fn set_quickslot_0x0071f230_writes_the_slots_record() {
        let mut r = Rig::new();
        r.set(4, SPELL, "", "Some_Template");
        let s = r.slot(4).unwrap();
        assert_eq!(
            (s.ability, s.tag.as_str(), s.template.as_str()),
            (SPELL, "", "some_template")
        );
        r.set(4, POTION, "PoTion", "Potion_Resref");
        let s = r.slot(4).unwrap();
        assert_eq!(
            (s.ability, s.tag.as_str(), s.template.as_str()),
            (POTION, "PoTion", "potion_resref")
        );
        r.set(4, SPELL, "", "");
        let s = r.slot(4).unwrap();
        assert_eq!(
            (s.tag.as_str(), s.template.as_str()),
            ("", ""),
            "the old copies overwritten"
        );

        let mut r = Rig::new();
        let mut s = QuickSlot::ability(SPELL);
        s.reason = 7;
        s.changed = false;
        r.bar().slots.insert((0, 4), s);
        r.set(4, SPELL + 10, "", "");
        let s = r.slot(4).unwrap();
        assert_eq!(
            (s.ability, s.reason, s.changed),
            (SPELL + 10, 7, false),
            "a reused record"
        );

        let mut r = Rig::new();
        r.bar().dirty = false;
        r.set(5, SPELL, "", "");
        let s = r.slot(5).unwrap();
        assert_eq!((s.reason, s.changed), (-1, true), "a new record");
        assert!(r.bar().dirty, "the set marks the bar dirty");
    }

    /// `HandleMessage_SetQuickslotMessage` 0x006A74B0 (0x006A74F3): the message's slot, ability, tag and template go to
    /// SetQuickslot's rule; the slot holds them, and ability 0 empties it; a given template (+0x2C) is the slot's,
    /// lower-cased, with no item held (SetQuickslot 0x0071F296).
    #[test]
    fn handle_message_set_quickslot_message_0x006a74b0_sets_the_slot_by_set_quickslots_rule() {
        let mut r = Rig::new();
        let hero = r.hero;
        r.handle(hero, 3, SPELL, "", "");
        assert_eq!(r.slot(3).map(|s| s.ability), Some(SPELL));
        r.handle(hero, 3, 0, "", "");
        assert!(r.slot(3).is_none(), "ability 0 empties the slot");
        r.handle(hero, 4, POTION, "Potion", "Potion_Resref");
        let s = r.slot(4).expect("set from the message's template");
        assert_eq!(
            (s.ability, s.tag.as_str(), s.template.as_str(), s.item),
            (POTION, "Potion", "potion_resref", OBJECT_INVALID)
        );
    }

    /// 0x006A7501 (`RebuildQuickbar` 0x00719AB0): after the set the bar is rebuilt, so the item slot set has its
    /// (ability, tag) instance and the bar is clean; SetQuickslot alone leaves it dirty with no instance.
    #[test]
    fn handle_message_set_quickslot_message_0x006a74b0_rebuilds_the_bar_after_the_set() {
        let mut r = Rig::new();
        let hero = r.hero;
        r.set(4, POTION, "Potion", "potion_resref");
        assert!(
            r.w.interface().quickbars[&hero].dirty
                && crate::game::party::item_abilities::instance_of(&r.w, hero, POTION, "Potion").is_none(),
            "SetQuickslot alone rebuilds nothing"
        );
        let mut r = Rig::new();
        let hero = r.hero;
        r.handle(hero, 4, POTION, "Potion", "potion_resref");
        assert!(!r.w.interface().quickbars[&hero].dirty, "the rebuild cleared it");
        assert!(crate::game::party::item_abilities::instance_of(&r.w, hero, POTION, "Potion").is_some());
    }

    /// 0x006A750F (`UpdateQuickbarUsable` 0x0071D4A0): one step of the usable marks for the controlled creature, its
    /// cursor moving on from 0 while below the bar's slot count less one, then back to 0.
    #[test]
    fn handle_message_set_quickslot_message_0x006a74b0_steps_the_usable_marks() {
        let mut r = Rig::new();
        let hero = r.hero;
        r.set(2, SPELL, "", "");
        assert!(!r.w.interface().quickbar_cursor.contains_key(&hero));
        r.handle(hero, 3, SPELL, "", "");
        assert_eq!(
            r.w.interface().quickbar_cursor.get(&hero),
            Some(&1),
            "two slots: 0 to 1"
        );
        r.handle(hero, 5, SPELL, "", "");
        assert_eq!(
            r.w.interface().quickbar_cursor.get(&hero),
            Some(&2),
            "three slots: 1 to 2"
        );
        r.handle(hero, 6, SPELL, "", "");
        assert_eq!(r.w.interface().quickbar_cursor.get(&hero), Some(&3));
        r.handle(hero, 6, SPELL, "", "");
        assert_eq!(
            r.w.interface().quickbar_cursor.get(&hero),
            Some(&0),
            "at the count less one: back to 0"
        );
    }

    /// 0x006A74F8..0x006A750F follow the set unconditionally: a slot SetQuickslot refuses (above 49, 0x0071F363) still
    /// has the dirty bar rebuilt and the cursor stepped.
    #[test]
    fn handle_message_set_quickslot_message_0x006a74b0_rebuilds_and_steps_after_a_refused_set() {
        let mut r = Rig::new();
        let hero = r.hero;
        assert!(r.w.interface().quickbars[&hero].dirty, "fixture: a new bar is dirty");
        r.handle(hero, QUICKSLOTS, SPELL, "", "");
        assert!(r.w.interface().quickbars[&hero].slots.is_empty(), "the slot is refused");
        assert!(!r.w.interface().quickbars[&hero].dirty, "the bar was rebuilt");
        assert_eq!(
            r.w.interface().quickbar_cursor.get(&hero),
            Some(&1),
            "an empty bar's cursor counts on"
        );
    }

    /// 0x0071F278, 0x00719AB6, 0x0071D4B4: a creature without party data is left as it is: no slot, no bar, no cursor.
    #[test]
    fn handle_message_set_quickslot_message_0x006a74b0_leaves_a_creature_without_party_data() {
        let mut r = Rig::new();
        let area = r.w.place(r.hero).unwrap().area;
        let c = r.w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        r.handle(c, 3, SPELL, "", "");
        assert!(!r.w.interface().quickbars.contains_key(&c));
        assert!(!r.w.interface().quickbar_cursor.contains_key(&c));
    }

    /// `GameModeExplore::HandleMessage_SetQuickslotMessage` 0x0070BE30 (0x0070BE3F, 0x0070BE4B): an id that is a
    /// creature has the message handed to its handler (0x006A74B0) as it is: the slot holds the message's ability, tag
    /// and lower-cased template, the bar is rebuilt (clean, the item ability's instance made) and the usable cursor
    /// stepped.
    #[test]
    fn game_mode_explore_handle_message_set_quickslot_message_0x0070be30_hands_a_creature_the_message() {
        let mut r = Rig::new();
        let hero = r.hero;
        r.set(2, SPELL, "", "");
        r.explore(hero, 4, POTION, "Potion", "Potion_Resref");
        let s = r.slot(4).expect("the creature's handler set it");
        assert_eq!(
            (s.ability, s.tag.as_str(), s.template.as_str()),
            (POTION, "Potion", "potion_resref")
        );
        assert!(
            !r.w.interface().quickbars[&hero].dirty,
            "the creature's handler rebuilt the bar"
        );
        assert!(crate::game::party::item_abilities::instance_of(&r.w, hero, POTION, "Potion").is_some());
        assert_eq!(
            r.w.interface().quickbar_cursor.get(&hero),
            Some(&1),
            "one step of the usable marks"
        );
    }

    /// `GameModeExplore::HandleMessage_SetQuickslotMessage` 0x0070BE30, 0x0070BE46 (`GetCreatureById` 0x005D58C0 null):
    /// an object that is no creature is not handed the message, nor is an id no object has (a creature gone, its bar
    /// still kept): a bar kept under its id is neither set, rebuilt nor stepped, though dirty, and the hero's own bar
    /// is untouched.
    #[test]
    fn game_mode_explore_handle_message_set_quickslot_message_0x0070be30_ignores_what_is_no_creature() {
        for case in ["an object that is no creature", "an id no object has"] {
            let mut r = Rig::new();
            let hero = r.hero;
            let id = if case == "an id no object has" {
                let gone = 0x7FFF_FFF0;
                assert!(r.w.get(gone).is_none(), "fixture: no object of that id");
                gone
            } else {
                let area = r.w.place(hero).unwrap().area;
                r.w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO)
            };
            r.w.interface_mut().quickbars.entry(id).or_default().dirty = true;
            r.explore(id, 3, SPELL, "", "");
            let bar = &r.w.interface().quickbars[&id];
            assert!(bar.slots.is_empty(), "{case}: no slot set");
            assert!(bar.dirty, "{case}: not rebuilt");
            assert!(
                !r.w.interface().quickbar_cursor.contains_key(&id),
                "{case}: not stepped"
            );
            assert!(r.slot(3).is_none(), "{case}: the hero's bar is not set");
            assert!(r.w.interface().quickbars[&hero].dirty, "{case}: nor rebuilt");
        }
    }

    /// 0x0070BE50 `MOV AL,1`: the message is handled whether or not a creature was found.
    #[test]
    fn game_mode_explore_handle_message_set_quickslot_message_0x0070be30_always_handles_the_message() {
        let mut r = Rig::new();
        let hero = r.hero;
        let area = r.w.place(hero).unwrap().area;
        let p = r.w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        assert!(r.explore(hero, 3, SPELL, "", ""), "a creature");
        assert!(
            r.explore(hero, QUICKSLOTS, SPELL, "", ""),
            "a creature whose set is refused"
        );
        assert!(r.explore(p, 3, SPELL, "", ""), "no creature");
        assert!(r.explore(0x7FFF_FFF0, 3, SPELL, "", ""), "no object");
    }

    /// `HandleMessage_SwitchWeaponSetMessage` 0x006AB380 (0x006AB388, 0x006AB398): a creature attacking has its
    /// commands cleared the hard way, the queued ones and the one under way, before the switch.
    #[test]
    fn handle_message_switch_weapon_set_message_0x006ab380_clears_an_attack() {
        let mut r = Rig::new();
        r.doing(crate::game::commands::ATTACK, vec![CommandData::default()]);
        r.switch();
        let o = r.w.orders(r.hero).unwrap();
        assert!(o.current.is_none(), "the attack ended");
        assert!(o.commands.is_empty(), "the queue cleared");
        assert_eq!(r.weapon_set(), 1);
    }

    /// 0x006AB38D: an ability's use (USE_ABILITY, 0x19) is cleared as an attack is.
    #[test]
    fn handle_message_switch_weapon_set_message_0x006ab380_clears_an_ability_use() {
        let mut r = Rig::new();
        r.doing(USE_ABILITY, vec![CommandData::default()]);
        r.switch();
        let o = r.w.orders(r.hero).unwrap();
        assert!(o.current.is_none());
        assert!(o.commands.is_empty());
    }

    /// 0x006AB390: any other command, or none, is left as it is, the one under way and the queue; the type asked is the
    /// command under way's alone (`GetCurrentCommandType` 0x0073C600), so an attack queued and not begun clears
    /// nothing.
    #[test]
    fn handle_message_switch_weapon_set_message_0x006ab380_leaves_other_commands() {
        let mut r = Rig::new();
        r.doing(3, vec![CommandData::default()]);
        r.switch();
        assert_eq!(
            r.w.orders(r.hero).unwrap().current.as_ref().map(|c| c.kind),
            Some(3),
            "another command stays"
        );
        assert_eq!(r.w.orders(r.hero).unwrap().commands.len(), 1, "its queue stays");
        r.w.orders_mut(r.hero).unwrap().current = None;
        r.w.orders_mut(r.hero).unwrap().commands.clear();
        r.switch();
        assert_eq!(r.weapon_set(), 0, "with nothing to do the set still switches");
        let o = r.w.orders_mut(r.hero).unwrap();
        o.commands = vec![
            CommandData {
                kind: crate::game::commands::ATTACK,
                ..CommandData::default()
            },
            CommandData::default(),
        ]
        .into();
        r.switch();
        assert_eq!(
            r.w.orders(r.hero).unwrap().commands.len(),
            2,
            "an attack queued and not begun is not the command under way"
        );
    }

    /// `ClearAllCommands(1, 0)` 0x0073C930 (0x0073C985): the hard clear keeps a static queued command.
    #[test]
    fn handle_message_switch_weapon_set_message_0x006ab380_keeps_a_static_queued_command() {
        let mut r = Rig::new();
        let kept = CommandData {
            kind: 7,
            is_static: true,
            ..CommandData::default()
        };
        r.doing(crate::game::commands::ATTACK, vec![CommandData::default(), kept]);
        r.switch();
        let o = r.w.orders(r.hero).unwrap();
        assert!(o.current.is_none());
        let left: Vec<(i32, bool)> = o.commands.iter().map(|c| (c.kind, c.is_static)).collect();
        assert_eq!(left, [(7, true)]);
    }

    /// 0x006AB3A1 (`ForScript_SwitchWeaponSet(-1)`): each message switches to the next set, wrapping, cleared or not.
    #[test]
    fn handle_message_switch_weapon_set_message_0x006ab380_switches_to_the_next_set() {
        let mut r = Rig::new();
        assert_eq!(r.weapon_set(), 0);
        r.switch();
        assert_eq!(r.weapon_set(), 1);
        r.doing(crate::game::commands::ATTACK, vec![]);
        r.switch();
        assert_eq!(r.weapon_set(), 0, "after the clear, back to the first");
    }

    /// 0x006AB3B3 (`UpdateQuickbarUsable` 0x0071D4A0): the controlled creature's quickbar takes one step of its usable
    /// marks each message.
    #[test]
    fn handle_message_switch_weapon_set_message_0x006ab380_steps_the_usable_marks() {
        let mut r = Rig::new();
        assert!(!r.w.interface().quickbar_cursor.contains_key(&r.hero));
        r.switch();
        assert_eq!(
            r.w.interface().quickbar_cursor.get(&r.hero),
            Some(&1),
            "an empty bar's cursor counts on"
        );
        r.switch();
        assert_eq!(r.w.interface().quickbar_cursor.get(&r.hero), Some(&2));
    }

    /// An ability whose use conditions are melee and shield (abi_base `Conditions` 0x1 | 0x2, combat.rs's weapon bits).
    const MELEE_AND_SHIELD: i32 = 503;

    /// bitm_base rows: a staff (its `Type` 5, no melee weapon) and a shield (its `Type` 3).
    const STAFF_BASE: i32 = 5;

    const SHIELD_BASE: i32 = 3;

    /// The rows the refresh's `CanUseAbility` reads: the potion an item ability (AbilityType 4), the melee-and-shield
    /// ability's conditions, and the hands' bitm_base `Type`s.
    const REFRESH_ROWS: crate::test_support::Tables = crate::test_support::Tables {
        ints: &[
            (1, "AbilityType", POTION, 4),
            (1, "Conditions", MELEE_AND_SHIELD, 0x1 | 0x2),
            (6, "Type", STAFF_BASE, 5),
            (6, "Type", SHIELD_BASE, 3),
        ],
        ..crate::test_support::Tables::NONE
    };

    /// The hero, controlled, with a quickbar whose current bar is `current`, holding `slots`.
    fn refresh_bar(current: i32, slots: &[((i32, i32), QuickSlot)]) -> (World, u32) {
        let (mut w, _) = world();
        let hero = w.hero();
        crate::game::party::selection::set_selection(&mut w, hero, false);
        let bar = Quickbar {
            current,
            slots: slots.iter().cloned().collect(),
            ..Quickbar::default()
        };
        w.interface_mut().quickbars.insert(hero, bar);
        (w, hero)
    }

    /// A slot of `ability` (tagged `tag`) whose record keeps `reason`, marked `changed`.
    fn kept(ability: i32, tag: &str, reason: i32, changed: bool) -> QuickSlot {
        let mut s = tagged(ability, tag);
        s.reason = reason;
        s.changed = changed;
        s
    }

    /// One step of the usable marks (`UpdateQuickbarUsable` 0x0071D4A0), which refreshes the cursor's record.
    fn refresh_step(w: &mut World, o: u32) {
        let mut f = crate::scripting::delivery::functions(w);
        f.game.tables = Some(&REFRESH_ROWS);
        update_quickbar_usable(&mut f, o);
    }

    /// The record's kept reason (+0x64) and changed mark (+0x68).
    fn marks(w: &World, o: u32, key: (i32, i32)) -> (i32, bool) {
        let s = &w.interface().quickbars[&o].slots[&key];
        (s.reason, s.changed)
    }

    /// 0x0071D1CA: the map walked is the current bar's (+0x14C + 20 x +0x1B0), whether one record is asked or all; a
    /// record of another bar keeps its reason and its mark.
    #[test]
    fn refresh_quickslot_usable_0x0071d1b0_walks_the_current_bar_only() {
        let (mut w, hero) = refresh_bar(
            1,
            &[
                ((0, 0), kept(POTION, "p", 7, true)),
                ((1, 0), kept(POTION, "p", -1, false)),
                ((1, 1), kept(POTION, "p", -1, false)),
                ((1, 2), kept(POTION, "p", -1, false)),
            ],
        );
        refresh_step(&mut w, hero);
        assert_eq!(marks(&w, hero, (1, 0)), (REASON_NO_ITEM, true));
        assert_eq!(marks(&w, hero, (0, 0)), (7, true), "bar 0 is not asked");
        // At the bar's last position the reasons are published, a changed record refreshing all (all = 1).
        w.interface_mut().quickbar_cursor.insert(hero, 2);
        refresh_step(&mut w, hero);
        assert_eq!(marks(&w, hero, (1, 1)), (REASON_NO_ITEM, true));
        assert_eq!(marks(&w, hero, (0, 0)), (7, true), "nor when all are");
    }

    /// 0x0071D21B..0x0071D22E: with all = 0 only the record whose rank in the bar's slot order is the cursor (+0x1BC)
    /// is asked, not the record of that slot number; the others keep their reason and their mark.
    #[test]
    fn refresh_quickslot_usable_0x0071d1b0_asks_only_the_record_at_the_cursor() {
        let (mut w, hero) = refresh_bar(
            0,
            &[
                ((0, 3), kept(POTION, "p", -1, false)),
                ((0, 7), kept(POTION, "p", -1, false)),
                ((0, 9), kept(POTION, "p", -1, false)),
            ],
        );
        w.interface_mut().quickbar_cursor.insert(hero, 1);
        refresh_step(&mut w, hero);
        assert_eq!(marks(&w, hero, (0, 7)), (REASON_NO_ITEM, true), "the second record");
        assert_eq!(marks(&w, hero, (0, 3)), (-1, false));
        assert_eq!(marks(&w, hero, (0, 9)), (-1, false));
    }

    /// 0x0071D214: with all = 1 (the publish's call, 0x0071D369, where a record is marked changed) every record of the
    /// bar is asked; the cursor's, asked again, now keeps the same reason, so its mark is cleared.
    #[test]
    fn refresh_quickslot_usable_0x0071d1b0_with_all_asks_every_record() {
        let slots = [
            ((0, 0), kept(POTION, "p", -1, false)),
            ((0, 1), kept(POTION, "p", -1, false)),
            ((0, 2), kept(POTION, "p", -1, false)),
        ];
        let (mut w, hero) = refresh_bar(0, &slots);
        w.interface_mut().quickbar_cursor.insert(hero, 2);
        refresh_step(&mut w, hero);
        assert_eq!(marks(&w, hero, (0, 0)), (REASON_NO_ITEM, true));
        assert_eq!(marks(&w, hero, (0, 1)), (REASON_NO_ITEM, true));
        assert_eq!(marks(&w, hero, (0, 2)), (REASON_NO_ITEM, false));
        // No record changed by the cursor's ask: the publish asks no other.
        let mut slots = slots;
        slots[2].1.reason = REASON_NO_ITEM;
        let (mut w, hero) = refresh_bar(0, &slots);
        w.interface_mut().quickbar_cursor.insert(hero, 2);
        refresh_step(&mut w, hero);
        assert_eq!(marks(&w, hero, (0, 0)), (-1, false));
        assert_eq!(marks(&w, hero, (0, 1)), (-1, false));
    }

    /// 0x0071D258..0x0071D26C: the reason is -1 before the ask and is kept as `CanUseAbility` leaves it: its refusal's
    /// reason (no item, 0x0071CF28); -1 where it writes nothing (ability 0, 0x0071CED6; a cooldown with no stray
    /// reason, 0x0071D126; a usable ability), replacing the reason kept before.
    #[test]
    fn refresh_quickslot_usable_0x0071d1b0_keeps_the_reason_written_or_minus_1() {
        const COOLING: i32 = 504;
        let (mut w, hero) = refresh_bar(
            0,
            &[
                ((0, 0), kept(POTION, "p", 7, false)),
                ((0, 1), kept(0, "", 7, false)),
                ((0, 2), kept(COOLING, "", 7, false)),
                ((0, 3), kept(SPELL, "", 7, false)),
                ((0, 4), kept(SPELL, "", 7, false)),
            ],
        );
        w.clock_mut().now = 1.0;
        w.abilities_mut(hero)
            .unwrap()
            .cooldowns_mut()
            .running(COOLING, "", 5.0, 4.0);
        for _ in 0..4 {
            refresh_step(&mut w, hero);
        }
        assert_eq!(marks(&w, hero, (0, 0)), (REASON_NO_ITEM, true));
        assert_eq!(marks(&w, hero, (0, 1)), (-1, true), "ability 0");
        assert_eq!(marks(&w, hero, (0, 2)), (-1, true), "on cooldown");
        assert_eq!(marks(&w, hero, (0, 3)), (-1, true), "usable");
        assert_eq!(marks(&w, hero, (0, 4)), (7, false), "not yet asked");
    }

    /// 0x0071D265..0x0071D26C: the reason is kept whatever `CanUseAbility` answers, so a usable ability keeps the stray
    /// reason its use conditions wrote (melee failing at 0x0071C41D before shield passes): a staff and a shield in
    /// hand.
    #[test]
    fn refresh_quickslot_usable_0x0071d1b0_a_usable_ability_keeps_its_stray_reason() {
        let (mut w, hero) = refresh_bar(
            0,
            &[
                ((0, 0), kept(MELEE_AND_SHIELD, "", -1, false)),
                ((0, 1), kept(SPELL, "", -1, false)),
            ],
        );
        for (base, slot) in [
            (STAFF_BASE, crate::game::items::SLOT_MAIN),
            (SHIELD_BASE, crate::game::items::SLOT_OFFHAND),
        ] {
            let i = w.add(ObjectType::Item, "hand", "hand", OBJECT_INVALID, Vec3::ZERO);
            let mut data = ItemData::of(&ItemTemplate {
                base_item: base,
                stack: 1,
                ..Default::default()
            });
            data.owner = hero;
            w.insert_part(i, data);
            w.holdings_mut(hero).unwrap().equipped.insert(slot, i);
        }
        {
            let mut f = crate::scripting::delivery::functions(&mut w);
            f.game.tables = Some(&REFRESH_ROWS);
            assert_eq!(
                quickslot_usable(&mut f, hero, 0),
                Ok(()),
                "fixture: the ability is usable"
            );
        }
        refresh_step(&mut w, hero);
        assert_eq!(marks(&w, hero, (0, 0)), (REASON_MELEE, true));
    }

    /// 0x0071D269..0x0071D272: the mark is whether the new reason differs from the one kept before, so a record asked
    /// again to the same reason is unmarked, and one whose reason changes is marked.
    #[test]
    fn refresh_quickslot_usable_0x0071d1b0_marks_a_record_whose_reason_changed() {
        let (mut w, hero) = refresh_bar(
            0,
            &[
                ((0, 0), kept(POTION, "p", REASON_NO_ITEM, true)),
                ((0, 1), kept(POTION, "p", -1, false)),
                ((0, 2), kept(SPELL, "", -1, true)),
                ((0, 3), kept(SPELL, "", -1, false)),
            ],
        );
        for _ in 0..3 {
            refresh_step(&mut w, hero);
        }
        assert_eq!(marks(&w, hero, (0, 0)), (REASON_NO_ITEM, false), "the same reason");
        assert_eq!(marks(&w, hero, (0, 1)), (REASON_NO_ITEM, true), "-1 to no item");
        assert_eq!(marks(&w, hero, (0, 2)), (-1, false), "-1 again");
    }

    /// 0x0071D24C: the record's own tag (+4) is the tag asked, so of two slots of one item ability only the one whose
    /// tag the creature has a source for escapes the no-item reason.
    #[test]
    fn refresh_quickslot_usable_0x0071d1b0_asks_with_the_records_tag() {
        let (mut w, hero) = refresh_bar(
            0,
            &[
                ((0, 0), kept(POTION, "p", -1, false)),
                ((0, 1), kept(POTION, "q", -1, false)),
                ((0, 2), kept(SPELL, "", -1, false)),
            ],
        );
        let item = w.add(ObjectType::Item, "p", "p", OBJECT_INVALID, Vec3::ZERO);
        w.party_state_mut().item_abilities.insert(
            hero,
            vec![ItemInstance {
                ability: POTION,
                tag: "p".into(),
                item,
            }],
        );
        refresh_step(&mut w, hero);
        refresh_step(&mut w, hero);
        assert_ne!(marks(&w, hero, (0, 0)).0, REASON_NO_ITEM, "a source for p");
        assert_eq!(marks(&w, hero, (0, 1)), (REASON_NO_ITEM, true), "none for q");
    }

    /// The hero controlled, with an empty bar, and another creature `c` beside it with a bar holding `slots` (dirty, as
    /// made); no selected character.
    fn selectable(slots: &[((i32, i32), QuickSlot)]) -> (World, u32, u32) {
        let (mut w, hero) = refresh_bar(0, &[]);
        let area = w.place(hero).unwrap().area;
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let bar = Quickbar {
            slots: slots.iter().cloned().collect(),
            ..Quickbar::default()
        };
        w.interface_mut().quickbars.insert(c, bar);
        w.interface_mut().selected_char = None;
        (w, hero, c)
    }

    /// `SetSelectedChar` (0x0060C830) with `o`, the abilities' rows at hand.
    fn select(w: &mut World, o: u32) {
        let mut f = crate::scripting::delivery::functions(w);
        f.game.tables = Some(&REFRESH_ROWS);
        set_selected_char(&mut f, o);
    }

    /// `o`'s item-ability instances, as (ability, tag, source item).
    fn instances(w: &World, o: u32) -> Vec<(i32, String, u32)> {
        w.party_state().item_abilities.get(&o).map_or_else(Vec::new, |l| {
            l.iter().map(|i| (i.ability, i.tag.clone(), i.item)).collect()
        })
    }

    /// 0x0060C847: the GUI system's `SelectedChar` (+0x15C) is set to the id passed before `GetCreatureById`
    /// (0x0060C857) is asked, so an id the app does not have is the selection too.
    #[test]
    fn set_selected_char_0x0060c830_sets_the_selected_character() {
        let (mut w, _, c) = selectable(&[]);
        select(&mut w, c);
        assert_eq!(w.interface().selected_char, Some(c));
        let unknown = c + 1000;
        select(&mut w, unknown);
        assert_eq!(w.interface().selected_char, Some(unknown));
    }

    /// 0x0060C873: one step of the usable marks for the creature, which the new selection lets through
    /// `UpdateQuickbarUsable` (0x0071D50F): the record at the cursor refreshed and the cursor moved on. The same step
    /// asked before the selection, of a creature neither controlled nor selected, does nothing.
    #[test]
    fn set_selected_char_0x0060c830_steps_the_new_selections_usable_marks() {
        let (mut w, _, c) = selectable(&[
            ((0, 0), kept(POTION, "p", -1, false)),
            ((0, 1), kept(POTION, "p", -1, false)),
        ]);
        refresh_step(&mut w, c);
        assert_eq!(w.interface().quickbar_cursor.get(&c), None, "not yet selected");
        assert_eq!(marks(&w, c, (0, 0)), (-1, false));
        select(&mut w, c);
        assert_eq!(w.interface().quickbar_cursor.get(&c), Some(&1));
        assert_eq!(marks(&w, c, (0, 0)), (REASON_NO_ITEM, true));
        assert_eq!(marks(&w, c, (0, 1)), (-1, false), "one record a step");
    }

    /// 0x0060C87A: the creature's dirty bar is rebuilt (`RebuildQuickbar` 0x00719AB0 → 0x0062E680): its item slot with
    /// a template gets its instance, with no source item, and the bar is clean.
    #[test]
    fn set_selected_char_0x0060c830_rebuilds_a_dirty_bar() {
        let (mut w, _, c) = selectable(&[((0, 0), item_slot(POTION, "p", "p_resref"))]);
        assert!(w.interface().quickbars[&c].dirty);
        select(&mut w, c);
        assert!(!w.interface().quickbars[&c].dirty);
        assert_eq!(instances(&w, c), [(POTION, "p".to_string(), OBJECT_INVALID)]);
    }

    /// 0x0060C873 then 0x0060C87A: one call takes both, the usable step and then the rebuild; a second selection of the
    /// same creature steps again and leaves the clean bar alone (0x0062E686), its one instance kept.
    #[test]
    fn set_selected_char_0x0060c830_steps_then_rebuilds() {
        let (mut w, _, c) = selectable(&[
            ((0, 0), item_slot(POTION, "p", "p_resref")),
            ((0, 1), item_slot(POTION, "p", "p_resref")),
            ((0, 2), item_slot(POTION, "p", "p_resref")),
        ]);
        select(&mut w, c);
        assert_eq!(w.interface().quickbar_cursor.get(&c), Some(&1));
        assert_eq!(marks(&w, c, (0, 0)).0, REASON_NO_ITEM, "an instance with no source");
        assert!(!w.interface().quickbars[&c].dirty);
        select(&mut w, c);
        assert_eq!(w.interface().quickbar_cursor.get(&c), Some(&2));
        assert_eq!(instances(&w, c).len(), 1);
    }

    /// 0x0060C85E (no creature by the id) and the party data's null tests (0x0071D4B4, 0x00719AB6): an unknown id or a
    /// creature without the party's data gets no quickbar work, no cursor and no bar; the controlled creature's bar is
    /// not touched for it.
    #[test]
    fn set_selected_char_0x0060c830_does_no_quickbar_work_without_party_data() {
        let (mut w, hero, c) = selectable(&[]);
        w.interface_mut().quickbars.remove(&c);
        select(&mut w, c);
        assert_eq!(w.interface().selected_char, Some(c));
        assert!(!w.interface().quickbars.contains_key(&c));
        assert_eq!(w.interface().quickbar_cursor.get(&c), None);
        let unknown = c + 1000;
        select(&mut w, unknown);
        assert!(!w.interface().quickbars.contains_key(&unknown));
        assert_eq!(w.interface().quickbar_cursor.get(&unknown), None);
        assert_eq!(w.interface().quickbar_cursor.get(&hero), None);
        assert!(
            w.interface().quickbars[&hero].dirty,
            "the controlled creature's bar is not rebuilt"
        );
    }

    /// The hero and one member active, and one member AVAILABLE (in the pool, out of the active party), all in one
    /// area.
    fn gui_party() -> (World, u32, u32, u32) {
        let (mut w, area) = world();
        let hero = w.hero();
        w.activity_mut(hero).unwrap().active = true;
        crate::game::party::membership::set_follower_state(&mut w, hero, crate::game::party::membership::ACTIVE);
        let member = w.add(ObjectType::Creature, "m", "m", area, Vec3::ZERO);
        crate::game::party::membership::set_follower_state(&mut w, member, crate::game::party::membership::ACTIVE);
        let benched = w.add(ObjectType::Creature, "b", "b", area, Vec3::ZERO);
        crate::game::party::membership::set_follower_state(&mut w, benched, crate::game::party::membership::AVAILABLE);
        (w, hero, member, benched)
    }

    /// Whether the creature's effects-dirty byte (+0xC3D) is still set: the pool member's state not yet refreshed.
    fn dirty(w: &World, o: u32) -> bool {
        w.creature_data(o).timers.effects_dirty
    }

    /// The money events queued, as (target, creator, ints).
    fn money_events(w: &mut World) -> Vec<(u32, u32, Vec<i32>)> {
        std::iter::from_fn(|| w.next_due_to())
            .filter(|(_, q)| q.event.kind == crate::game::party::member_gui_stats::PARTY_MONEY_CHANGED)
            .map(|(to, q)| (to, q.event.creator, q.event.data.ints().to_vec()))
            .collect()
    }

    /// `CCCreature::RefreshIsInParty` (0x006BD4D0), its Combatant = 0 block: the creature's quickbar takes one step of
    /// its usable marks (CALL 0x006BD6B0) and its dirty bar is rebuilt (CALL 0x006BD6BE), each client update that runs;
    /// a creature without the party's data gets neither.
    #[test]
    fn refresh_is_in_party_0x006bd4d0_steps_and_rebuilds_the_quickbar() {
        let (mut w, hero, member, _) = gui_party();
        w.interface_mut().quickbars.insert(hero, Quickbar::default());
        w.interface_mut().quickbars.remove(&member);
        w.interface_mut().selected_char = None;
        assert!(w.interface().quickbars[&hero].dirty, "fixture: a new bar is dirty");
        w.slice_mut().set_client_pass([(hero, Some(0.1)), (member, Some(0.1))]);
        update_quickbars_in_client_update(&mut crate::scripting::delivery::functions(&mut w), 0.1);
        assert_eq!(w.interface().quickbar_cursor.get(&hero), Some(&1));
        assert!(!w.interface().quickbars[&hero].dirty, "the rebuild ran");
        assert!(!w.interface().quickbar_cursor.contains_key(&member));
        assert!(!w.interface().quickbars.contains_key(&member));
        update_quickbars_in_client_update(&mut crate::scripting::delivery::functions(&mut w), 0.1);
        assert_eq!(
            w.interface().quickbar_cursor.get(&hero),
            Some(&2),
            "one step each update"
        );
    }

    /// 0x006BD4DF: a frame `ThrottleUpdate` holds back returns before the block, so the quickbar takes no step and
    /// stays dirty; the next update that passes takes one step, not the frames it missed.
    #[test]
    fn refresh_is_in_party_0x006bd4d0_a_throttled_frame_leaves_the_quickbar() {
        let (mut w, hero, _, _) = gui_party();
        w.interface_mut().quickbars.insert(hero, Quickbar::default());
        for _ in 0..3 {
            w.slice_mut().set_client_pass([(hero, None)]);
            update_quickbars_in_client_update(&mut crate::scripting::delivery::functions(&mut w), 0.1);
        }
        assert!(!w.interface().quickbar_cursor.contains_key(&hero));
        assert!(w.interface().quickbars[&hero].dirty);
        w.slice_mut().set_client_pass([(hero, Some(0.4))]);
        update_quickbars_in_client_update(&mut crate::scripting::delivery::functions(&mut w), 0.1);
        assert_eq!(w.interface().quickbar_cursor.get(&hero), Some(&1));
        assert!(!w.interface().quickbars[&hero].dirty);
    }

    /// 0x006BD600 `JNZ 0x006BD6E8`: a creature whose Combatant (+0xBD4) is set skips the block, the quickbar's step
    /// (0x006BD6B0) and rebuild (0x006BD6BE) with it.
    #[test]
    fn refresh_is_in_party_0x006bd4d0_a_combatant_takes_no_quickbar_step() {
        let (mut w, hero, _, _) = gui_party();
        w.interface_mut().quickbars.insert(hero, Quickbar::default());
        w.creature_data_mut(hero).profile.combatant = 1;
        w.slice_mut().set_client_pass([(hero, Some(0.1))]);
        update_quickbars_in_client_update(&mut crate::scripting::delivery::functions(&mut w), 0.1);
        assert!(!w.interface().quickbar_cursor.contains_key(&hero));
        assert!(w.interface().quickbars[&hero].dirty);
    }

    /// The step of the client update (0x006BD6B0) and the step of the party's GUI pass (`UpdateMemberGuiStats`, CALL
    /// 0x0062FE23) are two calls of `UpdateQuickbarUsable` on the same cursor (+0x1BC): the controlled creature's moves
    /// twice in a frame that runs both.
    #[test]
    fn refresh_is_in_party_0x006bd4d0_and_the_gui_pass_step_the_same_cursor() {
        let (mut w, hero, _, _) = gui_party();
        w.interface_mut().quickbars.insert(hero, Quickbar::default());
        w.slice_mut().set_client_pass([(hero, Some(0.1))]);
        update_quickbars_in_client_update(&mut crate::scripting::delivery::functions(&mut w), 0.1);
        update_quickbars(&mut crate::scripting::delivery::functions(&mut w));
        assert_eq!(w.interface().quickbar_cursor.get(&hero), Some(&2));
    }

    /// `CCParty::UpdateMemberGuiStats` (0x0062FD60, 0x0062FD8F-0x0062FDA7): outside camp the pass walks the active
    /// party (+0x234), so a pool member out of it is not refreshed; in camp (+0x2E0) it walks the pool (+0x244), that
    /// member too.
    #[test]
    fn update_member_gui_stats_0x0062fd60_walks_the_active_party_or_in_camp_the_pool() {
        let (mut w, hero, member, benched) = gui_party();
        for o in [hero, member, benched] {
            w.creature_data_mut(o).timers.effects_dirty = true;
        }
        update_quickbars(&mut crate::scripting::delivery::functions(&mut w));
        assert!(
            !dirty(&w, hero) && !dirty(&w, member),
            "the active party's members are walked"
        );
        assert!(
            dirty(&w, benched),
            "a pool member out of the active party is not walked outside camp"
        );
        let area = w.place(hero).unwrap().area;
        w.script_state_mut(area)
            .unwrap()
            .locals
            .ints
            .insert("AREA_PARTY_CAMP".into(), 1);
        update_quickbars(&mut crate::scripting::delivery::functions(&mut w));
        assert!(!dirty(&w, benched), "in camp the pool is walked");
    }

    /// `CCParty::UpdateMemberGuiStats` (0x0062FDF3-0x0062FE00): an id that `GetCreatureById` does not find is skipped,
    /// and the members after it are still walked.
    #[test]
    fn update_member_gui_stats_0x0062fd60_skips_an_id_that_is_no_creature() {
        let (mut w, hero, member, _) = gui_party();
        let gone = w.add(ObjectType::Creature, "g", "g", w.place(hero).unwrap().area, Vec3::ZERO);
        crate::game::party::membership::set_follower_state(&mut w, gone, crate::game::party::membership::ACTIVE);
        let late = w.add(ObjectType::Creature, "l", "l", w.place(hero).unwrap().area, Vec3::ZERO);
        crate::game::party::membership::set_follower_state(&mut w, late, crate::game::party::membership::ACTIVE);
        w.destroy(gone);
        w.set_money(hero, 3);
        update_quickbars(&mut crate::scripting::delivery::functions(&mut w));
        assert!(w.get(gone).is_none());
        assert!(!w.interface().quickbar_cursor.contains_key(&gone));
        assert!(
            !dirty(&w, member) && !dirty(&w, late),
            "the members around it are walked"
        );
        assert_eq!(money_events(&mut w).len(), 1);
    }

    /// `CCParty::UpdateMemberGuiStats` (CALL 0x0062FE23): each member's quickbar takes one step of its usable marks
    /// (`UpdateQuickbarUsable` 0x0071D4A0), which moves the controlled creature's cursor and leaves a member that is
    /// neither controlled nor the selected character alone.
    #[test]
    fn update_member_gui_stats_0x0062fd60_steps_each_members_quickbar() {
        let (mut w, hero, member, _) = gui_party();
        w.interface_mut().quickbars.insert(hero, Quickbar::default());
        w.interface_mut().quickbars.insert(member, Quickbar::default());
        w.interface_mut().selected_char = None;
        assert!(!w.interface().quickbar_cursor.contains_key(&hero));
        update_quickbars(&mut crate::scripting::delivery::functions(&mut w));
        assert_eq!(
            w.interface().quickbar_cursor.get(&hero),
            Some(&1),
            "an empty bar's cursor counts on"
        );
        assert!(!w.interface().quickbar_cursor.contains_key(&member));
        update_quickbars(&mut crate::scripting::delivery::functions(&mut w));
        assert_eq!(w.interface().quickbar_cursor.get(&hero), Some(&2));
    }

    /// While a party member has a use of an ability queued or under way, and that ability's cooldown has no time left,
    /// it is not switched on and the quickbar holds no reason against it, the party's interface pass shall mark the
    /// ability pending; while its cooldown runs it shall not; and when the use has left the queue the next pass shall
    /// clear the mark. [CCParty::UpdateMemberGuiStats 0x0062FD60: 0x0062FF80; RefreshQueuedAbilities 0x0071E1D0;
    /// RefreshReadyFlags 0x0062E7D0; CollectEntriesNotIn 0x0062E2C0]
    #[test]
    fn a_queued_use_marks_its_ability_pending_until_it_leaves_the_queue() {
        let (mut w, hero, _, _) = gui_party();
        w.interface_mut().quickbars.insert(hero, Quickbar::default());
        w.abilities_mut(hero)
            .unwrap()
            .give(crate::game::abilities::held::AbilityType::Skill, SKILL);
        let pass = |w: &mut World| {
            let mut f = crate::scripting::delivery::functions(w);
            f.game.tables = Some(&ROWS);
            update_quickbars(&mut f);
        };
        let pending = |w: &World| w.interface().quickbars[&hero].pending(SKILL, "");
        let a_use = || CommandData {
            kind: USE_ABILITY,
            ints: vec![SKILL],
            ..Default::default()
        };
        pass(&mut w);
        assert!(!pending(&w), "no use queued");
        w.orders_mut(hero).unwrap().commands.push_back(a_use());
        pass(&mut w);
        assert!(pending(&w), "a use waiting in the queue");
        let under_way = w.orders_mut(hero).unwrap().commands.pop_front();
        w.orders_mut(hero).unwrap().current = under_way;
        pass(&mut w);
        assert!(pending(&w), "the use under way");
        w.orders_mut(hero).unwrap().current = None;
        pass(&mut w);
        assert!(!pending(&w), "the use gone: cleared at the next pass");
        w.orders_mut(hero).unwrap().commands.push_back(a_use());
        assert!(w.abilities_mut(hero).unwrap().cooldowns_mut().set(SKILL, "", 5.0));
        pass(&mut w);
        assert!(!pending(&w), "queued, but its cooldown has time left");
    }

    /// `CCParty::UpdateMemberGuiStats` (CALL 0x0062FE2A): each member's pool state is refreshed
    /// (`RefreshPoolMemberState` 0x006BBCB0), with no test of the creature's own update: a member with `Combatant`
    /// (+0xBD4) set, whose update skips the refresh, takes its changed effects here (the dirty byte cleared,
    /// `CanChangeEquipment` written).
    #[test]
    fn update_member_gui_stats_0x0062fd60_refreshes_the_pool_state_whatever_the_creatures_update() {
        let (mut w, _, member, _) = gui_party();
        w.creature_data_mut(member).profile.combatant = 1;
        w.creature_data_mut(member).timers.effects_dirty = true;
        w.creature_data_mut(member).gear.can_change_equipment = true;
        crate::game::creature_update::client_update(&mut w, None, member, None);
        assert!(dirty(&w, member), "the creature's own update does not get to it");
        update_quickbars(&mut crate::scripting::delivery::functions(&mut w));
        assert!(!dirty(&w, member));
        assert!(w.creature_data(member).gear.can_change_equipment);
    }

    /// `CCParty::UpdateMemberGuiStats` (0x0062FE94, 0x0062FF26-0x0062FF57): a written purse raises
    /// EVENT_TYPE_PARTY_MONEY_CHANGED to the module, created by it, with the money (the Money record's +0x90) as its
    /// integer 0.
    #[test]
    fn update_member_gui_stats_0x0062fd60_tells_the_module_the_written_purse() {
        let (mut w, _, member, _) = gui_party();
        let module = w.module();
        w.set_money(member, 7);
        update_quickbars(&mut crate::scripting::delivery::functions(&mut w));
        assert_eq!(money_events(&mut w), [(module, module, vec![7])]);
    }

    /// `CCParty::UpdateMemberGuiStats` (0x0062FE98): with no purse written since the last pass, no money event,
    /// whatever the purse holds.
    #[test]
    fn update_member_gui_stats_0x0062fd60_raises_no_money_event_without_a_write() {
        let (mut w, _, member, _) = gui_party();
        w.set_money(member, 7);
        update_quickbars(&mut crate::scripting::delivery::functions(&mut w));
        money_events(&mut w);
        update_quickbars(&mut crate::scripting::delivery::functions(&mut w));
        assert!(money_events(&mut w).is_empty());
        assert_eq!(w.money(member), 7);
    }

    impl Rig {
        /// SetQuickslot (748) run as a script with `args` in the script's order, `below` pushed first under them:
        /// whether the run succeeded and the stack it leaves.
        fn set_quickslot_command(
            &mut self,
            args: &[crate::scripting::value::Value],
            below: &[crate::scripting::value::Value],
        ) -> (bool, Vec<crate::scripting::value::Value>) {
            let mut ops: Vec<Op> = below.iter().cloned().map(Op::Const).collect();
            ops.extend(args.iter().rev().cloned().map(Op::Const));
            ops.push(Op::Action {
                command: SET_QUICKSLOT,
                args: args.len() as u8,
            });
            ops.push(Op::Retn);
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            let mut f = crate::scripting::delivery::functions(&mut self.w);
            f.game.tables = Some(&ROWS);
            f.game.scripts = Some(&mut self.scripts);
            let ran = machine.run(&script, &mut f).is_ok();
            (ran, machine.stack().to_vec())
        }
    }

    /// `ScriptCommand::SETQUICKSLOT` 0x0066B690 pops the object, the slot, the ability and the tag in that order
    /// (0x0066B6E1..0x0066B737) and gives SetQuickslot the slot and the ability (0x0066B7B6..0x0066B7B7): the
    /// creature's current bar's slot holds the ability.
    #[test]
    fn set_quickslot_0x0066b690_sets_the_creatures_slot_from_its_arguments() {
        let mut r = Rig::new();
        let hero = r.hero;
        r.bar().current = 2;
        let (run, stack) = r.set_quickslot_command(
            &[
                O(hero),
                crate::scripting::value::Value::Int(6),
                crate::scripting::value::Value::Int(SPELL),
                S("".into()),
            ],
            &[],
        );
        assert!(run, "the command runs");
        assert!(stack.is_empty(), "nothing pushed (0x0066B7CF)");
        let slots = &r.w.interface().quickbars[&hero].slots;
        assert_eq!(slots.get(&(2, 6)).map(|s| s.ability), Some(SPELL));
        assert_eq!(slots.len(), 1, "only the current bar's slot 6");
    }

    /// 0x0066B771: SetQuickslot is given an empty resref, so a tag's slot takes the template of the pack's item of that
    /// ability and tag (0x0071F2C0), and with no such item it is not set (0x0071F2E5).
    #[test]
    fn set_quickslot_0x0066b690_passes_no_template_so_the_items_is_taken() {
        let mut r = Rig::new();
        let hero = r.hero;
        let args = |slot: i32, tag: &str| {
            [
                O(hero),
                crate::scripting::value::Value::Int(slot),
                crate::scripting::value::Value::Int(POTION),
                S(tag.into()),
            ]
        };
        let (run, _) = r.set_quickslot_command(&args(4, "potion"), &[]);
        assert!(run, "the command runs");
        assert!(r.slot(4).is_none(), "no item of the tag: not set");
        let item = r.pack_item(POTION, "potion", "gen_im_potion");
        let (run, _) = r.set_quickslot_command(&args(4, "potion"), &[]);
        assert!(run, "the command runs");
        let s = r.slot(4).expect("set from the item");
        assert_eq!(
            (s.ability, s.tag.as_str(), s.template.as_str(), s.item),
            (POTION, "potion", "gen_im_potion", item)
        );
    }

    /// 0x0066B72A (`CMP argc,3 / JLE`): a call of three arguments pops no tag; the slot holds the ability with no item,
    /// and the stack under the arguments is left as it was.
    #[test]
    fn set_quickslot_0x0066b690_three_arguments_give_an_empty_tag() {
        let mut r = Rig::new();
        let hero = r.hero;
        r.pack_item(POTION, "potion", "gen_im_potion");
        let below = [crate::scripting::value::Value::Int(99)];
        let (run, stack) = r.set_quickslot_command(
            &[
                O(hero),
                crate::scripting::value::Value::Int(3),
                crate::scripting::value::Value::Int(POTION),
            ],
            &below,
        );
        assert!(run, "the command runs");
        assert_eq!(stack, below, "what was under the arguments stays");
        let s = r.slot(3).expect("set with no tag");
        assert_eq!(
            (s.ability, s.tag.as_str(), s.template.as_str(), s.item),
            (POTION, "", "", OBJECT_INVALID)
        );
    }

    /// 0x0066B76B: an object that is no creature (`GetCreatureById` null) sets nothing.
    #[test]
    fn set_quickslot_0x0066b690_sets_nothing_for_a_non_creature() {
        let mut r = Rig::new();
        let area = r.w.place(r.hero).unwrap().area;
        let chest = r.w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
        r.w.interface_mut().quickbars.insert(chest, Quickbar::default());
        let (run, stack) = r.set_quickslot_command(
            &[
                O(chest),
                crate::scripting::value::Value::Int(1),
                crate::scripting::value::Value::Int(SPELL),
                S("".into()),
            ],
            &[],
        );
        assert!(run, "the command runs");
        assert!(stack.is_empty());
        assert!(r.w.interface().quickbars[&chest].slots.is_empty());
        assert!(r.w.interface().quickbars[&r.hero].slots.is_empty());
    }

    /// 0x0066B73E: a tag that is not a string fails its pop, and the command ends (-639, 0x0066B750) before any slot is
    /// set.
    #[test]
    fn set_quickslot_0x0066b690_a_failed_pop_sets_nothing() {
        let mut r = Rig::new();
        let hero = r.hero;
        let (run, _) = r.set_quickslot_command(
            &[
                O(hero),
                crate::scripting::value::Value::Int(1),
                crate::scripting::value::Value::Int(SPELL),
                crate::scripting::value::Value::Int(5),
            ],
            &[],
        );
        assert!(!run, "the pop fails the run");
        assert!(r.slot(1).is_none());
    }

    /// A record of `ability` used from the item of `tag`, its template (resref +0x20) `template`.
    fn item_slot(ability: i32, tag: &str, template: &str) -> QuickSlot {
        let mut s = QuickSlot::ability(ability);
        s.tag = tag.into();
        s.template = template.into();
        s
    }

    impl Rig {
        /// `RebuildMovieQuickSlots` on the hero, the abilities' rows at hand.
        fn rebuild(&mut self) {
            let mut f = crate::scripting::delivery::functions(&mut self.w);
            f.game.tables = Some(&ROWS);
            rebuild_movie_quick_slots(&mut f, self.hero);
        }

        /// The hero's item-ability instances, as (ability, tag, source item).
        fn item_instances(&self) -> Vec<(i32, String, u32)> {
            self.w
                .party_state()
                .item_abilities
                .get(&self.hero)
                .map_or_else(Vec::new, |l| {
                    l.iter().map(|i| (i.ability, i.tag.clone(), i.item)).collect()
                })
        }
    }

    /// `RebuildMovieQuickSlots` 0x0062E680 makes no instance for: (0x0062E686) a bar that is not dirty, not rebuilt;
    /// (0x0062E750) a slot whose resref is empty; (0x0062E731..0x0062E735) a record with ability 0, whatever its tag
    /// and template. The bar is clean after it.
    #[test]
    fn rebuild_movie_quick_slots_0x0062e680_makes_no_instance_where_it_has_none_to_make() {
        // (case, the slot, whether the bar is dirty before)
        for (case, slot, dirty) in [
            ("a clean bar", item_slot(POTION, "potion", "potion_resref"), false),
            ("an empty resref", item_slot(POTION, "potion", ""), true),
            ("no ability", item_slot(0, "potion", "potion_resref"), true),
        ] {
            let mut r = Rig::new();
            r.bar().slots.insert((0, 0), slot);
            r.bar().dirty = dirty;
            r.rebuild();
            assert!(r.item_instances().is_empty(), "{case}");
            assert!(!r.bar().dirty, "{case}");
        }
    }

    /// 0x0062E7B9: a dirty bar is clean after the rebuild, whether it made an instance or not.
    #[test]
    fn rebuild_movie_quick_slots_0x0062e680_clears_the_dirty_byte() {
        let mut r = Rig::new();
        assert!(r.bar().dirty, "the constructor's (0x0062E4D0)");
        r.rebuild();
        assert!(!r.bar().dirty, "an empty bar");
        r.bar()
            .slots
            .insert((0, 0), item_slot(POTION, "potion", "potion_resref"));
        r.bar().dirty = true;
        r.rebuild();
        assert!(!r.bar().dirty, "a bar that made an instance");
    }

    /// 0x0062E763: an item ability's slot with a template and no instance gets one, of the slot's tag, with no source
    /// item (the constructor's SourceItem -1, 0x0075A230).
    #[test]
    fn rebuild_movie_quick_slots_0x0062e680_makes_the_slots_item_instance_with_no_source() {
        let mut r = Rig::new();
        r.bar()
            .slots
            .insert((0, 3), item_slot(POTION, "Potion", "potion_resref"));
        r.rebuild();
        assert_eq!(r.item_instances(), [(POTION, "Potion".to_string(), OBJECT_INVALID)]);
    }

    /// 0x0062E749: an instance `FindInstance` finds (the tag equal without case) is kept as it is, its source item with
    /// it, and no second one is made.
    #[test]
    fn rebuild_movie_quick_slots_0x0062e680_keeps_an_instance_found() {
        let mut r = Rig::new();
        let hero = r.hero;
        r.w.party_state_mut().item_abilities.insert(
            hero,
            vec![ItemInstance {
                ability: POTION,
                tag: "potion".into(),
                item: 7,
            }],
        );
        r.bar()
            .slots
            .insert((0, 0), item_slot(POTION, "POTION", "potion_resref"));
        r.rebuild();
        assert_eq!(r.item_instances(), [(POTION, "potion".to_string(), 7)]);
    }

    /// 0x0062E69D..0x0062E6A6: only the current bar (+0x1B0) is walked; another bar's slot gets no instance until its
    /// bar is the current one.
    #[test]
    fn rebuild_movie_quick_slots_0x0062e680_walks_the_current_bar_only() {
        let mut r = Rig::new();
        r.bar()
            .slots
            .insert((1, 0), item_slot(POTION, "potion", "potion_resref"));
        r.rebuild();
        assert!(r.item_instances().is_empty());
        r.bar().current = 1;
        r.bar().dirty = true;
        r.rebuild();
        assert_eq!(r.item_instances(), [(POTION, "potion".to_string(), OBJECT_INVALID)]);
    }

    /// Two slots of one ability and tag: the second's `FindInstance` (0x0062E740) finds what the first's
    /// `CreateAbilityInstance` appended (0x0062DA54), so one instance is made.
    #[test]
    fn rebuild_movie_quick_slots_0x0062e680_makes_one_instance_for_two_slots_of_it() {
        let mut r = Rig::new();
        r.bar()
            .slots
            .insert((0, 0), item_slot(POTION, "potion", "potion_resref"));
        r.bar()
            .slots
            .insert((0, 1), item_slot(POTION, "potion", "potion_resref"));
        r.bar()
            .slots
            .insert((0, 2), item_slot(POTION, "elixir", "elixir_resref"));
        r.rebuild();
        assert_eq!(
            r.item_instances(),
            [
                (POTION, "potion".to_string(), OBJECT_INVALID),
                (POTION, "elixir".to_string(), OBJECT_INVALID)
            ]
        );
    }

    /// The instance the rebuild makes has no source item (SourceItem -1): `HasAbilitySource` (0x0071C0A0 through
    /// `HasItemAbilitySource` 0x0062AA20) finds no source in it, so the slot's item ability is not made usable by it.
    #[test]
    fn rebuild_movie_quick_slots_0x0062e680_instance_is_no_ability_source() {
        let mut r = Rig::new();
        r.bar()
            .slots
            .insert((0, 0), item_slot(POTION, "potion", "potion_resref"));
        r.rebuild();
        assert_eq!(r.item_instances().len(), 1);
        assert!(!crate::game::party::item_abilities::has_ability_source(
            &r.w, r.hero, POTION, "potion", None
        ));
    }

    /// abi_base's row 500 as an item ability (AbilityType 4).
    const POTION_ROW: crate::test_support::Tables = crate::test_support::Tables {
        ints: &[(1, "AbilityType", 500, 4), (1, crate::test_support::ANY_COLUMN, 500, 0)],
        ..crate::test_support::Tables::NONE
    };

    /// SetQuickslot on a creature, as the script command makes it (no template).
    fn put_slot(world: &mut World, o: u32, slot: i32, ability: i32, tag: &str) {
        let mut f = crate::scripting::delivery::functions(world);
        f.game.tables = Some(&POTION_ROW);
        set_quickslot(&mut f, o, slot, ability, tag, "");
    }

    /// An item slot holds its item by object id with copies of its tag and template (DAOLib dev/GUI.md, "The quickbar:
    /// ... a slot's item"): the item gone, the slot stays with its copies, greyed with CanUseAbility's 244342; another
    /// item of the same tag does not take its place (the item is resolved by id only); ability 0 empties the slot and
    /// its copies.
    #[test]
    fn an_item_slot_keeps_its_copies_when_the_item_is_gone() {
        let mut world = World::default();
        let hero = world.hero();
        let potion = |w: &mut World| {
            let item = w.add(
                ObjectType::Item,
                "gen_im_potion",
                "gen_im_cns_pot",
                OBJECT_INVALID,
                Vec3::ZERO,
            );
            let mut data = crate::game::items::ItemData::of(&crate::game::items::ItemTemplate {
                stack: 1,
                ..Default::default()
            });
            data.ability = 500;
            data.owner = w.pack_of(hero);
            w.insert_part(item, data);
            let pack = w.pack_of(hero);
            w.holdings_mut(pack).unwrap().inventory.push(item);
            // The party's OnItemAdded gives the pool the item's ability (a quickbar slot is usable only with it).
            crate::test_support::install_item_ability_types(w);
            crate::game::party::item_abilities::on_item_added(w, item);
            item
        };
        let item = potion(&mut world);
        put_slot(&mut world, hero, 7, 500, "GEN_IM_POTION");
        let bar = &world.interface().quickbars[&hero];
        assert_eq!(
            bar.slots[&(0, 7)],
            QuickSlot {
                ability: 500,
                item,
                tag: "GEN_IM_POTION".into(),
                template: "gen_im_cns_pot".into(),
                reason: -1,
                // A new record is the constructor's, marked changed (`QuickslotEntry` 0x00629FD0, 0x0062A022).
                changed: true,
            }
        );
        let usable = |w: &mut World, slot: i32| {
            let mut f = crate::scripting::delivery::functions(w);
            f.game.tables = Some(&POTION_ROW);
            quickslot_usable(&mut f, hero, slot)
        };
        assert_eq!(usable(&mut world, 7), Ok(()));
        world.destroy(item);
        let bar = &world.interface().quickbars[&hero];
        assert_eq!(
            (bar.slots[&(0, 7)].ability, bar.slots[&(0, 7)].item),
            (500, item),
            "the id stays"
        );
        assert_eq!(bar.slots[&(0, 7)].tag, "GEN_IM_POTION", "the copies stay");
        // The item gone, its instance with it: no source of the ability for the slot's tag (`HasAbilitySource`
        // 0x0071C0A0).
        assert_eq!(
            usable(&mut world, 7),
            Err(Some(crate::game::abilities::gate::REASON_NO_ITEM))
        );
        // Another of the tag in the pack gives the pool its instance again; the slot is asked by its tag (the record's,
        // pushed by 0x0071D1B0), not its item id, so it is usable.
        potion(&mut world);
        assert_eq!(usable(&mut world, 7), Ok(()));
        assert_eq!(usable(&mut world, 8), Err(None), "an empty slot");
        put_slot(&mut world, hero, 7, 0, "");
        let bar = &world.interface().quickbars[&hero];
        assert!(!bar.slots.contains_key(&(0, 7)));
    }

    /// The quickbars (inventory.md, 748 / 330 / 328 / 329): only a pool member has them; slot -1 takes the first free
    /// slot and nothing for an ability already there, a slot above 49 is refused, ability 0 empties, the getter reads
    /// the current bar, a bar of 5 is not taken, a negative lock unlocks; SetPhysicsController writes PHYSICS_DISABLED.
    #[test]
    fn quickbars_are_the_party_datas() {
        let mut world = World::default();
        let hero = world.hero();
        let stranger = world.add(ObjectType::Creature, "x", "x", world.module(), Vec3::ZERO);
        let o = |o: u32| Op::Const(Value::Object(o));
        let set =
            |c: u32, slot: i32, ability: i32| vec![s(""), int(ability), int(slot), o(c), action(SET_QUICKSLOT, 4)];
        let get = |c: u32, slot: i32| vec![int(slot), o(c), action(GET_QUICKSLOT, 2)];
        let two = |command: u16, c: u32, n: i32| vec![int(n), o(c), action(command, 2)];
        let ops: Vec<Op> = [
            set(hero, -1, 200),
            set(hero, -1, 201),
            set(hero, -1, 200),
            set(hero, 50, 300),
            get(hero, 0),
            get(hero, 1),
            get(hero, 2),
            two(SET_QUICKSLOT_BAR, hero, 5),
            get(hero, 0),
            two(SET_QUICKSLOT_BAR, hero, 2),
            get(hero, 0),
            two(SET_QUICKSLOT_BAR, hero, 0),
            set(hero, 0, 0),
            get(hero, 0),
            get(hero, 1),
            set(stranger, 0, 7),
            get(stranger, 0),
            two(LOCK_QUICKSLOT_BAR, hero, 1),
            two(SET_PHYSICS_CONTROLLER, hero, 0),
            two(SET_PHYSICS_CONTROLLER, stranger, 0),
            vec![Op::Retn],
        ]
        .concat();
        // The hero has PHYSICS_DISABLED (as a template's load makes it); 839 writes it, and never makes it where there
        // is none (create 0, effect_access.md "The create flag").
        world
            .script_state_mut(hero)
            .unwrap()
            .locals
            .ints
            .insert(PHYSICS_DISABLED.to_owned(), 0);
        let (_, stack) = run(&mut world, ops);
        let ints: Vec<i32> = stack
            .iter()
            .map(|v| if let Value::Int(i) = v { *i } else { -99 })
            .collect();
        // An empty bar's first free slot is 1 (0x0062AD80), then 0 below the key 1.
        assert_eq!(ints, [201, 200, 0, 201, 0, 0, 200, 0]);
        assert!(world.interface().quickbars[&hero].locked);
        assert!(!world.interface().quickbars.contains_key(&stranger));
        assert_eq!(
            world.script_state(hero).unwrap().locals.ints.get(PHYSICS_DISABLED),
            Some(&1)
        );
        assert_eq!(
            world.script_state(stranger).unwrap().locals.ints.get(PHYSICS_DISABLED),
            None
        );
        let _ = run(&mut world, [two(LOCK_QUICKSLOT_BAR, hero, -1), vec![Op::Retn]].concat());
        assert!(!world.interface().quickbars[&hero].locked);
    }

    /// A lost ability leaves the CURRENT bar only (`RemoveQuickslotsFor` 0x0062BFA0 walks the bar +0x1B0 names), and no
    /// other ability's slot.
    #[test]
    fn a_lost_ability_is_emptied_from_the_current_quickbar_only() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let hero = world.add(ObjectType::Creature, "h", "h", area, Vec3::ZERO);
        let bar = world.interface_mut().quickbars.entry(hero).or_default();
        bar.current = 1;
        for key in [(1, 0), (1, 5), (0, 3)] {
            bar.slots.insert(key, QuickSlot::ability(300));
        }
        bar.slots.insert((1, 9), QuickSlot::ability(301));
        remove_quickslots_for(&mut world, hero, 300, None);
        let held: Vec<_> = {
            let mut k: Vec<_> = world.interface().quickbars[&hero].slots.keys().copied().collect();
            k.sort_unstable();
            k
        };
        assert_eq!(held, [(0, 3), (1, 9)]);
    }
}

#[cfg(test)]
mod saved_tests {
    use super::*;
    use crate::math::Vec3;
    use crate::scripting::machine::{Op, Script};
    use crate::scripting::value::Value::Object as O;
    use crate::world::World;
    use std::sync::Arc;

    /// An element with ability 0 makes no entry but its index counts (0x0062C486), and a slot's template is kept
    /// lowercased with its tag, the tag empty or not.
    #[test]
    fn a_quick_slot_of_ability_0_is_skipped_and_the_template_lowercased() {
        let mut world = World::default();
        let hero = world.hero();
        let slot = |ability, template: &str| SavedQuickslot {
            ability,
            number: None,
            bar: 1,
            template: template.into(),
            ..Default::default()
        };
        load_quickbars(&mut world, hero, &[slot(0, ""), slot(6, "GEN_IM_Pot")], 0, false, 0);
        let bar = &world.interface().quickbars[&hero];
        assert_eq!(bar.slots.len(), 1);
        assert_eq!(
            bar.slots[&(1, 1)].template,
            "gen_im_pot",
            "keyed by its index, the skipped one's counted"
        );
    }

    /// A slot saved without a number (DAOLib #248) is keyed by its index in its bar's list, as the load 0x0062C3D0 keys
    /// it, the first of two equal keys kept; it is written back with the number it was keyed by, and a slot made after
    /// has its number.
    #[test]
    fn a_quick_slot_without_a_number_takes_its_place_in_the_list() {
        let mut world = World::default();
        let hero = world.hero();
        let slot = |number, ability| SavedQuickslot {
            ability,
            number,
            bar: 2,
            ..Default::default()
        };
        let saved = [slot(None, 5), slot(Some(0), 6), slot(None, 7), slot(Some(9), 8)];
        load_quickbars(&mut world, hero, &saved, 2, false, 0);
        let bar = &world.interface().quickbars[&hero];
        let of = |n| bar.slots.get(&(2, n)).map(|s| s.ability);
        assert_eq!(of(0), Some(5), "the first of a key is kept");
        assert_eq!(of(2), Some(7), "its index in the list, numbered or not");
        assert_eq!(of(9), Some(8));
        assert_eq!(bar.slots.len(), 3);
        world
            .interface_mut()
            .quickbars
            .get_mut(&hero)
            .unwrap()
            .slots
            .insert((2, 4), QuickSlot::ability(10));
        let written: Vec<_> = save_quickbars(&world, hero)
            .into_iter()
            .map(|q| (q.ability, q.number))
            .collect();
        assert_eq!(written, [(5, Some(0)), (7, Some(2)), (10, Some(4)), (8, Some(9))]);
    }

    /// `LoadQuickbars` 0x0062C3D0 (0x0062C420..0x0062C588): each of the five lists fills its own bar, and each list's
    /// index counts its own elements only, whatever the order the bars' slots come in.
    #[test]
    fn load_quickbars_0x0062c3d0_fills_each_bar_from_its_own_list() {
        let mut world = World::default();
        let hero = world.hero();
        let slot = |bar, ability| SavedQuickslot {
            ability,
            bar,
            ..Default::default()
        };
        let saved = [slot(0, 1), slot(4, 2), slot(0, 3), slot(2, 4), slot(4, 5)];
        load_quickbars(&mut world, hero, &saved, 0, false, 0);
        let slots = &world.interface().quickbars[&hero].slots;
        let mut got: Vec<_> = slots.iter().map(|(k, s)| (*k, s.ability)).collect();
        got.sort_unstable();
        assert_eq!(got, [((0, 0), 1), ((0, 1), 3), ((2, 0), 4), ((4, 0), 2), ((4, 1), 5)]);
    }

    /// `LoadQuickbars` 0x0062C3D0 (0x0062C507..0x0062C543): a saved number keys the slot whatever its place in the
    /// list.
    #[test]
    fn load_quickbars_0x0062c3d0_a_saved_number_keys_the_slot() {
        let mut world = World::default();
        let hero = world.hero();
        let slot = |number, ability| SavedQuickslot {
            ability,
            number: Some(number),
            bar: 0,
            ..Default::default()
        };
        load_quickbars(&mut world, hero, &[slot(30, 1), slot(7, 2)], 0, false, 0);
        let slots = &world.interface().quickbars[&hero].slots;
        assert_eq!(slots.len(), 2);
        assert_eq!(slots[&(0, 30)].ability, 1);
        assert_eq!(slots[&(0, 7)].ability, 2);
        assert!(!slots.contains_key(&(0, 0)) && !slots.contains_key(&(0, 1)));
    }

    /// `LoadQuickbars` 0x0062C3D0: a slot is a new record (`QuickslotEntry` 0x00629FD0: reason -1, marked changed) with
    /// the ability, the tag as saved (0x0062C4DA, its case kept) and the template lower-cased (0x0062C502); and the
    /// load leaves the bar to be rebuilt (+0x2C, 0x0062C554).
    #[test]
    fn load_quickbars_0x0062c3d0_makes_a_new_record_and_marks_the_bar_dirty() {
        let mut world = World::default();
        let hero = world.hero();
        let saved = SavedQuickslot {
            ability: 9,
            item_tag: "My_Potion".into(),
            template: "GEN_IM_Potion".into(),
            number: Some(3),
            bar: 0,
        };
        load_quickbars(&mut world, hero, &[saved], 0, false, 0);
        let bar = &world.interface().quickbars[&hero];
        let s = &bar.slots[&(0, 3)];
        assert_eq!(
            (s.ability, s.tag.as_str(), s.template.as_str()),
            (9, "My_Potion", "gen_im_potion")
        );
        assert_eq!((s.reason, s.changed), (-1, true));
        assert_eq!(s.item, OBJECT_INVALID, "no such item in the backpack");
        assert!(bar.dirty);
    }

    /// `LoadQuickbars` 0x0062C3D0 sets the bar shown, the lock and the auto level-up: the current bar is taken where
    /// below 5 (0x0062C5B9, `JGE`, a signed test, so a negative one is taken too; 5 and above leave the bar shown as it
    /// was, 0 for a new creature); the lock is set from its byte (0x0062C602) and the auto level-up kept as read,
    /// signed (0x0062C64E), 0, 1 and 2 alike.
    #[test]
    fn load_quickbars_0x0062c3d0_sets_the_current_bar_the_lock_and_the_auto_level_up() {
        let mut world = World::default();
        let hero = world.hero();
        let current = |world: &mut World, n| {
            load_quickbars(world, hero, &[], n, false, 0);
            world.interface().quickbars[&hero].current
        };
        assert_eq!(current(&mut world, QUICKBARS - 1), QUICKBARS - 1);
        assert_eq!(current(&mut world, QUICKBARS), 0);
        assert_eq!(current(&mut world, 7), 0);
        assert_eq!(current(&mut world, -1), -1);
        for (locked, auto) in [(true, 2), (false, 1), (true, 0)] {
            load_quickbars(&mut world, hero, &[], 0, locked, auto);
            assert_eq!(world.interface().quickbars[&hero].locked, locked);
            assert_eq!(world.interface().auto_level_up[&hero], auto);
        }
    }

    /// `CCCreatureStats::SaveToStruct` writes the quickbars only for a creature with party data (+0x1B4 tested at
    /// 0x0071BCC7 before SaveQuickbars 0x0062B1E0): a creature that has none writes no slot.
    #[test]
    fn a_creature_without_party_data_writes_no_quickbar() {
        let mut world = World::default();
        let module = world.module();
        let c = world.add(
            crate::world::state::object::ObjectType::Creature,
            "c",
            "c",
            module,
            crate::math::Vec3::ZERO,
        );
        assert!(!world.interface().quickbars.contains_key(&c));
        assert!(save_quickbars(&world, c).is_empty());
        assert_eq!(save_quickbars_state(&world, c), None);
    }

    /// `SaveQuickbars` 0x0062B1E0: the struct gets the bar shown (0x3FBD, +0x1B0; 0x0062B407), the lock (0x3FBE,
    /// 0x0062B434) and the auto level-up (0x3FC9, +0x30; 0x0062B461), as the creature holds them, whatever its slots.
    #[test]
    fn save_quickbars_0x0062b1e0_writes_the_current_bar_the_lock_and_the_auto_level_up() {
        let mut world = World::default();
        let hero = world.hero();
        for (current, locked, auto_level_up) in [(3, true, 2), (0, false, 1), (4, true, 0)] {
            load_quickbars(&mut world, hero, &[], current, locked, auto_level_up);
            assert_eq!(
                save_quickbars_state(&world, hero),
                Some(SavedQuickbarState {
                    current,
                    locked,
                    auto_level_up
                })
            );
        }
        // A bar switched after the load is the one written.
        world.interface_mut().quickbars.get_mut(&hero).unwrap().current = 1;
        assert_eq!(save_quickbars_state(&world, hero).map(|s| s.current), Some(1));
        // Party data with no auto level-up set writes 0.
        world.interface_mut().auto_level_up.remove(&hero);
        assert_eq!(save_quickbars_state(&world, hero).map(|s| s.auto_level_up), Some(0));
    }

    /// `SaveQuickbars` 0x0062B1E0 (0x0062B220..0x0062B3ED): each bar's slots go to its own list, bar 0 to 4, each list
    /// in ascending slot order (the map's walk); an empty bar writes nothing and leaves the others as they are
    /// (0x0062B266).
    #[test]
    fn save_quickbars_0x0062b1e0_writes_each_bar_in_slot_order() {
        let mut world = World::default();
        let hero = world.hero();
        let mut bar = Quickbar::default();
        for (key, ability) in [((3, 7), 1), ((0, 12), 2), ((3, 1), 3), ((0, 2), 4), ((4, 0), 5)] {
            bar.slots.insert(key, QuickSlot::ability(ability));
        }
        world.interface_mut().quickbars.insert(hero, bar);
        let written: Vec<_> = save_quickbars(&world, hero)
            .into_iter()
            .map(|q| (q.bar, q.number, q.ability))
            .collect();
        assert_eq!(
            written,
            [
                (0, Some(2), 4),
                (0, Some(12), 2),
                (3, Some(1), 3),
                (3, Some(7), 1),
                (4, Some(0), 5)
            ]
        );
        assert!(
            !written.iter().any(|(b, ..)| *b == 1 || *b == 2),
            "bars 1 and 2 hold nothing"
        );
    }

    /// `SaveQuickbars` 0x0062B1E0 (0x0062B2C4..0x0062B31E): a slot writes its ability, the tag it keeps (0x3FB8) and
    /// the template it keeps (0x3FBF, record+0x20), the copies standing where the item is gone.
    #[test]
    fn save_quickbars_0x0062b1e0_writes_the_ability_tag_and_template() {
        let mut world = World::default();
        let hero = world.hero();
        let mut slot = QuickSlot::ability(9);
        slot.tag = "Potion".into();
        slot.template = "gen_im_potion".into();
        let mut bar = Quickbar::default();
        bar.slots.insert((1, 5), slot);
        bar.slots.insert((1, 6), QuickSlot::ability(10));
        world.interface_mut().quickbars.insert(hero, bar);
        let written = save_quickbars(&world, hero);
        assert_eq!(
            written,
            [
                SavedQuickslot {
                    ability: 9,
                    item_tag: "Potion".into(),
                    template: "gen_im_potion".into(),
                    number: Some(5),
                    bar: 1,
                },
                SavedQuickslot {
                    ability: 10,
                    item_tag: String::new(),
                    template: String::new(),
                    number: Some(6),
                    bar: 1,
                },
            ]
        );
    }

    /// `SaveQuickbars` 0x0062B1E0 (0x0062B36C): the number written is the slot's key, for every slot, and loads back to
    /// the same slot (`LoadQuickbars` 0x0062C3D0).
    #[test]
    fn save_quickbars_0x0062b1e0_writes_every_slots_number_and_it_loads_back() {
        let mut world = World::default();
        let hero = world.hero();
        let mut bar = Quickbar::default();
        bar.slots.insert((0, 49), QuickSlot::ability(1));
        bar.slots.insert((2, 0), QuickSlot::ability(2));
        world.interface_mut().quickbars.insert(hero, bar);
        let written = save_quickbars(&world, hero);
        assert!(written.iter().all(|q| q.number.is_some()));
        load_quickbars(&mut world, hero, &written, 0, false, 0);
        let slots = &world.interface().quickbars[&hero].slots;
        assert_eq!(slots.len(), 2);
        assert_eq!(slots[&(0, 49)].ability, 1);
        assert_eq!(slots[&(2, 0)].ability, 2);
    }

    /// GetQuickslot(`o`, `slot`) run as a script: the stack it leaves.
    fn get_quickslot(world: &mut World, o: u32, slot: i32) -> Vec<crate::scripting::value::Value> {
        let ops = vec![
            Op::Const(crate::scripting::value::Value::Int(slot)),
            Op::Const(O(o)),
            Op::Action {
                command: crate::scripting::commands::names::GET_QUICKSLOT,
                args: 2,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = crate::scripting::machine::Machine::default();
        machine
            .run(&script, &mut crate::scripting::delivery::functions(world))
            .unwrap();
        machine.stack().to_vec()
    }

    /// SetQuickslotBar(`o`, `bar`) run as a script.
    fn set_quickslot_bar(world: &mut World, o: u32, bar: i32) {
        let ops = vec![
            Op::Const(crate::scripting::value::Value::Int(bar)),
            Op::Const(O(o)),
            Op::Action {
                command: crate::scripting::commands::names::SET_QUICKSLOT_BAR,
                args: 2,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = crate::scripting::machine::Machine::default();
        machine
            .run(&script, &mut crate::scripting::delivery::functions(world))
            .unwrap();
    }

    /// The hero's bar: its current bar and whether it is to be rebuilt.
    fn bar_state(world: &World, hero: u32) -> (i32, bool) {
        let b = &world.interface().quickbars[&hero];
        (b.current, b.dirty)
    }

    /// A world whose hero has a clean bar, `current` the current one.
    fn hero_with_clean_bar(current: i32) -> (World, u32) {
        let (mut world, hero) = hero_with_bar(current);
        world.interface_mut().quickbars.get_mut(&hero).unwrap().dirty = false;
        (world, hero)
    }

    /// `SetQuickslotBar` 0x00719AE0 (0x00719AFB, 0x00719B07): a bar from 0 to 4 other than the current becomes the
    /// current, and the bar is to be rebuilt. 0x00719AF4: the bar that is current already changes nothing, so a clean
    /// bar stays clean. 0x00719AF9 (`JGE` 5): a bar of QUICKBARS or more is refused, the current bar and the flag kept;
    /// the compare is signed, so a negative bar is taken and the bar marked dirty.
    #[test]
    fn set_quickslot_bar_0x00719ae0_takes_a_bar_below_5_and_refuses_the_rest() {
        // (case, the current bar, the bar asked for, the bar after and whether it is to be rebuilt)
        for (case, current, bar, expected) in [
            ("a new bar", 0, 2, (2, true)),
            ("the last bar", 2, QUICKBARS - 1, (QUICKBARS - 1, true)),
            ("bar 0", 4, 0, (0, true)),
            ("the current bar", 3, 3, (3, false)),
            ("QUICKBARS", 1, QUICKBARS, (1, false)),
            ("QUICKBARS + 1", 1, QUICKBARS + 1, (1, false)),
            ("100", 1, 100, (1, false)),
            ("a negative bar", 0, -1, (-1, true)),
        ] {
            let (mut world, hero) = hero_with_clean_bar(current);
            set_quickslot_bar(&mut world, hero, bar);
            assert_eq!(bar_state(&world, hero), expected, "{case}");
        }
    }

    /// 0x00719AE8: a creature without party data is ignored, and none is made for it.
    #[test]
    fn set_quickslot_bar_0x00719ae0_ignores_a_creature_without_party_data() {
        let mut world = World::default();
        let module = world.module();
        let c = world.add(ObjectType::Creature, "c", "c", module, Vec3::ZERO);
        set_quickslot_bar(&mut world, c, 2);
        assert!(!world.interface().quickbars.contains_key(&c));
    }

    /// The current bar is the one GetQuickslot (0x0071C62A) reads: after a switch the same slot answers the new bar's.
    #[test]
    fn set_quickslot_bar_0x00719ae0_decides_the_bar_get_quickslot_reads() {
        let (mut world, hero) = hero_with_clean_bar(0);
        let bar = world.interface_mut().quickbars.get_mut(&hero).unwrap();
        bar.slots.insert((0, 4), QuickSlot::ability(10));
        bar.slots.insert((2, 4), QuickSlot::ability(12));
        assert_eq!(
            get_quickslot(&mut world, hero, 4),
            [crate::scripting::value::Value::Int(10)]
        );
        set_quickslot_bar(&mut world, hero, 2);
        assert_eq!(
            get_quickslot(&mut world, hero, 4),
            [crate::scripting::value::Value::Int(12)]
        );
        set_quickslot_bar(&mut world, hero, QUICKBARS);
        assert_eq!(
            get_quickslot(&mut world, hero, 4),
            [crate::scripting::value::Value::Int(12)],
            "a refused bar keeps bar 2"
        );
    }

    /// A world whose hero has party data, its current bar `current`.
    fn hero_with_bar(current: i32) -> (World, u32) {
        let mut world = World::default();
        let hero = world.hero();
        ensure_party_data(&mut world, hero);
        world.interface_mut().quickbars.get_mut(&hero).unwrap().current = current;
        (world, hero)
    }

    /// 0x0066B81D then 0x0066B83C: the object is popped first, the slot second (the object pushed last); one integer is
    /// pushed back (0x0066B87A). 0x0071C62A..0x0071C64A: the ability of the slot's record in the current bar (+0x1B0's
    /// map), an item slot's too.
    #[test]
    fn get_quickslot_0x0066b800_pops_the_object_then_the_slot_and_answers_the_slots_ability() {
        let (mut world, hero) = hero_with_bar(2);
        let bar = world.interface_mut().quickbars.get_mut(&hero).unwrap();
        bar.slots.insert((2, 3), QuickSlot::ability(40));
        bar.slots.insert((2, 7), QuickSlot::ability(70));
        let mut item_slot = QuickSlot::ability(500);
        item_slot.tag = "gen_im_potion".into();
        item_slot.template = "gen_im_potion".into();
        bar.slots.insert((2, 6), item_slot);
        for (slot, ability) in [(3, 40), (7, 70), (6, 500)] {
            assert_eq!(
                get_quickslot(&mut world, hero, slot),
                [crate::scripting::value::Value::Int(ability)],
                "slot {slot}"
            );
        }
    }

    /// 0x0071C62A: only the current bar is read; another bar's slot of the same number is not, and making that bar
    /// current gives its ability.
    #[test]
    fn get_quickslot_0x0066b800_reads_the_current_bar_only() {
        let (mut world, hero) = hero_with_bar(0);
        let bar = world.interface_mut().quickbars.get_mut(&hero).unwrap();
        bar.slots.insert((0, 4), QuickSlot::ability(10));
        bar.slots.insert((1, 4), QuickSlot::ability(11));
        bar.slots.insert((3, 9), QuickSlot::ability(39));
        assert_eq!(
            get_quickslot(&mut world, hero, 4),
            [crate::scripting::value::Value::Int(10)]
        );
        assert_eq!(
            get_quickslot(&mut world, hero, 9),
            [crate::scripting::value::Value::Int(0)],
            "bar 3's slot"
        );
        world.interface_mut().quickbars.get_mut(&hero).unwrap().current = 1;
        assert_eq!(
            get_quickslot(&mut world, hero, 4),
            [crate::scripting::value::Value::Int(11)]
        );
        world.interface_mut().quickbars.get_mut(&hero).unwrap().current = 3;
        assert_eq!(
            get_quickslot(&mut world, hero, 9),
            [crate::scripting::value::Value::Int(39)]
        );
        assert_eq!(
            get_quickslot(&mut world, hero, 4),
            [crate::scripting::value::Value::Int(0)]
        );
    }

    /// 0x0071C648..0x0071C64F: a slot with no record in the current bar answers 0.
    #[test]
    fn get_quickslot_0x0066b800_an_empty_slot_is_0() {
        let (mut world, hero) = hero_with_bar(0);
        world
            .interface_mut()
            .quickbars
            .get_mut(&hero)
            .unwrap()
            .slots
            .insert((0, 1), QuickSlot::ability(8));
        assert_eq!(
            get_quickslot(&mut world, hero, 2),
            [crate::scripting::value::Value::Int(0)]
        );
        assert_eq!(
            get_quickslot(&mut world, hero, 49),
            [crate::scripting::value::Value::Int(0)]
        );
    }

    /// 0x0071C628: a creature with no party data (stats +0x1B4 null) answers 0, whatever another creature's bar holds.
    #[test]
    fn get_quickslot_0x0066b800_a_creature_without_party_data_is_0() {
        let (mut world, hero) = hero_with_bar(0);
        world
            .interface_mut()
            .quickbars
            .get_mut(&hero)
            .unwrap()
            .slots
            .insert((0, 2), QuickSlot::ability(8));
        let module = world.module();
        let c = world.add(ObjectType::Creature, "c", "c", module, Vec3::ZERO);
        assert!(!has_party_data(&world, c));
        assert_eq!(
            get_quickslot(&mut world, c, 2),
            [crate::scripting::value::Value::Int(0)]
        );
        assert!(
            !world.interface().quickbars.contains_key(&c),
            "the getter makes no party data"
        );
    }

    /// 0x0066B858: an object that is no creature (`GetCreatureById` 0x005D58C0 null), or no object, still has 0 pushed.
    #[test]
    fn get_quickslot_0x0066b800_no_creature_pushes_0() {
        let (mut world, _) = hero_with_bar(0);
        let module = world.module();
        let chest = world.add(ObjectType::Placeable, "p", "p", module, Vec3::ZERO);
        // A bar under a placeable's id is never read: only a creature's party data is.
        world
            .interface_mut()
            .quickbars
            .entry(chest)
            .or_default()
            .slots
            .insert((0, 2), QuickSlot::ability(8));
        assert_eq!(
            get_quickslot(&mut world, chest, 2),
            [crate::scripting::value::Value::Int(0)]
        );
        assert_eq!(
            get_quickslot(&mut world, OBJECT_INVALID, 2),
            [crate::scripting::value::Value::Int(0)]
        );
    }
}
