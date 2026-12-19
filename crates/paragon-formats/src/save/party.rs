//! The party (`PRTY`, the top struct's 16003) and the player (`PLYR`, 16002) with the hero (`CRP1`, its 16208).
//!
//! The player: `CCPlayer::LoadFromSavegame` (0x0069DBB0) reads the map's zoom (16295) and, only where the zoom is
//! present, its legend (16296); the time played (16298), 0 where absent or unset (CCPlayer.cpp:442); and the hero.
//!
//! The party: `CCParty::Load` (0x00637D50, CCPartyLoad.cpp) over a party made fresh for the load, so a field the save
//! lacks is the new party's: the pool (a creature whose id the world has already is skipped by the engine), the leader
//! (applied only where that creature exists), the selected character (applied after the party is placed; -1 where
//! absent), the plot manager, the inventory (0x00740790: MaxItems, backpack, plot items, money, recipes), the seen
//! lines, the four flags (each only where present, the byte 1 alone true; the run flag only where not unset), the quick
//! bar's expansion (where present and not unset), the picker's status (2 where absent), the backpack's sort (where not
//! unset), the approvals (each description where present and not unset, its string reference and the text of its own
//! together), the stored items, the new items.

use super::creature::SavedCreature;
use super::fields;
use super::item::{SavedItem, items_if_present};
use super::journal::{self, SavedPlot};
use super::labels as l;
use crate::gff4::Struct;
use crate::plot::LocalisedString;

/// The picker's status of a save that has none: PP_GUI_STATUS_USE, the load's default (CCPartyLoad.cpp, 0x3f92).
const DEFAULT_PICKER_GUI_STATUS: i32 = 2;
/// The byte a party flag is true for (`CCParty::Load` 0x00637D50: `cmp al,1; sete`).
const FLAG_TRUE: u8 = 1;

/// An item the party took from a member or from its backpack (`StoreFollowerInventory`, `StorePartyInventory`) and
/// where it goes back (`PTIT` of 16288: item 16284, owner 16285, slot 16286, weapon set 16287).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SavedStoredItem {
    pub item: u32,
    pub owner: u32,
    pub slot: u32,
    pub weapon_set: u32,
}

/// The party (`PRTY`).
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SavedParty {
    /// Its ObjectID, which `CreateParty` makes the party with (0 where absent, `UpdateGameLoad` 0x006C76F0).
    pub id: u32,
    /// The members of the pool other than the hero (`CRL1`, 16204), in the order they joined.
    pub pool: Vec<SavedCreature>,
    /// The one backpack (16210), the plot items (16211) and the purse (16212, copper).
    pub backpack: Option<Vec<SavedItem>>,
    pub plot_items: Option<Vec<SavedItem>>,
    pub money: Option<i32>,
    /// MaxItems (16226) of the backpack.
    pub max_items: Option<i32>,
    /// The crafting recipes known (16227).
    pub recipes: Option<Vec<i32>>,
    /// The selected character (16270); -1 where absent.
    pub selected: u32,
    /// The leader (16278); none keeps the new party's.
    pub leader: Option<u32>,
    /// Each approval record's follower and level (16275: 16276, 16277).
    pub approval: Vec<(i32, i32)>,
    /// Each approval record's description (16297), a string reference, by follower; a record without one, or with one
    /// unset, is absent.
    pub approval_desc: Vec<(i32, u32)>,
    /// Each approval record's description's own text, by follower: what the field carries beside its string reference
    /// (`CCParty::Load` 0x00637D50 reads the `LocString` whole, CCParty.cpp:3014, and `CCParty::WriteToSave`
    /// 0x006343A0 writes it back so, CCParty.cpp:1988). A record whose description has no text of its own is absent.
    pub approval_desc_text: Vec<(i32, String)>,
    /// The party picker's status (16274: 0 no use, 1 read only, 2 use).
    pub picker_gui_status: i32,
    /// HoldPositions (16293), RunInDriveMode (16294), QuickbarLocked (16292) and AutoLevelDefault (16291): the byte 1
    /// alone is true; none where the save lacks the field (RunInDriveMode also where unset).
    pub hold_positions: Option<bool>,
    pub run_in_drive_mode: Option<bool>,
    pub quickbar_locked: Option<bool>,
    pub auto_level_default: Option<bool>,
    /// The backpack's sort (16299: 0 by type, 1 by name, 2 newest first); none where absent or unset.
    pub backpack_sort: Option<i32>,
    /// The quick bar's expansion (16310): the pixels its handle is dragged past the 14 slots; none where absent or
    /// unset.
    pub quickbar_expand: Option<f32>,
    /// The stored items (16288), by item id.
    pub stored_items: Vec<SavedStoredItem>,
    /// The ids of the items newly acquired (16290).
    pub new_items: Vec<u32>,
    /// The plot manager's plots (16400's 16401).
    pub plots: Vec<SavedPlot>,
    /// The conversation lines seen (16503), none where the save has not the list.
    pub seen_lines: Option<Vec<u32>>,
    /// The journal's unread codex entries (16400's 16521).
    pub unread_codex: Vec<String>,
}

