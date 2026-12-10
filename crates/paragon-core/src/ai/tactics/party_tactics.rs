//! One party member's tactics object (`PartyTactics`, 0xF4 bytes, constructor 0x007B1120): whether its party AI is on,
//! its rows, the predefined presets it may load, three custom preset slots, and which preset the rows came from.
//!
//! The creature holds it (`CCCreature` +0xC00, the data-tree member `Tactics`) exactly while it is in the party's pool:
//! joining makes it ([`PartyTactics::ensure`], `EnsurePartyTactics` 0x006A9030), leaving drops it
//! ([`PartyTactics::destroy`], `DestroyTactics` 0x006A3710), a load makes it when the save has one; a copy of a
//! creature starts without one. Nothing updates it each frame: its methods run from the script commands, the tactics
//! screen and the save.
//!
//! What it does, by who asks:
//! - the scripts: the row count ([`PartyTactics::set_row_count`]), a row's fields ([`PartyTactics::write_row`]), the
//!   presets they may load ([`PartyTactics::add_preset_id`]) and the loading of one ([`PartyTactics::load_predefined`]:
//!   the rows reset, event 83 run on the creature for its script to write the preset's rows, the preset recorded);
//! - the screen: a preset loaded or saved, the rows marked edited, a row's command checked, the items refreshed
//!   ([`super::screen`] calls these methods);
//! - the save ([`super::saved`]).

use super::offers::{Offers, TacticsTable};
use super::row::{ItemTemplateDisplay, TacticRow};
use super::saved::TacticsRecord;
use crate::game::Game;
use crate::gui::tree::attribute::Notices;
use crate::scripting::delivery;
use crate::world::World;
use crate::world::game::Data;

/// The rows a new object has (`SetNumTactics(4)` at 0x007B162E).
pub const ROWS_AT_FIRST: usize = 4;
/// The custom preset slots a new object has (`NumCustomSlots`, 3 at 0x007B1203).
pub const CUSTOM_SLOTS: usize = 3;
/// script.ldf's `EVENT_TYPE_LOAD_TACTICS_PRESET`: the event the creature's script writes a predefined preset's rows on.
pub const LOAD_TACTICS_PRESET: i32 = 83;

/// Where the rows came from (`PresetType` +0xD4; a script or a save sees 0, 1 and 2). The game writes no other value:
/// the constructor, the preset loads (0x007AE4B0, 0x007ADB40) and the preset save (0x007AE780) write only these.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PresetKind {
    /// 0: the party AI was switched off from the screen; no preset.
    None,
    /// 1: a custom slot, the player's (a new object's: slot 0).
    #[default]
    Custom,
    /// 2: a predefined preset, one of the ids the scripts added; its rows are a script's.
    Predefined,
}

impl PresetKind {
    /// The kind a save's byte names; any other value is taken as none.
    pub fn from_number(n: i32) -> Self {
        match n {
            1 => Self::Custom,
            2 => Self::Predefined,
            _ => Self::None,
        }
    }

    pub fn number(self) -> i32 {
        match self {
            Self::None => 0,
            Self::Custom => 1,
            Self::Predefined => 2,
        }
    }
}

/// A party member's tactics.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartyTactics {
    /// `Enabled` +0x5C: the party AI switch.
    party_ai: bool,
    /// `TacticsList` +0x6C.
    rows: Vec<TacticRow>,
    /// `PresetIdList` +0x88: the predefined presets this member may load.
    preset_ids: Vec<i32>,
    /// The custom preset slots (+0xA4; `NumCustomSlots` is their number), each as many rows as the list.
    custom_slots: Vec<Vec<TacticRow>>,
    /// `PresetType` +0xD4 and `PresetIndex` +0xC4: the kind of preset the rows came from and its place (in the preset
    /// ids for a predefined one, among the slots for a custom one).
    preset: PresetKind,
    preset_index: i32,
    /// `Dirty` +0xE4: the player changed the rows since the preset was taken, so the scripts no longer see the preset.
    edited: bool,
    /// The list's notices, observed by every token path through it.
    list_notices: Notices,
}

