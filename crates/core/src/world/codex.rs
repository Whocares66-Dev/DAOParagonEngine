//! The journal's codex: sections (`CodexGroup`, one for each codex type of `plottypes`) of articles (`CodexEntry`, one for
//! each codex plot), each article locked until a flag of its plot gives it text, and unread (Updated) until the player opens
//! it.
//!
//! What happens, in order: the journal is made with its sections ([`Codex::from_plot_types`]); the plots' load gives each
//! codex plot its locked article and sorts the codex, numbering the articles from 1 across the sections (saves.rs); a flag
//! set TRUE with text unlocks its article and marks it unread, telling the module with event 100 and raising an alert
//! unless the plot is a tutorial ([`Functions::update_codex_entry`], from told.rs); a load unlocks the articles from the
//! flags alone, unread where the save says; the player's reading clears the marks.
//!
//! It stands for `Journal::Journal` 0x006F6350 (the sections), `Journal::AddCodexEntry` 0x006F4150,
//! `Journal::UpdateCodexEntry` 0x006F42D0, `Journal::SortCodexEntries` 0x006F5750, `Journal::RefreshCodexUpdated` 0x006ED6C0,
//! `Journal::GetUnreadCodexEntryNames` 0x006F1EE0, `CodexGroup::FindEntry` 0x006EC7D0, `CodexGroup::RefreshUpdated`
//! 0x006EC880, `CodexGroup::ClearUpdated` 0x006EC900, `CodexEntry::CodexEntry` 0x006F2810 and `CodexEntry::SetDescription`
//! 0x006F2C50. The alerts (`Notifications::AddCodexAlert` 0x00629D00, dropped in the loading mode; `AddUberCodexAlert`
//! 0x006290E0) are the interface's: an update leaves them in [`Codex::pending`] for the host.

use crate::scripting::commands::Functions;
use crate::scripting::events::{EventData, Queued};

/// The event `UpdateCodexEntry` queues to the module (the type stored at CScriptEvent +0, 0x006F45xx: 100), string 0 the entry's
/// resref, int 0 whether it was just unlocked, int 1 its name's strref and int 2 the text's.
pub const CODEX_UPDATED_EVENT: i32 = 100;

/// The plot types table (`GdaStore::FindTable(0x6C)` at 0x006F69EF) whose rows the journal's constructor makes codex groups of.
pub const CODEX_GROUP_TABLE: i32 = 0x6C;

/// The plot types column (hash 0xEB84EE4D, `PUSH` at 0x006F6A30) whose non-zero cell makes a row a codex group (`CMP dword
/// ptr [ESP + 0x1c], 0x0` at 0x006F6A54): the one `Plots::IsCodexType` reads by a row's ID (`PUSH` at 0x0075BCD8), IsCodex.
pub const CODEX_GROUP_SET_COLUMN: u32 = 0xEB84_EE4D;

/// The plot types column (hash 0xA4227C06, `PUSH` at 0x006F6A46; its name unread) holding a codex group's name's string id
/// (the LocString made of it at 0x006F6A80).
pub const CODEX_GROUP_NAME_COLUMN: u32 = 0xA422_7C06;

/// A codex entry (0x100 bytes in the exe).
#[derive(Clone, Debug, PartialEq)]
pub struct CodexEntry {
    /// The key (+0x58); `CodexGroup::FindEntry` compares it exactly.
    pub resref: String,
    /// Its name's string id (the TlkString at +0x84).
    pub name: u32,
    /// Its place in the whole sorted codex, from 1 (`Index`, set by `Codex::sort`); 0 before a sort.
    pub index: i32,
    /// `Locked`, true from the constructor until a description is set.
    pub locked: bool,
    /// `Updated` (+0xD4): set by a description given with `updated`, cleared by the player opening the entry.
    pub updated: bool,
    /// The descriptions by flag index (the TlkString array at +0xEC); u32::MAX for none.
    pub descriptions: Vec<u32>,
}

impl CodexEntry {
    /// `CodexEntry::CodexEntry` (0x006F2810): locked, not updated, index 0, no descriptions.
    pub fn new(resref: &str, name: u32) -> Self {
        CodexEntry {
            resref: resref.to_owned(),
            name,
            index: 0,
            locked: true,
            updated: false,
            descriptions: Vec::new(),
        }
    }

    /// `CodexEntry::SetDescription` (0x006F2C50): the array grows to hold the index (empty strings), the text is stored
    /// there, the entry is unlocked, and with `mark_updated` it is Updated.
    pub fn set_description(&mut self, index: usize, text: u32, mark_updated: bool) {
        if self.descriptions.len() <= index {
            self.descriptions.resize(index + 1, u32::MAX);
        }
        self.descriptions[index] = text;
        self.locked = false;
        if mark_updated {
            self.updated = true;
        }
    }
}

/// A codex group (a row of the codex groups table) and its entries.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CodexGroup {
    /// The group's id (+0xB8, the `CodexGroup` attribute), the one `AddCodexEntry` is given.
    pub id: i32,
    /// Its name's string id (the TlkString `Name` at +0x58, `CodexGroup::CodexGroup` 0x006F2D20).
    pub name: u32,
    pub entries: Vec<CodexEntry>,
    /// `Updated` (+0x8C): some entry of it is.
    pub updated: bool,
}

impl CodexGroup {
    /// `CodexGroup::FindEntry` (0x006EC7D0): the first entry whose resref is the one given, exactly.
    pub fn find_entry(&self, resref: &str) -> Option<usize> {
        self.entries.iter().position(|e| e.resref == resref)
    }

    /// `CodexGroup::RefreshUpdated` (0x006EC880): Updated is whether any entry is.
    pub fn refresh_updated(&mut self) {
        self.updated = self.entries.iter().any(|e| e.updated);
    }

    /// `CodexGroup::ClearUpdated` (0x006EC900): every entry's Updated cleared, then the group's.
    pub fn clear_updated(&mut self) {
        self.entries.iter_mut().for_each(|e| e.updated = false);
        self.updated = false;
    }
}

/// What an update asks the host to raise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodexAlert {
    /// `AddCodexAlert(resref, 0)`: the entry changed, or was unlocked without a banner.
    Entry,
    /// `AddUberCodexAlert(resref, name text)`: the banner of a newly unlocked entry, asked for with `uber`.
    Banner,
}

/// The result of `UpdateCodexEntry` for the host, which reads it as a message.
#[derive(Clone, Debug, PartialEq, bevy_ecs::message::Message)]
pub struct CodexUpdate {
    pub resref: String,
    /// Whether the entry was locked before.
    pub was_locked: bool,
    /// The entry's name string, for the banner's text.
    pub name: u32,
    pub alert: Option<CodexAlert>,
}

/// The journal's codex.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Codex {
    pub groups: Vec<CodexGroup>,
    /// The journal's own Updated (+0xAC): some group is.
    pub updated: bool,
    /// The alerts `update_codex_entry` asked for and the host has not raised (`Notifications::AddCodexAlert` 0x00629D00 /
    /// `AddUberCodexAlert` 0x006290E0), oldest first. The host drains it.
    pub pending: Vec<CodexUpdate>,
}

impl Codex {
    /// `Journal::AddCodexEntry` (0x006F4150): a new locked entry appended to the first group of that id; nothing for a group
    /// that isn't there. An entry of the same resref already in the group is not looked for.
    pub fn add_codex_entry(&mut self, group: i32, resref: &str, name: u32) {
        if let Some(g) = self.groups.iter_mut().find(|g| g.id == group) {
            g.entries.push(CodexEntry::new(resref, name));
        }
    }