impl SavedParty {
    pub(super) fn read(s: &Struct<'_>) -> Self {
        let party_flag = |label| fields::byte(s, label).map(|b| b == FLAG_TRUE);
        let mut approval = Vec::new();
        let mut approval_desc = Vec::new();
        let mut approval_desc_text = Vec::new();
        for entry in s.structs_iter(l::PARTY_APPROVAL_LIST) {
            let id = fields::int(&entry, l::PARTY_APPROVAL_ID).unwrap_or(0);
            approval.push((id, fields::int(&entry, l::PARTY_APPROVAL_LEVEL).unwrap_or(0)));
            if let Some(desc) = fields::unset_aware(&entry, l::PARTY_APPROVAL_DESC, LocalisedString::of) {
                approval_desc.push((id, desc.strref));
                if !desc.text.is_empty() {
                    approval_desc_text.push((id, desc.text));
                }
            }
        }
        let (plots, unread_codex) = s.child(l::PLOT_MANAGER).map_or_default(|m| journal::plot_manager(&m));
        Self {
            id: fields::dword(s, l::OBJECT_ID).unwrap_or(0),
            pool: s.map_structs(l::PARTY_POOL_MEMBERS, SavedCreature::read),
            backpack: items_if_present(s, l::BACKPACK),
            plot_items: items_if_present(s, l::PLOT_ITEMS),
            money: fields::int(s, l::MONEY),
            max_items: fields::int(s, l::MAX_ITEMS),
            recipes: s
                .has(l::CRAFTING_RECIPE_LIST)
                .then(|| fields::ints(s, l::CRAFTING_RECIPE_LIST)),
            selected: fields::dword(s, l::SELECTED_CHARACTER).unwrap_or(super::NO_OBJECT),
            leader: fields::dword(s, l::PARTY_LEADER),
            approval,
            approval_desc,
            approval_desc_text,
            picker_gui_status: fields::int(s, l::PARTY_PICKER_GUI_STATUS).unwrap_or(DEFAULT_PICKER_GUI_STATUS),
            hold_positions: party_flag(l::PARTY_HOLD_POSITIONS),
            run_in_drive_mode: fields::unset_aware(s, l::PARTY_RUN_IN_DRIVE_MODE, fields::byte).map(|b| b == FLAG_TRUE),
            quickbar_locked: party_flag(l::PARTY_QUICKBAR_LOCKED),
            auto_level_default: party_flag(l::PARTY_AUTO_LEVEL_DEFAULT),
            backpack_sort: fields::unset_aware(s, l::PARTY_BACKPACK_SORT, fields::byte).map(i32::from),
            quickbar_expand: fields::unset_aware(s, l::QBAR_EXPANSION_VALUE, fields::float),
            stored_items: s.map_structs(l::PARTY_ITEM_STORAGE_LIST, |i| SavedStoredItem {
                item: fields::dword(i, l::PARTY_ITEM_STORAGE_ITEM).unwrap_or(0),
                owner: fields::dword(i, l::PARTY_ITEM_STORAGE_OWNER).unwrap_or(0),
                slot: fields::dword(i, l::PARTY_ITEM_STORAGE_SLOT).unwrap_or(0),
                weapon_set: fields::dword(i, l::PARTY_ITEM_STORAGE_WEAPONSET).unwrap_or(0),
            }),
            new_items: s.map_structs(l::PARTY_NEW_ITEM_LIST, |n| {
                fields::dword(n, l::PARTY_NEW_ITEM_ID).unwrap_or(0)
            }),
            plots,
            seen_lines: s.has(l::PARTY_SEEN_LINES).then(|| s.numbers(l::PARTY_SEEN_LINES)),
            unread_codex,
        }
    }
}

/// The player's own fields (`PLYR`) and the hero.
#[derive(Default)]
pub(super) struct Player {
    pub hero: Option<SavedCreature>,
    pub map_zoom: Option<f32>,
    pub map_legend: Option<bool>,
    pub seconds_played: i32,
}

pub(super) fn player(s: &Struct<'_>) -> Player {
    let map_zoom = fields::float(s, l::PLAYER_MAP_ZOOM);
    Player {
        hero: s.child(l::PLAYER_CHAR_CHAR).map(|h| SavedCreature::read(&h)),
        map_zoom,
        map_legend: map_zoom.and(fields::flag(s, l::PLAYER_MAP_LEGEND)),
        seconds_played: fields::unset_aware(s, l::PLAYER_TIME_PLAYED, fields::int).unwrap_or(0),
    }
}