impl Default for PartyTactics {
    /// A new object (0x007B1120): the party AI on, four new rows, no preset ids, three custom slots of four rows, from
    /// custom slot 0, not edited.
    fn default() -> Self {
        Self {
            party_ai: true,
            rows: vec![TacticRow::default(); ROWS_AT_FIRST],
            preset_ids: Vec::new(),
            custom_slots: vec![vec![TacticRow::default(); ROWS_AT_FIRST]; CUSTOM_SLOTS],
            preset: PresetKind::Custom,
            preset_index: 0,
            edited: false,
            list_notices: Notices::default(),
        }
    }
}

impl PartyTactics {
    /// A creature's tactics (`PartyTactics::Of` 0x007AD0D0): none for an object that is not a creature
    /// (`GetCreatureById` 0x005D58C0) or a creature that has none.
    pub fn of(world: &World, creature: u32) -> Option<&Self> {
        world.creature(creature)?.tactics.as_ref()
    }

    pub fn of_mut(world: &mut World, creature: u32) -> Option<&mut Self> {
        world.creature_mut(creature)?.tactics.as_mut()
    }

    /// A creature joining the pool is given tactics unless it has some (`CCCreature::EnsurePartyTactics` 0x006A9030,
    /// from `CCParty::AddToPool` at 0x0063A100, and from a load that has them at 0x006BECBF).
    pub fn ensure(world: &mut World, creature: u32) -> Option<&mut Self> {
        let c = world.creature_mut(creature)?;
        Some(c.tactics.get_or_insert_default())
    }

    /// A creature leaving the pool loses its tactics, rows, slots and all (`CCCreature::DestroyTactics` 0x006A3710 from
    /// `RemoveFromPartyPool` at 0x0063B949).
    pub fn destroy(world: &mut World, creature: u32) {
        if let Some(o) = world.creature_mut(creature) {
            o.tactics = None;
        }
    }

    pub fn party_ai(&self) -> bool {
        self.party_ai
    }

    pub fn rows(&self) -> &[TacticRow] {
        &self.rows
    }

    /// A row by the scripts' index, counted from 1 (`EntryOf` 0x007ADCF0 hands `GetEntryAt` 0x007ADA40 the index less
    /// 1, unsigned: 0 and below are past the end).
    pub fn row(&self, index: i32) -> Option<&TacticRow> {
        self.rows.get(row_at(index)?)
    }

    pub fn preset_ids(&self) -> &[i32] {
        &self.preset_ids
    }

    pub fn custom_slots(&self) -> &[Vec<TacticRow>] {
        &self.custom_slots
    }

    pub fn preset(&self) -> PresetKind {
        self.preset
    }

    pub fn preset_index(&self) -> i32 {
        self.preset_index
    }

    pub fn edited(&self) -> bool {
        self.edited
    }

    pub(crate) fn list_notices(&self) -> Notices {
        self.list_notices
    }

    /// The row count the scripts see (`GetNumTactics` 0x0066D580): the list's length while the party AI is on, else 0.
    pub fn rows_for_scripts(&self) -> usize {
        if self.party_ai { self.rows.len() } else { 0 }
    }

    /// The preset the scripts see (`PartyTactics::GetPresetId` 0x007ADAB0): the predefined preset's id while the rows
    /// are as it left them, else 0.
    pub fn preset_id(&self) -> i32 {
        if self.preset != PresetKind::Predefined || self.edited {
            return 0;
        }
        usize::try_from(self.preset_index)
            .ok()
            .and_then(|i| self.preset_ids.get(i))
            .copied()
            .unwrap_or(0)
    }

    /// The list and every custom slot resized to `count` rows (`SetNumTactics` 0x007AFB70, `ResizeEntries` 0x007AF2E0
    /// on each): rows past it deleted for good, rows below kept, new rows as constructed. A level-up's new slots come
    /// this way.
    pub fn set_row_count(&mut self, count: usize) {
        self.rows.resize_with(count, TacticRow::default);
        for slot in &mut self.custom_slots {
            slot.resize_with(count, TacticRow::default);
        }
        self.list_notices = self.list_notices.next();
    }