    /// `Journal::UpdateCodexEntry` (0x006F42D0), the codex's part: the first group holding the resref has the description
    /// set at `flag`, and with `updated` the group's and the journal's Updated are raised. With `notify` the alert is chosen
    /// as the exe does: an entry that was open gets [`CodexAlert::Entry`]; one that was locked gets the banner if `uber`, else
    /// the plain alert. (The exe also sends a telemetry notice for `cod_aow_spellcombo` entries; that is the online
    /// plumbing, not kept.) Gating on the party existing is the host's. None if no group holds the entry.
    pub fn update_entry(
        &mut self,
        resref: &str,
        flag: usize,
        text: u32,
        updated: bool,
        notify: bool,
        uber: bool,
    ) -> Option<CodexUpdate> {
        let (g, at) = self
            .groups
            .iter()
            .enumerate()
            .find_map(|(g, group)| group.find_entry(resref).map(|at| (g, at)))?;
        let entry = &mut self.groups[g].entries[at];
        let was_locked = entry.locked;
        entry.set_description(flag, text, updated);
        let name = entry.name;
        if updated {
            self.groups[g].updated = true;
            self.updated = true;
        }
        let alert = notify.then_some(if was_locked && uber {
            CodexAlert::Banner
        } else {
            CodexAlert::Entry
        });
        Some(CodexUpdate {
            resref: resref.to_owned(),
            was_locked,
            name,
            alert,
        })
    }

    /// `Journal::SortCodexEntries` (0x006F5750): each group's entries sorted by resref (the wide strings' code units, the
    /// shorter first on a common start: `CodexEntryNameLess`, `_Insertion_sort` 0x006EE640), numbered from 1 across the
    /// groups in order; a group with no entries is removed, and takes no number.
    pub fn sort_codex_entries(&mut self) {
        let mut index = 1;
        self.groups.retain_mut(|g| {
            if g.entries.is_empty() {
                return false;
            }
            g.entries
                .sort_by(|a, b| a.resref.encode_utf16().cmp(b.resref.encode_utf16()));
            for e in &mut g.entries {
                e.index = index;
                index += 1;
            }
            true
        });
    }

    /// `Journal::RefreshCodexUpdated` (0x006ED6C0): every group refreshed, the journal's Updated whether any is.
    pub fn refresh_codex_updated(&mut self) {
        self.groups.iter_mut().for_each(CodexGroup::refresh_updated);
        self.updated = self.groups.iter().any(|g| g.updated);
    }

    /// `Journal::Journal` (0x006F6350), the codex's part: one empty group (`CodexGroup::CodexGroup` 0x006F2D20, not Updated)
    /// for each row of the plot types table, by its index (0x006F6A26 to 0x006F6AD2), whose two cell reads (the table's
    /// slot +0x48) both answer true (`AND BL, AL` at 0x006F6A50) and whose [`CODEX_GROUP_SET_COLUMN`] cell is not 0
    /// (0x006F6A54); the group's name is the string id in its [`CODEX_GROUP_NAME_COLUMN`] cell (0x006F6A77) and its id the
    /// row's index (`PUSH EBP` at 0x006F6A8A). `rows`: each row's two cells in index order, `None` where a read fails. The
    /// journal's Updated starts false (0x006F648A). The constructor's other lists start empty and the conversations' cap is
    /// 25 (`JOURNAL_CONVERSATIONS`, `Journal::default`).
    ///
    /// Left: no table (`JZ` at 0x006F69FA) is no groups, which an empty `rows` gives. The attributes' binding to their names,
    /// the class's registration and its message handlers, and the token "Journal" are the SmartData plumbing.
    pub fn journal(rows: impl IntoIterator<Item = (Option<i32>, Option<u32>)>) -> Self {
        Codex {
            groups: rows
                .into_iter()
                .zip(0..)
                .filter_map(|((set, name), id)| match (set, name) {
                    (Some(set), Some(name)) if set != 0 => Some(CodexGroup {
                        id,
                        name,
                        ..Default::default()
                    }),
                    _ => None,
                })
                .collect(),
            updated: false,
            pending: Vec::new(),
        }
    }

    /// The journal's codex sections from the plot types table as the host's data has it ([`Codex::journal`] over each row,
    /// by index, its two cells read through the column hashes); no sections without data.
    pub fn from_plot_types(data: Option<&dyn crate::world::game::Data>) -> Self {
        let Some(data) = data else {
            return Self::default();
        };
        let rows = data.m2da_rows(CODEX_GROUP_TABLE, "").unwrap_or(0);
        Self::journal((0..rows).map(|index| {
            let row = data.m2da_row_id(CODEX_GROUP_TABLE, index, "").unwrap_or(index);
            let cell = |column: u32| data.m2da_int_hashed(CODEX_GROUP_TABLE, column as i32, row);
            (
                cell(CODEX_GROUP_SET_COLUMN),
                cell(CODEX_GROUP_NAME_COLUMN).map(|n| n as u32),
            )
        }))
    }

    /// Empty groups of the ids given, unnamed, as [`Codex::journal`] makes them: a codex for a test of the rules after it.
    pub fn with_groups(ids: impl IntoIterator<Item = i32>) -> Self {
        Codex {
            groups: ids
                .into_iter()
                .map(|id| CodexGroup {
                    id,
                    ..Default::default()
                })
                .collect(),
            updated: false,
            pending: Vec::new(),
        }
    }

    /// `PlotManager::Load` (0x0075E300) for one plot of a codex type (`Plots::IsCodexType`), after `add_entry` made its entry
    /// (`PlotManager::LoadPlotResources` 0x0075DB80: group = the plot's entry type, resref = its field 3, name = its PlotName):
    /// every stored flag 0 to 127 of the plot (`stored`, with its journal text) is replayed through `UpdateCodexEntry` with
    /// notify and banner off and `updated` whether the entry's resref is in the save's unread list (PLMR 0x4089, exact). So after
    /// a load the unlocked entries are those with a flag set, and exactly the listed ones are Updated.
    pub fn load_plot(&mut self, resref: &str, stored: impl IntoIterator<Item = (usize, u32)>, saved_unread: &[String]) {
        let updated = saved_unread.iter().any(|n| n == resref);
        for (flag, text) in stored {
            self.update_entry(resref, flag, text, updated, false, false);
        }
    }

    /// `Journal::HandleMessage_MarkCodexAsReadMessage` (0x006EEA50): the first group holding the entry (exact resref) clears its
    /// Updated; then, found or not, the journal and its groups refresh (`RefreshCodexUpdated`).
    pub fn handle_message_mark_codex_as_read_message(&mut self, resref: &str) {
        if let Some(entry) = self
            .groups
            .iter_mut()
            .find_map(|g| g.find_entry(resref).map(|at| &mut g.entries[at]))
        {
            entry.updated = false;
        }
        self.refresh_codex_updated();
    }

    /// Part of `Journal::HandleMessage_MarkAllCodexAsReadMessage`: `Journal::HandleMessage_MarkAllCodexAsReadMessage` (0x006ED620): every group cleared (`ClearUpdated`), and the journal's
    /// own Updated set false directly, with no refresh.
    pub fn handle_mark_all_codex_as_read_message(&mut self) {
        self.groups.iter_mut().for_each(CodexGroup::clear_updated);
        self.updated = false;
    }

    /// `Journal::GetUnreadCodexEntryNames` (0x006F1EE0): the resrefs of the Updated entries, group by group, entry by entry.
    /// The plot manager's save writes this list (PLMR, 0x0075CE00).
    pub fn get_unread_codex_entry_names(&self) -> Vec<String> {
        self.groups
            .iter()
            .flat_map(|g| g.entries.iter())
            .filter(|e| e.updated)
            .map(|e| e.resref.clone())
            .collect()
    }
}

