//! A party member's tactics as a save keeps them: the creature's `PTT1` struct and each row's `PTE1`
//! (`PartyTactics::DefineSaveStructs` 0x007AF850, `PartyTacticEntry::DefineSaveStruct` 0x007AF190), field for field in
//! the save's own widths. The object writes one ([`super::party_tactics::PartyTactics::record`], `Save` 0x007ADF40) and
//! reads one back ([`super::party_tactics::PartyTactics::load`], `Load` 0x007AFBF0); the host turns it into the file's
//! struct.

/// A row as saved (`PTE1`, `PartyTacticEntry::WriteToSave` 0x007AD880). The item id, name and icon are not saved.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TacticRowRecord {
    /// 0x41B9.
    pub enabled: bool,
    /// 0x41BA, a byte.
    pub target: u8,
    /// 0x41BB, 16 bits.
    pub condition: u16,
    /// 0x41BC.
    pub command: i32,
    /// 0x41BD.
    pub command_param: i32,
    /// 0x41C5, 0x41C6.
    pub item_tag: String,
    pub item_resref: String,
    /// 0x41B2, 0x41B3: the follower words as stored ([`super::row::NamedFollower::word`]).
    pub target_follower: u32,
    pub condition_follower: u32,
}

/// A creature's tactics as saved (`PTT1`, the creature's field 0x41B6).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TacticsRecord {
    /// 0x41B7: the party AI switch.
    pub party_ai: bool,
    /// 0x41C0: the rows edited since the preset.
    pub edited: bool,
    /// 0x41C1, 0x41C2: the preset's kind and place, a byte each.
    pub preset_kind: u8,
    pub preset_index: u8,
    /// 0x41C3: the preset ids, a byte each.
    pub preset_ids: Vec<u8>,
    /// 0x41C4: the custom slots.
    pub custom_slots: Vec<Vec<TacticRowRecord>>,
    /// 0x41B8: the rows.
    pub rows: Vec<TacticRowRecord>,
}