    /// The scripts' write of a row (`SetTacticEntry` 0x006615F0): on, target, condition, command and parameter. The
    /// follower words, the item and its strings stay. Nothing for a row past the end.
    pub fn write_row(&mut self, index: i32, written: &TacticRow) {
        let Some(row) = row_at(index).and_then(|at| self.rows.get_mut(at)) else {
            return;
        };
        row.enabled = written.enabled;
        row.target = written.target;
        row.condition = written.condition;
        row.command = written.command;
        row.command_param = written.command_param;
    }

    /// A predefined preset this member may load, added once (`PartyTactics::AddPresetId` 0x007AF4E0).
    pub fn add_preset_id(&mut self, id: i32) {
        if !self.preset_ids.contains(&id) {
            self.preset_ids.push(id);
        }
    }

    /// Resizes the tactic rows and custom slots, optionally alerting the player about newly gained slots.
    pub(crate) fn resize_script_rows(world: &mut World, creature: u32, count: i32, alert: bool) {
        let (Some(t), Ok(new)) = (Self::of_mut(world, creature), usize::try_from(count)) else {
            return;
        };
        let gained = new as i32 - t.rows().len() as i32;
        t.set_row_count(new);
        if alert && gained > 0 {
            world.tell(crate::gui::AlertRequest::TacticsSlots { creature, gained });
        }
    }

    /// Writes the row only if the follower AI allows its condition, target and command.
    pub(crate) fn write_script_row(
        world: &mut World,
        data: Option<&dyn Data>,
        creature: u32,
        index: i32,
        written: &TacticRow,
    ) {
        if tactic_entry_allowed(world, data, creature, written)
            && let Some(t) = Self::of_mut(world, creature)
        {
            t.write_row(index, written);
        }
    }

    /// A predefined preset loaded (`PartyTactics::SetPresetId` 0x007ADB40), for a script or the screen. Nothing for an
    /// id not added. Else, in order: every row reset; event 83 run on the creature at once (`AIMaster::DeliverNow`
    /// 0x0064AD80; object 0 the creature, integer 0 the id) for its script to write the preset's rows; then the preset
    /// recorded as the id's place among the preset ids. Whether the rows were edited is left as it was.
    pub fn load_predefined(game: &mut Game<'_>, creature: u32, id: i32) {
        let Some(t) = Self::of_mut(game.world, creature) else {
            return;
        };
        let Some(place) = t.preset_ids.iter().position(|&p| p == id) else {
            return;
        };
        for row in &mut t.rows {
            row.reset();
        }
        let mut event = crate::scripting::events::EventData::new(LOAD_TACTICS_PRESET);
        // The creator alone is set (0x007ADC4E); the delivery makes the creature the event's target (0x007ADC8F).
        event.creator = creature;
        event.data.set_objects(vec![creature]);
        event.data.set_ints(vec![id]);
        if let Err(error) = delivery::run_on_object(game, creature, event) {
            game.print(format!("LOAD_TACTICS_PRESET of {creature}: {error}"));
        }
        if let Some(t) = Self::of_mut(game.world, creature) {
            t.preset_index = place as i32;
            t.preset = PresetKind::Predefined;
            t.list_notices = t.list_notices.next();
        }
    }

    /// The screen's `DirtyPreset` (0x007AD100): the player changed a row, so the preset is no longer what the rows
    /// hold.
    pub fn mark_edited(&mut self) {
        self.edited = true;
    }

    /// The screen's `SavePreset <slot>` (0x007AE780): the rows copied into a custom slot, which becomes the preset, not
    /// edited. Nothing for a slot outside the custom ones.
    pub fn save_custom(&mut self, slot: i32) {
        let Some(at) = usize::try_from(slot).ok().filter(|&s| s < self.custom_slots.len()) else {
            return;
        };
        copy_preset_fields(&self.rows, &mut self.custom_slots[at]);
        self.preset_index = slot;
        self.preset = PresetKind::Custom;
        self.edited = false;
    }