impl Functions<'_> {
    /// `Journal::UpdateCodexEntry` whole (0x006F42D0): the codex updated, and with `notify` the event 100 queued to the module
    /// (`AddEventDeltaTime(0, 0, module, module, 10, event)`, 0x006F4xxx) with the resref, whether the entry was just unlocked,
    /// the entry's name string id and the text's. The alert it asks for is returned for the host to raise. The exe sends the
    /// event only when the client app's +0x1AC is set (unread; here: a module exists).
    pub fn update_codex_entry(
        &mut self,
        resref: &str,
        flag: usize,
        text: u32,
        updated: bool,
        notify: bool,
        uber: bool,
    ) -> Option<CodexUpdate> {
        let update = self
            .game
            .world
            .journal
            .codex
            .update_entry(resref, flag, text, updated, notify, uber)?;
        // `AddCodexAlert` does nothing in game mode 9 (the loading mode, 0x00629D00); the banner has no such test.
        let loading = self.game.world.game_mode_controller.mode() == crate::gui::GameMode::Loading;
        if update.alert == Some(CodexAlert::Banner) || (update.alert.is_some() && !loading) {
            self.game.world.journal.codex.pending.push(update.clone());
        }
        if notify {
            let module = self.game.world.module();
            let mut e = EventData::new(CODEX_UPDATED_EVENT);
            e.creator = module;
            e.target = module;
            e.data.set_strings(vec![resref.to_owned()]);
            e.data
                .set_ints(vec![i32::from(update.was_locked), update.name as i32, text as i32]);
            let at = self.game.world.world_ms();
            self.game.world.queue_delayed_to(
                module,
                Queued {
                    at,
                    event: e,
                    script: None,
                },
            );
        }
        Some(update)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codex() -> Codex {
        let mut c = Codex::default();
        c.groups.push(CodexGroup {
            id: 1,
            ..Default::default()
        });
        c.groups.push(CodexGroup {
            id: 2,
            ..Default::default()
        });
        c.groups.push(CodexGroup {
            id: 3,
            ..Default::default()
        });
        c
    }

    /// `Journal::Journal` (0x006F6350): a row is a group only where both reads answer (`AND BL, AL` at 0x006F6A50) and the
    /// set column's cell is not 0 (0x006F6A54); a row with a set cell but no name read, or a name but no set read, is none.
    #[test]
    fn journal_makes_a_group_of_set_rows_whose_reads_both_answer() {
        let c = Codex::journal([
            (Some(1), Some(100)),
            (Some(0), Some(101)),
            (None, Some(102)),
            (Some(1), None),
            (Some(7), Some(104)),
        ]);
        let ids: Vec<i32> = c.groups.iter().map(|g| g.id).collect();
        assert_eq!(ids, [0, 4]);
    }

    /// `Journal::Journal` (0x006F6350): a group's id is the row's index (`PUSH EBP` at 0x006F6A8A), its name the name column's
    /// string id (0x006F6A80), with no entries and not Updated (`CodexGroup::CodexGroup` 0x006F2D20).
    #[test]
    fn journal_names_a_group_by_its_row_and_ids_it_by_index() {
        let c = Codex::journal([(Some(0), Some(9)), (None, None), (Some(1), Some(55))]);
        assert_eq!(
            c.groups,
            [CodexGroup {
                id: 2,
                name: 55,
                entries: Vec::new(),
                updated: false,
            }]
        );
        assert!(!c.updated);
        assert!(c.pending.is_empty());
    }

    /// `Journal::Journal` (0x006F6350): the groups keep the rows' order (push_back at 0x006F6AC6); no table (`JZ` at 0x006F69FA)
    /// is no group.
    #[test]
    fn journal_keeps_the_rows_order_and_no_table_is_no_group() {
        let c = Codex::journal([(Some(1), Some(30)), (Some(1), Some(10)), (Some(1), Some(20))]);
        let names: Vec<u32> = c.groups.iter().map(|g| g.name).collect();
        assert_eq!(names, [30, 10, 20]);
        assert!(Codex::journal(std::iter::empty()).groups.is_empty());
    }

    /// The constructor's groups take `AddCodexEntry`'s entries by the row's index (0x006F6A8A, 0x006F4150): an entry of index 1
    /// goes to the second row's group, one of a row made no group is dropped.
    #[test]
    fn journal_groups_take_entries_by_row_index() {
        let mut c = Codex::journal([(Some(0), Some(1)), (Some(1), Some(2))]);
        c.add_codex_entry(1, "cod_a", 10);
        c.add_codex_entry(0, "cod_b", 11);
        assert_eq!(c.groups.len(), 1);
        assert_eq!(c.groups[0].entries.len(), 1);
        assert_eq!(c.groups[0].entries[0].resref, "cod_a");
    }

    /// `PlotManager::WriteToSave` (0x0075CE00) writes `GetUnreadCodexEntryNames` (0x006F1EE0, CALL 0x0075D006) as PLMR 0x4089:
    /// the Updated entries' resrefs, group by group and entry by entry; an entry not Updated is left out.
    #[test]
    fn plot_manager_write_to_save_writes_the_updated_entries_group_by_group() {
        let mut c = codex();
        c.add_codex_entry(2, "cod_c", 1);
        c.add_codex_entry(1, "cod_b", 2);
        c.add_codex_entry(1, "cod_read", 3);
        c.add_codex_entry(1, "cod_a", 4);
        c.add_codex_entry(3, "cod_d", 5);
        for resref in ["cod_c", "cod_b", "cod_a", "cod_d"] {
            c.update_entry(resref, 0, 9, true, false, false);
        }
        c.update_entry("cod_read", 0, 9, false, false, false);
        assert_eq!(c.get_unread_codex_entry_names(), ["cod_b", "cod_a", "cod_c", "cod_d"]);
    }

    /// `PlotManager::WriteToSave` (0x0075CE00): each name goes to its own index in the journal's order (the loop 0x0075D053 to
    /// 0x0075D093); a journal with none writes an empty list, and an entry marked read drops out of it.
    #[test]
    fn plot_manager_write_to_save_an_empty_or_read_codex_writes_no_names() {
        let mut c = codex();
        assert!(c.get_unread_codex_entry_names().is_empty());
        c.add_codex_entry(1, "cod_a", 1);
        c.add_codex_entry(1, "cod_b", 2);
        c.update_entry("cod_a", 0, 9, true, false, false);
        c.update_entry("cod_b", 0, 9, true, false, false);
        c.handle_message_mark_codex_as_read_message("cod_a");
        assert_eq!(c.get_unread_codex_entry_names(), ["cod_b"]);
        c.handle_mark_all_codex_as_read_message();
        assert!(c.get_unread_codex_entry_names().is_empty());
    }

    /// `Journal::GetUnreadCodexEntryNames` (0x006F1EE0): an entry whose Updated (+0xD4, 0x006F1F67) is set has its name
    /// appended (0x006F1F9C); one not Updated, locked or unlocked, is left out.
    #[test]
    fn get_unread_codex_entry_names_lists_only_the_updated_entries() {
        let mut c = codex();
        c.add_codex_entry(1, "cod_locked", 1);
        c.add_codex_entry(1, "cod_new", 2);
        c.add_codex_entry(1, "cod_open", 3);
        c.update_entry("cod_new", 0, 9, true, false, false);
        c.update_entry("cod_open", 0, 9, false, false, false);
        assert_eq!(c.get_unread_codex_entry_names(), ["cod_new"]);
    }

    /// `Journal::GetUnreadCodexEntryNames` (0x006F1EE0): groups in their order (0x006F1F07-0x006F1FC3), entries in theirs within
    /// a group (0x006F1F42-0x006F1FAD); nothing is sorted by name.
    #[test]
    fn get_unread_codex_entry_names_keeps_group_then_entry_order() {
        let mut c = codex();
        c.add_codex_entry(3, "cod_a", 1);
        c.add_codex_entry(1, "cod_z", 2);
        c.add_codex_entry(1, "cod_m", 3);
        c.add_codex_entry(2, "cod_b", 4);
        for resref in ["cod_a", "cod_z", "cod_m", "cod_b"] {
            c.update_entry(resref, 0, 9, true, false, false);
        }
        assert_eq!(c.get_unread_codex_entry_names(), ["cod_z", "cod_m", "cod_b", "cod_a"]);
    }

    /// `Journal::GetUnreadCodexEntryNames` (0x006F1EE0): a group with no entries (`JBE` at 0x006F1F40) or none Updated adds
    /// nothing and the later groups are still walked; no groups at all is an empty list.
    #[test]
    fn get_unread_codex_entry_names_skips_empty_and_read_groups() {
        assert!(Codex::default().get_unread_codex_entry_names().is_empty());
        let mut c = codex();
        c.add_codex_entry(2, "cod_read", 1);
        c.add_codex_entry(3, "cod_last", 2);
        c.update_entry("cod_read", 0, 9, false, false, false);
        c.update_entry("cod_last", 0, 9, true, false, false);
        assert_eq!(c.get_unread_codex_entry_names(), ["cod_last"]);
    }

    /// `Journal::GetUnreadCodexEntryNames` (0x006F1EE0): the name pushed is the entry's own (+0x58, 0x006F1F92), case kept, and
    /// an entry of a repeated resref is appended each time it is Updated.
    #[test]
    fn get_unread_codex_entry_names_copies_each_name_as_held() {
        let mut c = codex();
        c.groups[0].entries.push(CodexEntry::new("Cod_Mixed", 1));
        c.groups[1].entries.push(CodexEntry::new("cod_twice", 2));
        c.groups[2].entries.push(CodexEntry::new("cod_twice", 3));
        for g in &mut c.groups {
            g.entries[0].updated = true;
        }
        assert_eq!(
            c.get_unread_codex_entry_names(),
            ["Cod_Mixed", "cod_twice", "cod_twice"]
        );
    }

    /// The groups' ids, then each entry as (group id, resref, index), in the codex's order.
    fn sorted_view(c: &Codex) -> (Vec<i32>, Vec<(i32, String, i32)>) {
        let ids = c.groups.iter().map(|g| g.id).collect();
        let entries = c
            .groups
            .iter()
            .flat_map(|g| g.entries.iter().map(move |e| (g.id, e.resref.clone(), e.index)))
            .collect();
        (ids, entries)
    }

    /// `Journal::SortCodexEntries` (0x006F5750): an empty group is removed (VectorRemoveValue 0x004E9640) and the walk steps
    /// back (`SUB EBX, 1` at 0x006F5810), so empty groups side by side all go, at the front, between and at the end.
    #[test]
    fn sort_codex_entries_removes_every_empty_group_even_side_by_side() {
        let mut c = Codex::with_groups([1, 2, 3, 4, 5, 6]);
        c.add_codex_entry(3, "cod_a", 0);
        c.add_codex_entry(6, "cod_b", 0);
        c.sort_codex_entries();
        assert_eq!(sorted_view(&c).0, [3, 6]);
    }

    /// `Journal::SortCodexEntries` (0x006F5750): the groups left keep their order; the walk only removes.
    #[test]
    fn sort_codex_entries_keeps_the_groups_order() {
        let mut c = Codex::with_groups([9, 2, 7]);
        c.add_codex_entry(9, "cod_z", 0);
        c.add_codex_entry(2, "cod_a", 0);
        c.add_codex_entry(7, "cod_m", 0);
        c.sort_codex_entries();
        assert_eq!(sorted_view(&c).0, [9, 2, 7]);
    }

    /// `Journal::SortCodexEntries` (0x006F5750): `CodexEntryNameLess` (`_Insertion_sort` 0x006EE640) compares the resrefs' code
    /// units unsigned, case counting (upper case before lower), a resref before any it is the start of.
    #[test]
    fn sort_codex_entries_orders_by_code_units_shorter_first() {
        let mut c = Codex::with_groups([1]);
        for r in ["cod_b", "cod_a_2", "cod_a", "Cod_z", "cod_\u{e9}", "cod_A"] {
            c.add_codex_entry(1, r, 0);
        }
        c.sort_codex_entries();
        let order: Vec<String> = sorted_view(&c).1.into_iter().map(|e| e.1).collect();
        assert_eq!(order, ["Cod_z", "cod_A", "cod_a", "cod_a_2", "cod_b", "cod_\u{e9}"]);
    }

    /// `Journal::SortCodexEntries` (0x006F5750): each group is sorted on its own (_Sort over the group's +0x9C, 0x006F5857);
    /// no entry moves to another group.
    #[test]
    fn sort_codex_entries_sorts_within_each_group_only() {
        let mut c = Codex::with_groups([1, 2]);
        c.add_codex_entry(1, "cod_z", 0);
        c.add_codex_entry(1, "cod_y", 0);
        c.add_codex_entry(2, "cod_b", 0);
        c.add_codex_entry(2, "cod_a", 0);
        c.sort_codex_entries();
        let groups: Vec<(i32, String)> = sorted_view(&c).1.into_iter().map(|e| (e.0, e.1)).collect();
        assert_eq!(
            groups,
            [
                (1, "cod_y".to_owned()),
                (1, "cod_z".to_owned()),
                (2, "cod_a".to_owned()),
                (2, "cod_b".to_owned())
            ]
        );
    }

    /// `Journal::SortCodexEntries` (0x006F5750): one counter from 1 (0x006F575B) numbers the entries across the groups in
    /// order and in each group's sorted order (0x006F58A5); a removed group takes no number.
    #[test]
    fn sort_codex_entries_numbers_from_1_across_groups_skipping_removed_ones() {
        let mut c = Codex::with_groups([1, 2, 3]);
        c.add_codex_entry(1, "cod_b", 0);
        c.add_codex_entry(1, "cod_a", 0);
        c.add_codex_entry(3, "cod_d", 0);
        c.add_codex_entry(3, "cod_c", 0);
        c.sort_codex_entries();
        let numbered: Vec<(String, i32)> = sorted_view(&c).1.into_iter().map(|e| (e.1, e.2)).collect();
        assert_eq!(
            numbered,
            [
                ("cod_a".to_owned(), 1),
                ("cod_b".to_owned(), 2),
                ("cod_c".to_owned(), 3),
                ("cod_d".to_owned(), 4)
            ]
        );
    }

    /// `Journal::SortCodexEntries` (0x006F5750): the sort moves the entries' pointers, so each entry keeps its name, Locked,
    /// Updated and descriptions.
    #[test]
    fn sort_codex_entries_moves_entries_whole() {
        let mut c = Codex::with_groups([1]);
        c.add_codex_entry(1, "cod_b", 20);
        c.add_codex_entry(1, "cod_a", 10);
        c.update_entry("cod_b", 1, 7, true, false, false);
        c.sort_codex_entries();
        let a = &c.groups[0].entries[0];
        let b = &c.groups[0].entries[1];
        assert_eq!(
            (a.resref.as_str(), a.name, a.locked, a.updated),
            ("cod_a", 10, true, false)
        );
        assert!(a.descriptions.is_empty());
        assert_eq!(
            (b.resref.as_str(), b.name, b.locked, b.updated),
            ("cod_b", 20, false, true)
        );
        assert_eq!(b.descriptions, [u32::MAX, 7]);
    }

    /// `Journal::SortCodexEntries` (0x006F5750): no groups (`JBE` at 0x006F5779), or only empty ones, leave no groups.
    #[test]
    fn sort_codex_entries_of_no_or_only_empty_groups_leaves_none() {
        let mut c = Codex::default();
        c.sort_codex_entries();
        assert!(c.groups.is_empty());
        let mut c = Codex::with_groups([1, 2]);
        c.sort_codex_entries();
        assert!(c.groups.is_empty());
    }

    /// `PlotManager::LoadPlotResources` (0x0075DB80) sorts after adding (CALL 0x0075E2AF): an entry updated after the sort is
    /// found by resref in its new place, and its group is the one it was added to.
    #[test]
    fn sort_codex_entries_then_updates_find_entries_in_their_sorted_place() {
        let mut c = Codex::with_groups([1, 2]);
        c.add_codex_entry(2, "cod_b", 0);
        c.add_codex_entry(2, "cod_a", 0);
        c.sort_codex_entries();
        c.update_entry("cod_b", 0, 5, true, false, false);
        assert_eq!(c.groups.len(), 1);
        assert_eq!(c.groups[0].id, 2);
        assert!(c.groups[0].entries[1].updated && !c.groups[0].entries[0].updated);
        assert_eq!(c.get_unread_codex_entry_names(), ["cod_b"]);
    }

    /// A world whose journal's codex is [`codex`]'s, with one entry `cod_a` (name 10) in group 1.
    fn world_with_entry() -> crate::world::World {
        let mut w = crate::world::World::default();
        w.journal.codex = codex();
        w.journal.codex.add_codex_entry(1, "cod_a", 10);
        w
    }

    /// The codex-updated events queued, as (to, event).
    fn codex_events(w: &crate::world::World) -> Vec<(u32, EventData)> {
        w.pending_events()
            .into_iter()
            .filter(|(_, q)| q.event.kind == CODEX_UPDATED_EVENT)
            .map(|(to, q)| (to, q.event.clone()))
            .collect()
    }

    /// `Journal::UpdateCodexEntry` (0x006F42D0): the first group in the journal's order holding the resref (FindEntry
    /// 0x006F4376, the loop left at 0x006F437F) is the one updated; a later group's entry of that resref is untouched.
    #[test]
    fn update_codex_entry_updates_the_first_group_holding_the_resref() {
        let mut c = codex();
        c.add_codex_entry(2, "cod_a", 1);
        c.add_codex_entry(3, "cod_a", 2);
        c.update_entry("cod_a", 0, 5, true, false, false);
        assert!(!c.groups[1].entries[0].locked && c.groups[1].entries[0].updated);
        assert!(c.groups[2].entries[0].locked && !c.groups[2].entries[0].updated);
        assert!(c.groups[2].entries[0].descriptions.is_empty());
    }

    /// `Journal::UpdateCodexEntry` (0x006F42D0): a resref no group holds changes nothing (the loop runs out to 0x006F4610):
    /// no Updated, no alert, no event.
    #[test]
    fn update_codex_entry_of_a_missing_resref_does_nothing() {
        let mut w = world_with_entry();
        let before = w.journal.codex.clone();
        assert_eq!(
            crate::scripting::delivery::functions(&mut w).update_codex_entry("cod_none", 0, 5, true, true, true),
            None
        );
        assert_eq!(w.journal.codex, before);
        assert!(codex_events(&w).is_empty());
    }

    /// `Journal::UpdateCodexEntry` (0x006F42D0): the entry found gets `SetDescription(flag, text, updated)` (0x006F43B4): the
    /// text at the flag's index, unlocked, Updated when asked.
    #[test]
    fn update_codex_entry_sets_the_description_at_the_flag() {
        let mut c = codex();
        c.add_codex_entry(1, "cod_a", 10);
        c.update_entry("cod_a", 2, 7, false, false, false);
        let e = &c.groups[0].entries[0];
        assert_eq!(e.descriptions, [u32::MAX, u32::MAX, 7]);
        assert!(!e.locked && !e.updated);
        c.update_entry("cod_a", 1, 6, true, false, false);
        assert!(c.groups[0].entries[0].updated);
    }

    /// `Journal::UpdateCodexEntry` (0x006F42D0): with `updated` the entry's group (+0x8C) and the journal (+0xF8) are Updated
    /// (0x006F43DC-0x006F43F9); without it neither is (`JZ` at 0x006F43BB); no other group changes.
    #[test]
    fn update_codex_entry_marks_its_group_and_the_journal_only_with_updated() {
        let mut c = codex();
        c.add_codex_entry(2, "cod_a", 10);
        c.update_entry("cod_a", 0, 5, false, false, false);
        assert!(!c.groups[1].updated && !c.updated);
        c.update_entry("cod_a", 1, 6, true, false, false);
        assert!(c.groups[1].updated && c.updated);
        assert!(!c.groups[0].updated && !c.groups[2].updated);
    }

    /// `Journal::UpdateCodexEntry` (0x006F42D0): without `notify` (`JZ` at 0x006F4404) no alert is raised and no event queued.
    #[test]
    fn update_codex_entry_without_notify_raises_nothing() {
        let mut w = world_with_entry();
        let u = crate::scripting::delivery::functions(&mut w)
            .update_codex_entry("cod_a", 0, 5, true, false, true)
            .unwrap();
        assert_eq!(u.alert, None);
        assert!(w.journal.codex.pending.is_empty());
        assert!(codex_events(&w).is_empty());
    }

    /// `Journal::UpdateCodexEntry` (0x006F42D0): an entry open before the call (Locked read at 0x006F439A, before
    /// SetDescription) gets the plain alert (`AddCodexAlert(resref, 0)`, 0x006F4510), `uber` or not.
    #[test]
    fn update_codex_entry_an_open_entry_gets_the_plain_alert() {
        for uber in [false, true] {
            let mut w = world_with_entry();
            let mut f = crate::scripting::delivery::functions(&mut w);
            f.update_codex_entry("cod_a", 0, 5, false, false, false);
            let u = f.update_codex_entry("cod_a", 1, 6, true, true, uber).unwrap();
            assert!(!u.was_locked);
            assert_eq!(u.alert, Some(CodexAlert::Entry));
            assert_eq!(w.journal.codex.pending, [u]);
        }
    }

    /// `Journal::UpdateCodexEntry` (0x006F42D0): a locked entry gets the banner (`AddUberCodexAlert`, 0x006F4509) with `uber`,
    /// the plain alert without (`JZ` at 0x006F44DC); the update carries the resref and the entry's name for the banner.
    #[test]
    fn update_codex_entry_a_locked_entry_gets_the_banner_only_with_uber() {
        let mut w = world_with_entry();
        let u = crate::scripting::delivery::functions(&mut w)
            .update_codex_entry("cod_a", 0, 5, true, true, true)
            .unwrap();
        assert!(u.was_locked);
        assert_eq!(u.alert, Some(CodexAlert::Banner));
        assert_eq!((u.resref.as_str(), u.name), ("cod_a", 10));
        let mut w = world_with_entry();
        let u = crate::scripting::delivery::functions(&mut w)
            .update_codex_entry("cod_a", 0, 5, true, true, false)
            .unwrap();
        assert!(u.was_locked);
        assert_eq!(u.alert, Some(CodexAlert::Entry));
    }

    /// `Journal::UpdateCodexEntry` (0x006F42D0): with `notify` one event [`CODEX_UPDATED_EVENT`] (+0x20 = 100, 0x006F45A3) is
    /// queued to the module from the module (+0x24, `AddEventDeltaTime(0, 0, module, module, 10, event)` 0x006F460B), due now.
    #[test]
    fn update_codex_entry_queues_the_event_to_the_module_now() {
        let mut w = world_with_entry();
        crate::scripting::delivery::functions(&mut w).update_codex_entry("cod_a", 0, 5, true, true, false);
        let module = w.module();
        let events = codex_events(&w);
        assert_eq!(events.len(), 1);
        let (to, e) = &events[0];
        assert_eq!(*to, module);
        assert_eq!((e.creator, e.target), (module, module));
        let at = w
            .pending_events()
            .into_iter()
            .find(|(_, q)| q.event.kind == CODEX_UPDATED_EVENT)
            .unwrap()
            .1
            .at;
        assert_eq!(at, w.world_ms());
    }

    /// `Journal::UpdateCodexEntry` (0x006F42D0): the event's string 0 is the resref (0x006F45AD); int 0 is 1 for an entry locked
    /// before and open now, else 0 (0x006F45B2-0x006F45D2); int 1 the name's string id (0x006F45EA); int 2 the text's (0x006F45FB).
    #[test]
    fn update_codex_entry_fills_the_event_with_resref_unlock_name_and_text() {
        let mut w = world_with_entry();
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.update_codex_entry("cod_a", 0, 5, true, true, false);
        f.update_codex_entry("cod_a", 1, 6, true, true, false);
        let events = codex_events(&w);
        assert_eq!(events.len(), 2);
        let mut ints: Vec<Vec<i32>> = events.iter().map(|(_, e)| e.data.ints().to_vec()).collect();
        ints.sort();
        assert_eq!(ints, [vec![0, 10, 6], vec![1, 10, 5]]);
        assert!(events.iter().all(|(_, e)| e.data.strings() == ["cod_a"]));
    }

    /// `Journal::UpdateCodexEntry` (0x006F42D0) through `Notifications::AddCodexAlert` (0x00629D00): in the loading mode the
    /// plain alert is dropped and the banner (`AddUberCodexAlert` 0x006290E0) is not; the event is queued either way.
    #[test]
    fn update_codex_entry_loading_drops_the_plain_alert_but_not_the_banner() {
        let mut w = world_with_entry();
        w.game_mode_controller.set_mode_for_test(crate::gui::GameMode::Loading);
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.update_codex_entry("cod_a", 0, 5, true, true, false);
        assert!(f.game.world.journal.codex.pending.is_empty());
        f.update_codex_entry("cod_a", 1, 6, true, true, false);
        assert!(f.game.world.journal.codex.pending.is_empty());
        assert_eq!(codex_events(&w).len(), 2);
        let mut w = world_with_entry();
        w.game_mode_controller.set_mode_for_test(crate::gui::GameMode::Loading);
        let u = crate::scripting::delivery::functions(&mut w)
            .update_codex_entry("cod_a", 0, 5, true, true, true)
            .unwrap();
        assert_eq!(w.journal.codex.pending, [u]);
    }

    /// `CodexEntry::SetDescription` (0x006F2C50): an index at or past the end grows the list to exactly index + 1 (`JA` at
    /// 0x006F2C85, resize at 0x006F2C8D); the slots below it hold no text.
    #[test]
    fn set_description_grows_the_list_to_hold_the_index() {
        let mut e = CodexEntry::new("cod_a", 1);
        e.set_description(3, 40, false);
        assert_eq!(e.descriptions, [u32::MAX, u32::MAX, u32::MAX, 40]);
        e.set_description(4, 50, false);
        assert_eq!(e.descriptions.len(), 5);
        assert_eq!(e.descriptions[4], 50);
    }

    /// `CodexEntry::SetDescription` (0x006F2C50): the text replaces what the index held (0x006F2CCB-0x006F2CFA); an index
    /// inside the list neither grows nor shrinks it.
    #[test]
    fn set_description_replaces_the_text_at_an_index_inside_the_list() {
        let mut e = CodexEntry::new("cod_a", 1);
        e.set_description(2, 30, false);
        e.set_description(1, 20, false);
        e.set_description(1, 21, false);
        assert_eq!(e.descriptions, [u32::MAX, 21, 30]);
    }

    /// `CodexEntry::SetDescription` (0x006F2C50): only the index given is written; the other descriptions stand.
    #[test]
    fn set_description_leaves_the_other_descriptions() {
        let mut e = CodexEntry::new("cod_a", 1);
        e.set_description(0, 10, false);
        e.set_description(2, 30, false);
        e.set_description(1, 20, true);
        assert_eq!(e.descriptions, [10, 20, 30]);
    }

    /// `CodexEntry::SetDescription` (0x006F2C50): Locked (+0xC4) is cleared on every call (0x006F2D07), Updated asked or not.
    #[test]
    fn set_description_unlocks_the_entry_either_way() {
        for mark in [false, true] {
            let mut e = CodexEntry::new("cod_a", 1);
            e.set_description(0, 10, mark);
            assert!(!e.locked);
        }
    }

    /// `CodexEntry::SetDescription` (0x006F2C50): with markUpdated Updated (+0xD4) is set (0x006F2D17); without it Updated is
    /// left as it was, never cleared (`JZ` at 0x006F2D0A).
    #[test]
    fn set_description_sets_updated_only_when_asked_and_never_clears_it() {
        let mut e = CodexEntry::new("cod_a", 1);
        e.set_description(0, 10, false);
        assert!(!e.updated);
        e.set_description(1, 20, true);
        assert!(e.updated);
        e.set_description(2, 30, false);
        assert!(e.updated);
    }

    /// `Journal::UpdateCodexEntry` (0x006F42D0) reaches `SetDescription` through the entry found: the flag is the index, the
    /// text stored there, and an update not marked leaves an Updated entry Updated.
    #[test]
    fn set_description_through_update_codex_entry_keeps_updated() {
        let mut c = codex();
        c.add_codex_entry(1, "cod_a", 1);
        c.update_entry("cod_a", 2, 7, true, false, false);
        c.update_entry("cod_a", 0, 5, false, false, false);
        let e = &c.groups[0].entries[0];
        assert_eq!(e.descriptions, [5, u32::MAX, 7]);
        assert!(e.updated && !e.locked);
        assert_eq!(c.get_unread_codex_entry_names(), ["cod_a"]);
    }

    /// `CodexEntry::CodexEntry` (0x006F2810): the resref (+0x58, 0x006F286F) is the one given, exactly, case kept.
    #[test]
    fn codex_entry_keeps_the_resref_given() {
        assert_eq!(CodexEntry::new("Cod_Mixed_Case", 1).resref, "Cod_Mixed_Case");
    }

    /// `CodexEntry::CodexEntry` (0x006F2810): the name (the TlkString at +0x80, 0x006F2884) is the string id given.
    #[test]
    fn codex_entry_keeps_the_name_given() {
        assert_eq!(CodexEntry::new("cod_a", 12345).name, 12345);
    }

    /// `CodexEntry::CodexEntry` (0x006F2810): a new entry is Locked (+0xC4 = 1, 0x006F28AD).
    #[test]
    fn codex_entry_starts_locked() {
        assert!(CodexEntry::new("cod_a", 1).locked);
    }

    /// `CodexEntry::CodexEntry` (0x006F2810): a new entry is not Updated (+0xD4 = 0, 0x006F28C1), so one just added
    /// (`Journal::AddCodexEntry` 0x006F4150) is not among the unread names.
    #[test]
    fn codex_entry_starts_not_updated() {
        assert!(!CodexEntry::new("cod_a", 1).updated);
        let mut c = codex();
        c.add_codex_entry(1, "cod_a", 1);
        assert!(c.get_unread_codex_entry_names().is_empty());
        assert!(!c.groups[0].updated);
    }

    /// `CodexEntry::CodexEntry` (0x006F2810): Index (+0xB4) starts 0 (0x006F2898), until a sort numbers it from 1.
    #[test]
    fn codex_entry_starts_at_index_0() {
        assert_eq!(CodexEntry::new("cod_a", 1).index, 0);
        let mut c = codex();
        c.add_codex_entry(1, "cod_a", 1);
        assert_eq!(c.groups[0].entries[0].index, 0);
        c.sort_codex_entries();
        assert_eq!(c.groups[0].entries[0].index, 1);
    }

    /// `CodexEntry::CodexEntry` (0x006F2810): no descriptions (an empty DynArray at +0xE4, 0x006F28E1).
    #[test]
    fn codex_entry_starts_with_no_descriptions() {
        assert!(CodexEntry::new("cod_a", 1).descriptions.is_empty());
    }

    /// `Journal::GetUnreadCodexEntryNames` (0x006F1EE0) only reads: the entries', groups' and journal's Updated stand after it.
    #[test]
    fn get_unread_codex_entry_names_changes_nothing() {
        let mut c = codex();
        c.add_codex_entry(1, "cod_a", 1);
        c.add_codex_entry(2, "cod_b", 2);
        c.update_entry("cod_a", 0, 9, true, false, false);
        let before = c.clone();
        let _ = c.get_unread_codex_entry_names();
        assert_eq!(c, before);
        assert_eq!(c.get_unread_codex_entry_names(), ["cod_a"]);
    }

    /// An entry is locked until a flag gives it text, and only then can the player have anything unread in it
    /// (CodexEntry::CodexEntry 0x006F2810, SetDescription 0x006F2C50).
    #[test]
    fn an_entry_unlocks_when_given_text_and_is_unread_only_if_asked() {
        let mut c = codex();
        c.add_codex_entry(1, "cod_a", 10);
        assert!(c.groups[0].entries[0].locked);
        assert!(c.update_entry("cod_a", 0, 5, false, false, false).is_some());
        assert!(!c.groups[0].entries[0].locked);
        assert!(c.get_unread_codex_entry_names().is_empty());
        c.update_entry("cod_a", 1, 6, true, false, false);
        assert_eq!(c.get_unread_codex_entry_names(), ["cod_a"]);
        assert!(c.groups[0].updated && c.updated);
    }

    /// Entries added to a group that does not exist are dropped, and an update of a missing entry changes nothing
    /// (AddCodexEntry's group search; UpdateCodexEntry's loop ends without a find).
    #[test]
    fn unknown_groups_and_entries_are_ignored() {
        let mut c = codex();
        c.add_codex_entry(99, "cod_a", 10);
        assert!(c.groups.iter().all(|g| g.entries.is_empty()));
        assert_eq!(c.update_entry("cod_a", 0, 5, true, true, true), None);
        assert!(!c.updated);
    }

    /// Only a newly unlocked entry may raise the banner; an entry already open raises the plain alert, and notify off raises none.
    #[test]
    fn the_banner_is_for_a_newly_unlocked_entry_only() {
        let mut c = codex();
        c.add_codex_entry(1, "cod_a", 10);
        assert_eq!(
            c.update_entry("cod_a", 0, 5, true, true, true).unwrap().alert,
            Some(CodexAlert::Banner)
        );
        assert_eq!(
            c.update_entry("cod_a", 1, 6, true, true, true).unwrap().alert,
            Some(CodexAlert::Entry)
        );
        assert_eq!(c.update_entry("cod_a", 2, 7, true, false, true).unwrap().alert, None);
    }

    /// The sorted codex numbers its entries 1.. across groups in the groups' order, by resref within a group, and drops a group
    /// with nothing in it (SortCodexEntries 0x006F5750).
    #[test]
    fn sorting_numbers_entries_across_groups_and_drops_empty_groups() {
        let mut c = codex();
        c.add_codex_entry(1, "cod_b", 0);
        c.add_codex_entry(1, "cod_a", 0);
        c.add_codex_entry(3, "cod_c", 0);
        c.sort_codex_entries();
        assert_eq!(c.groups.len(), 2);
        let order: Vec<_> = c
            .groups
            .iter()
            .flat_map(|g| &g.entries)
            .map(|e| (e.resref.as_str(), e.index))
            .collect();
        assert_eq!(order, [("cod_a", 1), ("cod_b", 2), ("cod_c", 3)]);
    }

    /// A load replays each stored flag, unlocking the entry, and leaves Updated exactly on the saved-unread ones; reading one
    /// entry clears just it and refreshes the group (PlotManager::Load 0x0075E300, MarkCodexAsRead 0x006EEA50, MarkAll 0x006ED620).
    #[test]
    fn a_load_restores_what_was_unread_and_reading_clears_it() {
        let mut c = Codex::with_groups([4]);
        c.add_codex_entry(4, "cod_a", 1);
        c.add_codex_entry(4, "cod_b", 2);
        c.add_codex_entry(4, "cod_c", 3);
        c.load_plot("cod_a", [(0, 10), (3, 11)], &["cod_a".to_owned()]);
        c.load_plot("cod_b", [(0, 12)], &["cod_a".to_owned()]);
        assert!(!c.groups[0].entries[0].locked && c.groups[0].entries[2].locked);
        assert_eq!(c.get_unread_codex_entry_names(), ["cod_a"]);
        assert_eq!(c.groups[0].entries[0].descriptions, [10, u32::MAX, u32::MAX, 11]);
        c.handle_message_mark_codex_as_read_message("cod_a");
        assert!(c.get_unread_codex_entry_names().is_empty() && !c.updated && !c.groups[0].updated);
        c.update_entry("cod_b", 1, 5, true, false, false);
        c.handle_mark_all_codex_as_read_message();
        assert!(c.get_unread_codex_entry_names().is_empty() && !c.updated);
    }

    /// A group is Updated exactly when one of its entries is, after a refresh; clearing it reads every entry (RefreshUpdated
    /// 0x006EC880, ClearUpdated 0x006EC900, RefreshCodexUpdated 0x006ED6C0).
    #[test]
    fn updated_flags_follow_their_entries() {
        let mut c = codex();
        c.add_codex_entry(1, "cod_a", 0);
        c.update_entry("cod_a", 0, 1, true, false, false);
        c.groups[0].updated = false;
        c.updated = false;
        c.refresh_codex_updated();
        assert!(c.groups[0].updated && c.updated);
        c.groups[0].clear_updated();
        c.refresh_codex_updated();
        assert!(!c.updated && c.get_unread_codex_entry_names().is_empty());
    }

    /// A group whose entries have these Updated flags, its own Updated as given.
    fn group_of(flags: &[bool], updated: bool) -> CodexGroup {
        CodexGroup {
            id: 1,
            name: 0,
            entries: flags
                .iter()
                .enumerate()
                .map(|(i, &f)| {
                    let mut e = CodexEntry::new(&format!("cod_{i}"), 0);
                    e.updated = f;
                    e
                })
                .collect(),
            updated,
        }
    }

    /// One Updated entry makes the group Updated, first, middle or last in its list (0x006EC8D2 sets BL, 0x006EC8EF stores it).
    #[test]
    fn refresh_updated_is_set_by_any_updated_entry_wherever_it_sits() {
        for at in 0..3 {
            let mut flags = [false; 3];
            flags[at] = true;
            let mut g = group_of(&flags, false);
            g.refresh_updated();
            assert!(g.updated, "entry {at}");
        }
    }

    /// With no entry Updated the group is cleared, even one Updated before: the value starts false (0x006EC88C) and is stored
    /// whole (0x006EC8EF).
    #[test]
    fn refresh_updated_clears_a_group_with_no_updated_entry() {
        let mut g = group_of(&[false, false], true);
        g.refresh_updated();
        assert!(!g.updated);
    }

    /// An empty group skips the loop (0x006EC8A0) and is left not Updated, whatever it was.
    #[test]
    fn refresh_updated_clears_an_empty_group() {
        let mut g = group_of(&[], true);
        g.refresh_updated();
        assert!(!g.updated);
    }

    /// The refresh only reads the entries' Updated bytes (+0xD4 through GetByte): each entry keeps its own.
    #[test]
    fn refresh_updated_leaves_the_entries_flags_alone() {
        let mut g = group_of(&[true, false, true], false);
        g.refresh_updated();
        let flags: Vec<_> = g.entries.iter().map(|e| e.updated).collect();
        assert_eq!(flags, [true, false, true]);
    }

    /// Every entry's Updated is cleared, set or not, first to last (0x006EC94C in the loop to 0x006EC98B).
    #[test]
    fn clear_updated_clears_every_entry() {
        let mut g = group_of(&[true, false, true, true], true);
        g.clear_updated();
        assert!(g.entries.iter().all(|e| !e.updated));
    }

    /// The group's own Updated is cleared, even set before (0x006EC99A).
    #[test]
    fn clear_updated_clears_the_group() {
        let mut g = group_of(&[true], true);
        g.clear_updated();
        assert!(!g.updated);
    }

    /// An empty group skips the loop (0x006EC91D) and still has its own Updated cleared.
    #[test]
    fn clear_updated_clears_an_empty_group() {
        let mut g = group_of(&[], true);
        g.clear_updated();
        assert!(!g.updated && g.entries.is_empty());
    }

    /// Only the Updated flags are written (0x006EC94C, 0x006EC99A): the rest of each entry stays as it was.
    #[test]
    fn clear_updated_writes_only_the_updated_flags() {
        let mut g = group_of(&[true, false], true);
        g.entries[0].set_description(1, 7, true);
        g.entries[0].index = 3;
        g.entries[1].name = 9;
        let before = g.clone();
        g.clear_updated();
        for (e, b) in g.entries.iter().zip(&before.entries) {
            assert_eq!(
                CodexEntry {
                    updated: b.updated,
                    ..e.clone()
                },
                *b
            );
        }
        assert_eq!(g.id, before.id);
        assert_eq!(g.name, before.name);
    }

    /// A journal of these groups, each of the entry flags given, Updated where one of its entries is, and the journal Updated.
    fn journal_of(groups: &[&[bool]]) -> Codex {
        let groups: Vec<_> = groups
            .iter()
            .map(|flags| group_of(flags, flags.contains(&true)))
            .collect();
        Codex {
            groups,
            updated: true,
            pending: Vec::new(),
        }
    }

    /// Every group goes through ClearUpdated (0x006ED681): each entry of each group ends not Updated.
    #[test]
    fn mark_all_read_clears_every_entry_of_every_group() {
        let mut c = journal_of(&[&[true, false], &[false, true, true]]);
        c.handle_mark_all_codex_as_read_message();
        assert!(c.groups.iter().flat_map(|g| &g.entries).all(|e| !e.updated));
        assert!(c.get_unread_codex_entry_names().is_empty());
    }

    /// Each group's own Updated ends cleared, an empty group's too (ClearUpdated's 0x006EC99A for each group).
    #[test]
    fn mark_all_read_clears_every_group_empty_or_not() {
        let mut c = journal_of(&[&[true], &[]]);
        c.groups[1].updated = true;
        c.handle_mark_all_codex_as_read_message();
        assert!(c.groups.iter().all(|g| !g.updated));
    }

    /// The journal's Updated is written false directly (0x006ED6A1), with no groups too (0x006ED63D skips the loop).
    #[test]
    fn mark_all_read_clears_the_journal_with_or_without_groups() {
        let mut c = journal_of(&[&[true]]);
        c.handle_mark_all_codex_as_read_message();
        assert!(!c.updated);
        let mut empty = journal_of(&[]);
        empty.handle_mark_all_codex_as_read_message();
        assert!(!empty.updated);
    }

    /// Each group is refreshed from its entries (RefreshUpdated at 0x006ED703), its stale flag overwritten either way.
    #[test]
    fn refresh_codex_updated_refreshes_every_group() {
        let mut c = journal_of(&[&[true], &[false], &[]]);
        c.groups[0].updated = false;
        c.groups[1].updated = true;
        c.groups[2].updated = true;
        c.refresh_codex_updated();
        let flags: Vec<_> = c.groups.iter().map(|g| g.updated).collect();
        assert_eq!(flags, [true, false, false]);
    }

    /// The journal reads each group's Updated after its refresh (0x006ED72D after 0x006ED703), not the stale one.
    #[test]
    fn refresh_codex_updated_reads_the_groups_after_their_refresh() {
        let mut c = journal_of(&[&[false], &[true]]);
        c.groups[1].updated = false;
        c.updated = false;
        c.refresh_codex_updated();
        assert!(c.updated);

        let mut c = journal_of(&[&[false], &[false]]);
        c.groups[0].updated = true;
        c.refresh_codex_updated();
        assert!(!c.updated);
    }

    /// With no group Updated the journal's flag is cleared, even set before (0x006ED6CC starts false, 0x006ED753 stores it).
    #[test]
    fn refresh_codex_updated_clears_the_journal_when_no_group_is_updated() {
        let mut c = journal_of(&[&[false, false], &[]]);
        assert!(c.updated);
        c.refresh_codex_updated();
        assert!(!c.updated);
    }

    /// A journal of no groups skips the loop (0x006ED6E0) and ends not Updated.
    #[test]
    fn refresh_codex_updated_clears_a_journal_of_no_groups() {
        let mut c = journal_of(&[]);
        c.refresh_codex_updated();
        assert!(!c.updated);
    }

    /// The refresh writes no entry: each keeps its own Updated (the only store is the journal's, 0x006ED753).
    #[test]
    fn refresh_codex_updated_leaves_the_entries_flags_alone() {
        let mut c = journal_of(&[&[true, false], &[false, true]]);
        c.refresh_codex_updated();
        let flags: Vec<_> = c.groups.iter().flat_map(|g| &g.entries).map(|e| e.updated).collect();
        assert_eq!(flags, [true, false, false, true]);
    }

    /// Every entry's Updated, group by group.
    fn entry_flags(c: &Codex) -> Vec<Vec<bool>> {
        c.groups
            .iter()
            .map(|g| g.entries.iter().map(|e| e.updated).collect())
            .collect()
    }

    /// The entry read is no longer Updated (0x006EEAF1).
    #[test]
    fn mark_read_clears_the_entry() {
        let mut c = journal_of(&[&[true, true]]);
        c.handle_message_mark_codex_as_read_message("cod_1");
        assert!(!c.groups[0].entries[1].updated);
    }

    /// The loop leaves at the first group holding the resref (0x006EEAC4): the same resref in a later group stays Updated.
    #[test]
    fn mark_read_clears_only_the_first_group_holding_it() {
        // Both groups' first entry is cod_0.
        let mut c = journal_of(&[&[false, true], &[true]]);
        c.handle_message_mark_codex_as_read_message("cod_0");
        assert_eq!(entry_flags(&c), [vec![false, true], vec![true]]);
        assert!(c.groups[1].updated && c.updated);
    }

    /// Within a group FindEntry gives the first match (0x006EC827): a second entry of that resref stays Updated.
    #[test]
    fn mark_read_clears_only_the_first_entry_of_that_resref() {
        let mut c = journal_of(&[&[true, true]]);
        c.groups[0].entries[1].resref = "cod_0".to_owned();
        c.handle_message_mark_codex_as_read_message("cod_0");
        assert_eq!(entry_flags(&c), [vec![false, true]]);
        assert!(c.groups[0].updated);
    }

    /// The resref is matched exactly (0x004C0DE0): another case finds nothing.
    #[test]
    fn mark_read_matches_the_resref_exactly() {
        let mut c = journal_of(&[&[true]]);
        c.handle_message_mark_codex_as_read_message("COD_0");
        assert!(c.groups[0].entries[0].updated && c.groups[0].updated && c.updated);
    }

    /// No other entry is written (0x006EEAF1 the only entry store).
    #[test]
    fn mark_read_leaves_every_other_entry() {
        let mut c = journal_of(&[&[true, false, true], &[false, true]]);
        c.handle_message_mark_codex_as_read_message("cod_2");
        assert_eq!(entry_flags(&c), [vec![true, false, false], vec![false, true]]);
    }

    /// The refresh after the clear (0x006EEB00): a group whose only Updated entry was read stops being Updated, one with another
    /// stays, and the journal follows its groups.
    #[test]
    fn mark_read_refreshes_the_groups_and_the_journal() {
        let mut c = journal_of(&[&[true, true], &[false]]);
        c.handle_message_mark_codex_as_read_message("cod_0");
        assert!(c.groups[0].updated && c.updated);
        c.handle_message_mark_codex_as_read_message("cod_1");
        assert!(!c.groups[0].updated && !c.updated);
    }

    /// Not found, nothing is cleared but the refresh still runs (0x006EEAD7; 0x006EEAFE with no groups): stale flags are
    /// recomputed.
    #[test]
    fn mark_read_of_a_missing_entry_still_refreshes() {
        let mut c = journal_of(&[&[true], &[false]]);
        c.groups[0].updated = false;
        c.groups[1].updated = true;
        c.updated = false;
        c.handle_message_mark_codex_as_read_message("cod_9");
        assert_eq!(entry_flags(&c), [vec![true], vec![false]]);
        assert!(c.groups[0].updated && !c.groups[1].updated && c.updated);

        let mut empty = journal_of(&[]);
        empty.handle_message_mark_codex_as_read_message("cod_0");
        assert!(!empty.updated);
    }
}
