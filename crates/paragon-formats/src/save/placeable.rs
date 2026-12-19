//! A placeable as a save keeps it (`PLC1`, an area's 16010).
//!
//! The area's list (0x00683380) makes the placeable from its template (`.utp`, 0x0074EFE0) and
//! `CCPlaceable::LoadFromStruct` (0x0074FE30, after `CCObject::LoadFromStruct` 0x00698ED0) lays the save over it: the
//! state (16100) stored first and applied after the template's post-load, max health before health, the items through
//! the container (`ListItemLocation::LoadItemList` 0x007CA990, MaxItems with the current limit its default). A field
//! that is none keeps the template's value. RoomID1 and RoomID2 are not saved: the engine takes them from the .are's
//! PlaceableList by matching X and Y.

use super::Source;
use super::effect::{SavedCommand, SavedEffect, SavedSubaction, action_queue, commands, effects};
use super::fields;
use super::item::{SavedItem, items};
use super::labels as l;
use super::variables::{self, Var};
use crate::gff4::Struct;

/// A placeable (`PLC1`).
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SavedPlaceable {
    /// SavegameIsPlotGiver (16455).
    pub plot_giver: Option<bool>,
    pub id: Option<u32>,
    pub template: Option<String>,
    pub tag: Option<String>,
    pub position: Option<[f32; 3]>,
    pub orientation: Option<[f32; 4]>,
    /// The placeable's state (16100), a row of its state controller (PLC_STATE_*).
    pub state: Option<i32>,
    pub useable: Option<bool>,
    pub active: Option<bool>,
    pub immortal: Option<bool>,
    pub plot: Option<bool>,
    /// SavegameObjectHealth (16251) and MaxHealth (16252), whole numbers in the file.
    pub health: Option<i32>,
    pub max_health: Option<i32>,
    pub event_script: Option<String>,
    /// Its items (16223); empty where it has none.
    pub items: Vec<SavedItem>,
    /// MaxItems (16226): set as read, 0 and below included (0x007CA9C6).
    pub max_items: Option<i32>,
    pub treasure_group: Option<i32>,
    pub rank: Option<i32>,
    pub team: Option<i32>,
    pub pick_lock: Option<i32>,
    pub trap_detected: Option<bool>,
    /// SavegameObjectDCDetectCheck (16260) and DCDisarmCheck (16261): the trap's difficulties.
    pub detect_check: Option<i32>,
    pub disarm_check: Option<i32>,
    /// The name's string reference (16255), as the file has it.
    pub name_strref: Option<u32>,
    /// The name's inline TLK text (16255), when non-empty.
    pub name_text: Option<String>,
    /// SavegamePlaceableIsBodybag (16601).
    pub body_bag: Option<bool>,
    /// SavegamePlaceableLootableObject (16602): a body bag's creature.
    pub lootable_object: Option<u32>,
    /// SavegameObjectLootableCreatureAppearanceType (16257): the appearance a body bag keeps of its creature.
    pub lootable_appearance: Option<u16>,
    /// SavegameObjectInteractionRadius (16262): how near a user comes to use it.
    pub interaction_radius: Option<f32>,
    pub effects: Vec<SavedEffect>,
    pub vars: Vec<Var>,
    pub commands: Vec<SavedCommand>,
    pub current_command: Option<SavedCommand>,
    pub current_subactions: Option<Vec<SavedSubaction>>,
    /// The struct it was read from, for a caller that reads the fields a load takes by their labels.
    #[cfg_attr(feature = "serde", serde(skip))]
    pub source: Source,
}

impl SavedPlaceable {
    pub(super) fn read(s: &Struct<'_>) -> Self {
        let (current_command, current_subactions) = action_queue(s);
        Self {
            plot_giver: fields::flag(s, l::IS_PLOT_GIVER),
            id: fields::dword(s, l::OBJECT_ID),
            template: fields::text(s, l::TEMPLATE_RES_REF),
            tag: fields::text(s, l::OBJECT_TAG),
            position: fields::vec3(s, l::POSITION),
            orientation: fields::quat(s, l::ORIENTATION),
            state: fields::word(s, l::AREA_PLACEABLE_STATE).map(i32::from),
            useable: fields::flag(s, l::AREA_PLACEABLE_USEABLE),
            active: fields::flag(s, l::OBJECT_ACTIVE),
            immortal: fields::flag(s, l::OBJECT_IMMORTAL),
            plot: fields::flag(s, l::OBJECT_PLOT),
            health: fields::int(s, l::OBJECT_HEALTH),
            max_health: fields::int(s, l::OBJECT_MAX_HEALTH),
            event_script: fields::text(s, l::OBJECT_EVENT_SCRIPT),
            items: items(s, l::ITEMS),
            max_items: fields::int(s, l::MAX_ITEMS),
            treasure_group: fields::int(s, l::OBJECT_TREASURE_GROUP),
            rank: fields::int(s, l::OBJECT_RANK),
            team: fields::int(s, l::TEAM_ID),
            pick_lock: fields::int(s, l::OBJECT_PICK_LOCK),
            trap_detected: fields::flag(s, l::OBJECT_TRAP_DETECTED),
            detect_check: fields::int(s, l::OBJECT_DC_DETECT_CHECK),
            disarm_check: fields::int(s, l::OBJECT_DC_DISARM_CHECK),
            name_strref: s.tlk(l::OBJECT_NAME).map(|t| t.strref),
            name_text: s.tlk_text(l::OBJECT_NAME).filter(|t| !t.is_empty()),
            body_bag: fields::flag(s, l::IS_BODYBAG),
            lootable_object: fields::dword(s, l::LOOTABLE_OBJECT_ID),
            lootable_appearance: fields::word(s, l::OBJECT_LOOTABLE_CREATURE_APPEARANCE_TYPE),
            interaction_radius: fields::float(s, l::OBJECT_INTERACTION_RADIUS),
            effects: effects(s),
            vars: variables::read(s),
            commands: commands(s),
            current_command,
            current_subactions,
            source: Source::of(s),
        }
    }
}