    /// The screen's `LoadPreset` of a custom slot (0x007AE4B0, type 1): not edited, the party AI on; for a slot that
    /// exists, its rows' preset fields over the list's and the slot recorded as the preset. Whether a slot was loaded.
    pub fn load_custom(&mut self, slot: i32) -> bool {
        self.edited = false;
        self.party_ai = true;
        let Some(at) = usize::try_from(slot).ok().filter(|&s| s < self.custom_slots.len()) else {
            return false;
        };
        copy_preset_fields(&self.custom_slots[at], &mut self.rows);
        self.preset_index = slot;
        self.preset = PresetKind::Custom;
        self.list_notices = self.list_notices.next();
        true
    }

    /// The screen's `LoadPreset` of anything else (0x007AE4B0): the party AI switched off. Not edited, no preset, every
    /// row reset and then switched off.
    pub fn switch_off(&mut self) {
        self.edited = false;
        self.party_ai = false;
        self.preset_index = 0;
        self.preset = PresetKind::None;
        for row in &mut self.rows {
            row.reset();
            row.enabled = false;
        }
        self.list_notices = self.list_notices.next();
    }

    /// The screen's `LoadPreset` of a predefined preset (0x007AE4B0, type 2), up to the load: not edited, the party AI
    /// on; the id at that place among the preset ids, if there is one and it is not 0.
    pub fn predefined_at(&mut self, place: i32) -> Option<i32> {
        self.edited = false;
        self.party_ai = true;
        usize::try_from(place)
            .ok()
            .and_then(|i| self.preset_ids.get(i))
            .copied()
            .filter(|&id| id != 0)
    }

    /// The screen's `ValidateAction <row>` (0x007B0170) after a condition was picked: the row's command checked against
    /// what the row may hold now ([`Offers::command_valid`] under the condition's base, with the row's item), and taken
    /// off if it may not. The row is read and the question asked of the world, and the row is written only where its
    /// command goes, as the exe reads the five fields, asks `IsCommandValid` and clears three (0x007B0170). A row past
    /// the end is left alone.
    pub fn validate_row(world: &mut World, data: &dyn Data, creature: u32, row: usize) {
        let Some(r) = Self::of(world, creature).and_then(|t| t.rows.get(row)) else {
            return;
        };
        let offers = Offers::new(world, data);
        let base = offers.base_of(r.condition);
        if offers.command_valid(creature, r.target, base, r.command, r.command_param, r.item) {
            return;
        }
        if let Some(r) = Self::of_mut(world, creature).and_then(|t| t.rows.get_mut(row)) {
            r.drop_command();
        }
    }

    /// The screen's `RefreshTacticsData <flag>` (0x007AD170, `RefreshAllItems` 0x007AD070): every row's item brought up
    /// to date ([`TacticRow::refresh_item`]); the custom slots' rows are not touched.
    pub fn refresh_items(world: &mut World, creature: u32, show_saved: bool, display: &mut ItemTemplateDisplay) {
        let Some(t) = Self::of_mut(world, creature) else { return };
        let mut rows = std::mem::take(&mut t.rows);
        for row in &mut rows {
            row.refresh_item(world, show_saved, display);
        }
        if let Some(t) = Self::of_mut(world, creature) {
            t.rows = rows;
        }
    }

    /// The party AI switch written by the screen (the data tree's `Enabled`).
    pub fn set_party_ai(&mut self, on: bool) {
        self.party_ai = on;
    }

    /// A row as the movie's attribute writes reach it.
    pub(super) fn row_mut(&mut self, at: usize) -> Option<&mut TacticRow> {
        self.rows.get_mut(at)
    }

