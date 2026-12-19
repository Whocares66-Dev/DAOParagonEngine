//! An area the save keeps (`ARE1`, the top struct's 16001) and the lists of objects left in it.
//!
//! `CSAreaList::FindArea` (0x006FA910) finds an area's struct by its tag whatever its case; `CCArea::Load` (0x0068B1B0)
//! reads its ObjectID with 0 the default (0x0068B347) and takes no struct for -1, so the area is built from its .are
//! alone ([`SavedArea::used`]); else `CCArea::ReadFromSave` (0x006882C0) takes every list whole from the struct, in the
//! order waypoints, placeables (0x00683380), triggers (0x00687AC0), creatures (0x00683820, filtered by 16020), sounds
//! (0x0067DA40), stores (0x0067AC00), areas of effect (0x0067E0D0), effects; the rooms viewed go into the area's seen
//! list and the explored map (16016) is taken only where its size is the grid's (0x007C9620).
//!
//! The objects of the lists with no template (sound objects, areas of effect) are made from the struct alone; a sound
//! object's value the struct lacks is 0 (DAOLib `Sound`), as is a waypoint's map note's.

use super::creature::SavedCreature;
use super::effect::{SavedEffect, effects};
use super::fields;
use super::item::{SavedItem, items};
use super::labels as l;
use super::placeable::SavedPlaceable;
use super::trigger::SavedTrigger;
use super::variables::{self, Var};
use crate::gff4::Struct;
use crate::plot::LocalisedString;

/// A sound object (`SND1`, `CCSoundObject`), as `CCSoundObject` 0x007C2BE0 makes it from the struct alone: the three
/// position floats override the object's Position, the sound's tag its object tag.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SavedSound {
    /// -1 where the struct has none.
    pub id: u32,
    /// SoundTag (16900); "" where the struct has none.
    pub tag: String,
    /// SoundName (16902), the FMOD event's path.
    pub event: String,
    /// 16903 to 16905.
    pub position: [f32; 3],
    /// 16906 to 16909, x, y, z, w; each 0 where the struct has none.
    pub orientation: [f32; 4],
    pub active: bool,
    /// Decibels.
    pub volume: f32,
    pub pitch: f32,
    pub fade_in_ms: i32,
    pub fade_out_ms: i32,
    pub max_distance_mult: f32,
    pub cone_inside: f32,
    pub cone_outside: f32,
    pub cone_volume: f32,
    pub priority: i32,
    pub occludable: bool,
}

impl SavedSound {
    pub(super) fn read(s: &Struct<'_>) -> Self {
        let f = |label| fields::float(s, label).unwrap_or(0.0);
        let int = |label| fields::int(s, label).unwrap_or(0);
        Self {
            id: fields::dword(s, l::OBJECT_ID).unwrap_or(super::NO_OBJECT),
            // 0x007C2BE0 sets the tag from the sound's own field whatever it holds, "" where it is none.
            tag: fields::text(s, l::SOUND_TAG).unwrap_or_default(),
            event: fields::text(s, l::SOUND_NAME).unwrap_or_default(),
            position: [f(l::SOUND_X_POSITION), f(l::SOUND_Y_POSITION), f(l::SOUND_Z_POSITION)],
            orientation: [
                f(l::SOUND_X_ORIENTATION),
                f(l::SOUND_Y_ORIENTATION),
                f(l::SOUND_Z_ORIENTATION),
                f(l::SOUND_W_ORIENTATION),
            ],
            active: int(l::SOUND_ACTIVE) != 0,
            volume: f(l::SOUND_VOLUME),
            pitch: f(l::SOUND_PITCH),
            fade_in_ms: int(l::SOUND_FADE_IN),
            fade_out_ms: int(l::SOUND_FADE_OUT),
            max_distance_mult: f(l::SOUND_MAX_DISTANCE_MULT),
            cone_inside: f(l::SOUND_CONE_INSIDE),
            cone_outside: f(l::SOUND_CONE_OUTSIDE),
            cone_volume: f(l::SOUND_CONE_VOLUME),
            priority: int(l::SOUND_PRIORITY),
            occludable: int(l::SOUND_OCCLUDABLE) != 0,
        }
    }
}

/// An area of effect (`AOE1`, `CCAreaOfEffectObject`), as `0x007E5060` reads it after the object's own fields; no
/// template, so a field that is none keeps the new object's value.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SavedAoe {
    pub id: Option<u32>,
    pub position: Option<[f32; 3]>,
    pub orientation: Option<[f32; 4]>,
    pub event_script: Option<String>,
    /// Its tag, its row's Label, which its load sets again.
    pub tag: Option<String>,
    /// SavegameAOEID (16603): its row.
    pub row: Option<i32>,
    pub shape: Option<u8>,
    pub radius: Option<f32>,
    pub width: Option<f32>,
    pub length: Option<f32>,
    pub creator: Option<u32>,
    /// Its duration left in ms (16609).
    pub duration_ms: Option<u32>,
    pub duration_type: Option<i32>,
    pub linked: Option<bool>,
    pub ability: Option<i32>,
    /// SavegameAOEFlags (16751); where none the load takes the AbilityID it has just read (its default is the member
    /// the ability went into, 0x007E5060): [`SavedAoe::flags_loaded`].
    pub flags: Option<i32>,
    pub stationary: Option<bool>,
}

