/// A codex entry (0x100 bytes in the exe).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodexEntry {
    /// The key (+0x58); `CodexGroup::FindEntry` compares it exactly.
    pub resref: String,
    /// Its name's string id (the TlkString at +0x84).
    pub name: u32,
    /// Its place in the whole sorted codex, from 1 (`Index`, set by [`super::Codex::sort_codex_entries`]); 0 before a sort.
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
        Self {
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
#[derive(Clone, Debug, Default, PartialEq, Eq)]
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