    /// The object as a save writes it (`PartyTactics::Save` 0x007ADF40): the switch, whether edited, the preset's kind,
    /// place and ids a byte each, the custom slots, the rows.
    pub fn record(&self) -> TacticsRecord {
        TacticsRecord {
            party_ai: self.party_ai,
            edited: self.edited,
            preset_kind: self.preset.number() as u8,
            preset_index: self.preset_index as u8,
            preset_ids: self.preset_ids.iter().map(|&id| id as u8).collect(),
            custom_slots: self
                .custom_slots
                .iter()
                .map(|slot| slot.iter().map(TacticRow::record).collect())
                .collect(),
            rows: self.rows.iter().map(TacticRow::record).collect(),
        }
    }

    /// A save's tactics read into the object (`PartyTactics::Load` 0x007AFBF0): each list takes the saved row count
    /// (`ReadEntriesFromSave` 0x007AF420); only as many custom slots are read as the object has (0x007AFDE0), and a
    /// slot the save lacks stays as it was.
    pub fn load(&mut self, saved: &TacticsRecord) {
        self.party_ai = saved.party_ai;
        self.edited = saved.edited;
        self.preset = PresetKind::from_number(i32::from(saved.preset_kind));
        self.preset_index = i32::from(saved.preset_index);
        self.preset_ids.clear();
        self.preset_ids.extend(saved.preset_ids.iter().map(|&id| i32::from(id)));
        for (slot, rows) in self.custom_slots.iter_mut().zip(&saved.custom_slots) {
            slot.clear();
            slot.extend(rows.iter().map(TacticRow::from_record));
        }
        self.rows.clear();
        self.rows.extend(saved.rows.iter().map(TacticRow::from_record));
        self.list_notices = self.list_notices.next();
    }

    /// A creature's saved tactics put back, the object made where it has none (`CCCreature::LoadFromStruct` 0x006BE980:
    /// `EnsurePartyTactics` at 0x006BECBF, then `Load` at 0x006BECDF).
    pub fn restore(world: &mut World, creature: u32, saved: &TacticsRecord) {
        if let Some(t) = Self::ensure(world, creature) {
            t.load(saved);
        }
    }
}

/// The list's place of the scripts' row index, counted from 1: the index less 1, unsigned (`EntryOf` 0x007ADCF0), so 0
/// and below are past the end.
fn row_at(index: i32) -> Option<usize> {
    usize::try_from(index.wrapping_sub(1) as u32).ok()
}

/// `PartyTactics::CopyEntryValues` (0x007AE160): each row's preset fields copied, only where the two lists are equally
/// long; the rows' items stay.
fn copy_preset_fields(from: &[TacticRow], to: &mut [TacticRow]) {
    if from.len() != to.len() {
        return;
    }
    for (to, from) in to.iter_mut().zip(from) {
        to.take_preset_fields(from);
    }
}

/// The tests `SetTacticEntry` makes of a row before writing it (0x00661714 to 0x006617C2). With no tables nothing
/// is allowed: every flag stays 0.
fn tactic_entry_allowed(world: &World, data: Option<&dyn Data>, creature: u32, written: &TacticRow) -> bool {
    let Some(data) = data else { return false };
    let offers = Offers::new(world, data);
    let base = offers.base_of(written.condition);
    // Table 139 is read only for a base of 0 or more (`JL` at 0x00661740).
    let base_allowed = base >= 0 && offers.follower_ai(TacticsTable::BaseConditions, base);
    offers.follower_ai(TacticsTable::Conditions, written.condition)
        && base_allowed
        && offers.follower_ai(TacticsTable::TargetTypes, written.target)
        && offers.follower_ai(TacticsTable::Commands, written.command)
        && offers.command_valid(
            creature,
            written.target,
            i32::from(base_allowed),
            written.command,
            written.command_param,
            None,
        )
}

#[cfg(test)]
mod tests {
    use super::super::contract_tests::{party, set_entry};
    use super::super::saved::TacticsRecord;
    use super::{CUSTOM_SLOTS, PartyTactics, PresetKind, ROWS_AT_FIRST};
    use crate::game::Game;

