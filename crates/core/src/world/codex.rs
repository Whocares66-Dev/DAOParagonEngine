//! The journal's codex: sections (`CodexGroup`, one for each codex type of `plottypes`) of articles (`CodexEntry`, one
//! for each codex plot), each article locked until a flag of its plot gives it text, and unread (Updated) until the
//! player opens it.
//!
//! What happens, in order: the journal is made with its sections ([`Codex::from_plot_types`]); the plots' load gives
//! each codex plot its locked article and sorts the codex, numbering the articles from 1 across the sections
//! (saves.rs); a flag set TRUE with text unlocks its article and marks it unread, telling the module with event 100 and
//! raising an alert unless the plot is a tutorial ([`update_codex_entry`], from told.rs); a load unlocks the
//! articles from the flags alone, unread where the save says; the player's reading clears the marks.
//!
//! It stands for `Journal::Journal` 0x006F6350 (the sections), `Journal::AddCodexEntry` 0x006F4150,
//! `Journal::UpdateCodexEntry` 0x006F42D0, `Journal::SortCodexEntries` 0x006F5750, `Journal::RefreshCodexUpdated`
//! 0x006ED6C0, `Journal::GetUnreadCodexEntryNames` 0x006F1EE0, `CodexGroup::FindEntry` 0x006EC7D0,
//! `CodexGroup::RefreshUpdated` 0x006EC880, `CodexGroup::ClearUpdated` 0x006EC900, `CodexEntry::CodexEntry` 0x006F2810
//! and `CodexEntry::SetDescription` 0x006F2C50. The alerts (`Notifications::AddCodexAlert` 0x00629D00, dropped in the
//! loading mode; `AddUberCodexAlert` 0x006290E0) are the interface's: an update tells them to the host
//! ([`crate::world::World::tell`]).

mod entry;
mod update;

pub use entry::{CodexEntry, CodexGroup};
pub use update::{CODEX_UPDATED_EVENT, CodexAlert, CodexUpdate, update_codex_entry};

/// The plot types table (`GdaStore::FindTable(0x6C)` at 0x006F69EF) whose rows the journal's constructor makes codex
/// groups of.
pub const CODEX_GROUP_TABLE: i32 = 0x6C;

/// The plot types column (hash 0xEB84EE4D, `PUSH` at 0x006F6A30) whose non-zero cell makes a row a codex group (`CMP
/// dword ptr [ESP + 0x1c], 0x0` at 0x006F6A54): the one `Plots::IsCodexType` reads by a row's ID (`PUSH` at
/// 0x0075BCD8), IsCodex.
pub const CODEX_GROUP_SET_COLUMN: u32 = 0xEB84_EE4D;

/// The plot types column (hash 0xA4227C06, `PUSH` at 0x006F6A46; its name unread) holding a codex group's name's string
/// id (the LocString made of it at 0x006F6A80).
pub const CODEX_GROUP_NAME_COLUMN: u32 = 0xA422_7C06;

/// The journal's codex.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Codex {
    pub groups: Vec<CodexGroup>,
    /// The journal's own Updated (+0xAC): some group is.
    pub updated: bool,
}

impl Codex {
    /// `Journal::AddCodexEntry` (0x006F4150): a new locked entry appended to the first group of that id; nothing for a
    /// group that isn't there. An entry of the same resref already in the group is not looked for.
    pub fn add_codex_entry(&mut self, group: i32, resref: &str, name: u32) {
        if let Some(g) = self.groups.iter_mut().find(|g| g.id == group) {
            g.entries.push(CodexEntry::new(resref, name));
        }
    }