impl SavedAoe {
    /// The flags the load ends with: the saved ones, else the ability's id.
    pub fn flags_loaded(&self) -> Option<i32> {
        self.flags.or(self.ability)
    }

    fn read(s: &Struct<'_>) -> Self {
        Self {
            id: fields::dword(s, l::OBJECT_ID),
            position: fields::vec3(s, l::POSITION),
            orientation: fields::quat(s, l::ORIENTATION),
            event_script: fields::text(s, l::OBJECT_EVENT_SCRIPT),
            tag: fields::text(s, l::OBJECT_TAG),
            row: fields::int(s, l::AOEID),
            shape: fields::byte(s, l::AOE_SHAPE),
            radius: fields::float(s, l::AOE_RADIUS),
            width: fields::float(s, l::AOE_WIDTH),
            length: fields::float(s, l::AOE_LENGTH),
            creator: fields::dword(s, l::AOE_CREATOR),
            duration_ms: fields::dword(s, l::AOE_DURATION),
            duration_type: fields::byte(s, l::AOE_DURATION_TYPE).map(i32::from),
            linked: fields::flag(s, l::AOE_LINKED),
            ability: fields::int(s, l::AOE_ABILITY_ID),
            flags: fields::int(s, l::AOE_FLAGS),
            stationary: fields::flag(s, l::AOE_STATIONARY),
        }
    }
}

/// A waypoint's map note, as `CCWayPoint`'s load (CCWayPoint.cpp:220) reads it where SavegameWaypointMapNote (16710)
/// is not 0: each value the struct lacks is 0, the loader's own default.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SavedMapNote {
    /// 16711.
    pub enabled: bool,
    /// A row of waypointtypes (16713), whose icon is the pin's picture.
    pub kind: u32,
    /// The note's text as a string reference (16714), where present and not unset.
    pub text: Option<u32>,
    /// The note's own text, "" for none: the one 16714 carries beside its string reference where that field is present
    /// and not unset (`GetTlkString` reads the `LocString` whole), else the plain string (16712), which the loader
    /// makes the note's own text (`CCWayPoint::SetMapNoteText` 0x007C3950). A save writes it back inside 16714. An own
    /// text that is empty is not kept apart from none.
    pub text_string: String,
}

/// A waypoint (`WPT1`, an area's 16015), read by 0x007C4520.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SavedWaypoint {
    pub id: Option<u32>,
    pub tag: Option<String>,
    pub position: Option<[f32; 3]>,
    pub orientation: Option<[f32; 4]>,
    pub active: Option<bool>,
    /// Its map note; none where 16710 is absent or 0, and then nothing after it is read.
    pub map_note: Option<SavedMapNote>,
}

impl SavedWaypoint {
    fn read(s: &Struct<'_>) -> Self {
        let map_note = (fields::byte(s, l::WAYPOINT_MAP_NOTE).unwrap_or(0) != 0).then(|| {
            // `CCWayPoint::Load` (0x007C4520): 16714's `LocString` whole where the field is present and not unset, its
            // string reference and its own text; else 16712's string as the note's own text.
            let (text, text_string) = match fields::unset_aware(s, l::WAYPOINT_MAP_NOTE_LOC_TEXT, LocalisedString::of) {
                Some(note) => (Some(note.strref), note.text),
                None => (None, fields::text(s, l::WAYPOINT_MAP_NOTE_TEXT).unwrap_or_default()),
            };
            SavedMapNote {
                enabled: fields::flag(s, l::WAYPOINT_MAP_NOTE_ENABLED).unwrap_or(false),
                kind: fields::dword(s, l::WAYPOINT_MAP_NOTE_TYPE).unwrap_or(0),
                text,
                text_string,
            }
        });
        Self {
            id: fields::dword(s, l::OBJECT_ID),
            tag: fields::text(s, l::OBJECT_TAG),
            position: fields::vec3(s, l::POSITION),
            orientation: fields::quat(s, l::ORIENTATION),
            active: fields::flag(s, l::OBJECT_ACTIVE),
            map_note,
        }
    }
}