    /// A new object (0x007B1120): the AI on, four new rows, no preset ids, three custom slots of four rows, from custom
    /// slot 0, not edited (0x007B1247).
    #[test]
    fn a_new_object_is_on_with_four_rows_from_custom_slot_0() {
        let t = PartyTactics::default();
        assert!(t.party_ai() && !t.edited());
        assert_eq!((t.rows().len(), t.custom_slots().len()), (ROWS_AT_FIRST, CUSTOM_SLOTS));
        assert!(t.custom_slots().iter().all(|s| s.len() == ROWS_AT_FIRST));
        assert_eq!(
            (t.preset(), t.preset_index(), t.preset_ids()),
            (PresetKind::Custom, 0, &[][..])
        );
    }

    /// `SetPresetId` (0x007ADB40) takes the first place of an id and leaves whether the rows were edited as it was; the
    /// preset id then reads 0 while edited (0x007ADAB0), and its place past the list reads 0 too.
    #[test]
    fn a_predefined_preset_takes_the_first_place_and_leaves_edited_alone() {
        let (mut w, _, a, _) = party();
        let t = PartyTactics::of_mut(&mut w, a).unwrap();
        for id in [4, 9, 4] {
            t.add_preset_id(id);
        }
        assert_eq!(t.preset_ids(), [4, 9], "added once");
        t.mark_edited();
        PartyTactics::load_predefined(&mut Game::new(&mut w, None, None), a, 9);
        let t = PartyTactics::of(&w, a).unwrap();
        assert_eq!(
            (t.preset(), t.preset_index(), t.edited(), t.preset_id()),
            (PresetKind::Predefined, 1, true, 0)
        );
        let mut t = t.clone();
        t.load(&TacticsRecord {
            preset_kind: 2,
            preset_index: 5,
            preset_ids: vec![4],
            party_ai: true,
            ..TacticsRecord::default()
        });
        assert_eq!(t.preset_id(), 0, "a place past the list");
    }

    /// `Load` (0x007AFBF0, 0x007AFDE0): only as many custom slots are read as the object has; whatever the save holds,
    /// it keeps three. `CopyEntryValues` (0x007AE160) copies only between lists of one length: a slot saved short is
    /// not loaded over the rows.
    #[test]
    fn a_load_keeps_three_slots_and_a_short_slot_does_not_load() {
        for saved_slots in [0, 2, 5] {
            let mut t = PartyTactics::default();
            t.load(&TacticsRecord {
                custom_slots: vec![Vec::new(); saved_slots],
                rows: PartyTactics::default().record().rows,
                ..TacticsRecord::default()
            });
            assert_eq!(t.custom_slots().len(), CUSTOM_SLOTS, "{saved_slots} saved slots");
        }
        let (mut w, _, a, _) = party();
        set_entry(&mut w, a, 1, [1, 3, 10, 2, 0]);
        let t = PartyTactics::of_mut(&mut w, a).unwrap();
        let mut short = t.record();
        short.custom_slots[0].truncate(1);
        t.load(&short);
        assert!(t.load_custom(0), "the slot exists");
        assert_eq!(t.row(1).unwrap().command(), 2, "rows of another length are not copied");
    }

    /// The screen's switch-off (0x007AE4B0, any other kind) resets every row, keeping its follower words, then turns it
    /// off.
    #[test]
    fn switching_off_resets_the_rows_and_keeps_their_followers() {
        let (mut w, _, a, b) = party();
        assert!(super::super::screen::set_attribute(
            &mut w,
            a,
            &["TacticsList", "0", "ConditionID"],
            &b.to_string()
        ));
        let t = PartyTactics::of_mut(&mut w, a).unwrap();
        t.switch_off();
        let r = t.row(1).unwrap();
        assert!(!r.enabled() && !t.party_ai());
        assert_eq!(r.condition_follower(), super::super::row::NamedFollower::Follower(b));
    }
}