    /// `Journal::UpdateCodexEntry` (0x006F42D0), the codex's part: the first group holding the resref has the
    /// description set at `flag`, and with `updated` the group's and the journal's Updated are raised. With `notify`
    /// the alert is chosen as the exe does: an entry that was open gets [`CodexAlert::Entry`]; one that was locked gets
    /// the banner if `uber`, else the plain alert. (The exe also sends a telemetry notice for `cod_aow_spellcombo`
    /// entries; that is the online plumbing, not kept.) Gating on the party existing is the host's. None if no group
    /// holds the entry.
    pub fn update_entry(
        &mut self,
        resref: &str,
        flag: usize,
        text: u32,
        updated: bool,
        notify: bool,
        uber: bool,
    ) -> Option<CodexUpdate> {
        let (was_locked, name) = self.set_entry_description(resref, flag, text, updated)?;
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

    fn set_entry_description(&mut self, resref: &str, flag: usize, text: u32, updated: bool) -> Option<(bool, u32)> {
        let (group, at) = self.groups.iter_mut().find_map(|group| {
            let at = group.find_entry(resref)?;
            Some((group, at))
        })?;
        let entry = &mut group.entries[at];
        let was_locked = entry.locked;
        entry.set_description(flag, text, updated);
        if updated {
            group.updated = true;
            self.updated = true;
        }
        Some((was_locked, entry.name))
    }

    /// `Journal::SortCodexEntries` (0x006F5750): each group's entries sorted by resref (the wide strings' code units,
    /// the shorter first on a common start: `CodexEntryNameLess`, `_Insertion_sort` 0x006EE640), numbered from 1 across
    /// the groups in order; a group with no entries is removed, and takes no number.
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

    /// `Journal::Journal` (0x006F6350), the codex's part: one empty group (`CodexGroup::CodexGroup` 0x006F2D20, not
    /// Updated) for each row of the plot types table, by its index (0x006F6A26 to 0x006F6AD2), whose two cell reads
    /// (the table's slot +0x48) both answer true (`AND BL, AL` at 0x006F6A50) and whose [`CODEX_GROUP_SET_COLUMN`] cell
    /// is not 0 (0x006F6A54); the group's name is the string id in its [`CODEX_GROUP_NAME_COLUMN`] cell (0x006F6A77)
    /// and its id the row's index (`PUSH EBP` at 0x006F6A8A). `rows`: each row's two cells in index order, `None` where
    /// a read fails. The journal's Updated starts false (0x006F648A). The constructor's other lists start empty and the
    /// conversations' cap is 25 (`JOURNAL_CONVERSATIONS`, `Journal::default`).
    ///
    /// Left: no table (`JZ` at 0x006F69FA) is no groups, which an empty `rows` gives. The attributes' binding to their
    /// names, the class's registration and its message handlers, and the token "Journal" are the SmartData plumbing.
    pub fn journal(rows: impl IntoIterator<Item = (Option<i32>, Option<u32>)>) -> Self {
        Self {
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
        }
    }

    /// The journal's codex sections from the plot types table as the host's data has it ([`Codex::journal`] over each
    /// row, by index, its two cells read through the column hashes); no sections without data.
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

    /// Empty groups of the ids given, unnamed, as [`Codex::journal`] makes them: a codex for a test of the rules after
    /// it.
    #[cfg(test)]
    pub(crate) fn with_groups(ids: impl IntoIterator<Item = i32>) -> Self {
        Self {
            groups: ids
                .into_iter()
                .map(|id| CodexGroup {
                    id,
                    ..Default::default()
                })
                .collect(),
            updated: false,
        }
    }

    /// `PlotManager::Load` (0x0075E300) for one plot of a codex type (`Plots::IsCodexType`), after `add_entry` made its
    /// entry (`PlotManager::LoadPlotResources` 0x0075DB80: group = the plot's entry type, resref = its field 3, name =
    /// its PlotName): every stored flag 0 to 127 of the plot (`stored`, with its journal text) is replayed through
    /// `UpdateCodexEntry` with notify and banner off and `updated` whether the entry's resref is in the save's unread
    /// list (PLMR 0x4089, exact). So after a load the unlocked entries are those with a flag set, and exactly the
    /// listed ones are Updated.
    pub fn load_plot(&mut self, resref: &str, stored: impl IntoIterator<Item = (usize, u32)>, saved_unread: &[String]) {
        let updated = saved_unread.iter().any(|n| n == resref);
        for (flag, text) in stored {
            self.set_entry_description(resref, flag, text, updated);
        }
    }

    /// `Journal::HandleMessage_MarkCodexAsReadMessage` (0x006EEA50): the first group holding the entry (exact resref)
    /// clears its Updated; then, found or not, the journal and its groups refresh (`RefreshCodexUpdated`).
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

    /// `Journal::HandleMessage_MarkAllCodexAsReadMessage` (0x006ED620): every group cleared (`ClearUpdated`), and the
    /// journal's own Updated set false directly, with no refresh.
    pub fn handle_mark_all_codex_as_read_message(&mut self) {
        self.groups.iter_mut().for_each(CodexGroup::clear_updated);
        self.updated = false;
    }

    /// `Journal::GetUnreadCodexEntryNames` (0x006F1EE0): the resrefs of the Updated entries, group by group, entry by
    /// entry. The plot manager's save writes this list (PLMR, 0x0075CE00).
    pub fn get_unread_codex_entry_names(&self) -> Vec<String> {
        self.groups
            .iter()
            .flat_map(|g| g.entries.iter())
            .filter(|e| e.updated)
            .map(|e| e.resref.clone())
            .collect()
    }
}

#[cfg(test)]
mod tests;