/// A store (`STO1`, an area's 16017), read by 0x007EC0B0 over its template: the ObjectID is ignored (a store gets a
/// new id at each load), the buy lists are appended to the template's, the items are its stock as left.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SavedStore {
    pub id: Option<u32>,
    pub template: Option<String>,
    pub tag: Option<String>,
    pub position: Option<[f32; 3]>,
    pub event_script: Option<String>,
    /// SavegameStoreMarkUp (16151) and MarkDown (16150), percent.
    pub markup: Option<i32>,
    pub markdown: Option<i32>,
    /// StoreGold (16152), copper; -1 infinite.
    pub gold: Option<i32>,
    /// MaxBuyPrice (16153); -1 no limit.
    pub max_buy_price: Option<i32>,
    /// WillNotBuy (16154) and WillOnlyBuy (16155): base item rows.
    pub will_not_buy: Vec<u32>,
    pub will_only_buy: Vec<u32>,
    /// SavegameStoreItemList (16156).
    pub items: Vec<SavedItem>,
    pub max_items: Option<i32>,
}

impl SavedStore {
    fn read(s: &Struct<'_>) -> Self {
        Self {
            id: fields::dword(s, l::OBJECT_ID),
            template: fields::text(s, l::TEMPLATE_RES_REF),
            tag: fields::text(s, l::OBJECT_TAG),
            position: fields::vec3(s, l::POSITION),
            event_script: fields::text(s, l::OBJECT_EVENT_SCRIPT),
            markup: fields::int(s, l::STORE_MARK_UP),
            markdown: fields::int(s, l::STORE_MARK_DOWN),
            gold: fields::int(s, l::STORE_GOLD),
            max_buy_price: fields::int(s, l::STORE_MAX_BUY_PRICE),
            will_not_buy: s.numbers(l::STORE_WILL_NOT_BUY),
            will_only_buy: s.numbers(l::STORE_WILL_ONLY_BUY),
            items: items(s, l::STORE_ITEM_LIST),
            max_items: fields::int(s, l::MAX_ITEMS),
        }
    }
}

/// An area the save keeps (`ARE1`).
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SavedArea {
    /// Its tag (field 1).
    pub tag: String,
    /// Its ObjectID; 0 where the struct lacks it, the engine's default.
    pub id: u32,
    pub placeables: Vec<SavedPlaceable>,
    pub creatures: Vec<SavedCreature>,
    pub triggers: Vec<SavedTrigger>,
    pub waypoints: Vec<SavedWaypoint>,
    pub rooms_viewed: Vec<u32>,
    pub effects: Vec<SavedEffect>,
    pub vars: Vec<Var>,
    /// SavegameAreaAOEs (16013).
    pub aoe_objects: Vec<SavedAoe>,
    /// SavegameAreaSounds (16019).
    pub sound_objects: Vec<SavedSound>,
    /// SavegameAreaStores (16017).
    pub stores: Vec<SavedStore>,
    /// SavegameAreaMap (16016): the explored grid, `W * H / 8 + 1` bytes, bit `y * W + x` (least significant first) of
    /// the cell in row y and column x of the 6 m cells over the area's map rectangle (0x007C9620, 0x007C9580).
    pub explored: Vec<u8>,
    /// SavegameAreaMinImportance (16020): the creature filter the area was saved with; none where absent or unset,
    /// which the creature loader (0x00683820) takes as -1.
    pub min_creature_importance: Option<i32>,
    /// Whether the struct holds every list of the area, as a `.das` save's does: the area's load then takes each
    /// list from it and none from the `.are` (`CCArea::ReadFromSave` 0x006882C0; the creatures' importance aside).
    pub whole: bool,
}

/// The ObjectID of an area the engine takes no struct for.
const UNUSED_AREA: u32 = super::NO_OBJECT;

impl SavedArea {
    /// Whether the engine takes the struct: its ObjectID is not -1 (`CCArea::Load` 0x0068B1B0, `CMP EAX,-0x1` at
    /// 0x0068B350).
    pub fn used(&self) -> bool {
        self.id != UNUSED_AREA
    }

    pub(super) fn read(s: &Struct<'_>) -> Self {
        Self {
            tag: fields::text(s, l::TAG).unwrap_or_default(),
            id: fields::dword(s, l::OBJECT_ID).unwrap_or(0),
            placeables: s.map_structs(l::AREA_PLACEABLES, SavedPlaceable::read),
            creatures: s.map_structs(l::AREA_CREATURES, SavedCreature::read),
            triggers: s.map_structs(l::AREA_TRIGGERS, SavedTrigger::read),
            waypoints: s.map_structs(l::AREA_WAYPOINTS, SavedWaypoint::read),
            rooms_viewed: s.numbers(l::AREA_ROOMS_VIEWED),
            effects: effects(s),
            vars: variables::read(s),
            aoe_objects: s.map_structs(l::AREA_AO_ES, SavedAoe::read),
            sound_objects: s.map_structs(l::AREA_SOUNDS, SavedSound::read),
            stores: s.map_structs(l::AREA_STORES, SavedStore::read),
            explored: fields::bytes(s, l::AREA_MAP),
            min_creature_importance: fields::unset_aware(s, l::AREA_MIN_CREATURE_IMPORTANCE, fields::int),
            whole: true,
        }
    }
}
