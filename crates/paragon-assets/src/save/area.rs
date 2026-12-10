use super::{SavedCommand, SavedCreature, SavedEffect, SavedItem, SavedSubaction, Var};

/// A placeable (`PLC1`).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedPlaceable {
    /// SavegameIsPlotGiver (16455).
    #[serde(default)]
    pub plot_giver: bool,
    pub id: u32,
    pub template: String,
    pub tag: String,
    pub position: [f32; 3],
    pub orientation: [f32; 4],
    /// The placeable's state, a row of its state controller (PLC_STATE_*).
    pub state: i32,
    pub useable: bool,
    pub active: bool,
    pub immortal: bool,
    pub plot: bool,
    pub health: f32,
    pub max_health: f32,
    pub event_script: String,
    pub items: Vec<SavedItem>,
    /// MaxItems (16226), None where the record has none: `ListItemLocation::LoadItemList` (0x007CA990) reads it with
    /// the current limit as the default and sets whatever it reads, 0 and below included (slot 0x54, no test at
    /// 0x007CA9C6).
    pub max_items: Option<i32>,
    pub treasure_group: i32,
    pub rank: i32,
    pub team: i32,
    pub pick_lock: i32,
    pub trap_detected: bool,
    /// SavegameObjectDCDetectCheck (16260, +0x644) and DCDisarmCheck (16261, +0x648): the trap's difficulties, kept
    /// where the record has them.
    #[serde(default)]
    pub detect_check: Option<i32>,
    #[serde(default)]
    pub disarm_check: Option<i32>,
    pub name_strref: Option<u32>,
    pub body_bag: bool,
    /// SavegamePlaceableLootableObject (16602, +0x664): a body bag's creature.
    #[serde(default)]
    pub lootable_object: Option<u32>,
    /// SavegameObjectLootableCreatureAppearanceType (16257, +0x668): the appearance a body bag keeps of its creature,
    /// which names its model once the corpse has decayed (0x0074CB30, 0x0074CB80).
    #[serde(default)]
    pub lootable_appearance: Option<u16>,
    /// SavegameObjectInteractionRadius (16262, +0x3CC): how near a user comes to use it, the instance's or the
    /// template's (`CCObject::LoadFromStruct` 0x00698ED0 reads it back where the record has it, 0x006993D5).
    #[serde(default)]
    pub interaction_radius: Option<f32>,
    pub effects: Vec<SavedEffect>,
    pub vars: Vec<Var>,
    #[serde(default)]
    pub commands: Vec<SavedCommand>,
    #[serde(default)]
    pub current_command: Option<SavedCommand>,
    #[serde(default)]
    pub current_subactions: Option<Vec<SavedSubaction>>,
    /// The PLC1 struct the record was read from, where it was read from an original's file: the fields a load reads by
    /// their labels (Paragon's `placeable::load_from_struct`). None for a record of Paragon's own model.
    #[serde(skip)]
    pub fields: Option<SavedStruct>,
}

/// A struct of an original's save held with the file's bytes, so that a record can keep the struct it was read from
/// between the save's read and the object's load: the place paragon-formats' GFF4 reader gives it back from
/// (`gff4::File::struct_at`, its template's index and its offset in the bytes). paragon-data's
/// `fields::with_saved_struct` reads it.
#[derive(Clone)]
pub struct SavedStruct {
    pub file: std::sync::Arc<[u8]>,
    pub template: usize,
    pub offset: usize,
}

impl std::fmt::Debug for SavedStruct {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SavedStruct(template {} at {})", self.template, self.offset)
    }
}

/// Two holders are equal by their own fields: the struct a record was read from is where it came from, not part of it.
impl PartialEq for SavedStruct {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// A trigger (`TRGR` and its kinds).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedTrigger {
    pub id: u32,
    pub kind: String,
    pub template: String,
    pub tag: String,
    pub position: [f32; 3],
    pub orientation: [f32; 4],
    pub active: bool,
    pub event_script: String,
    /// The outline (SavegameAreaTriggerGeometry 16101, a list of vec3): each point less the trigger's `position`, as
    /// the engine writes it (0x00799E10) and its load adds the position back (0x0079A7E0). A save of Paragon's from
    /// before its lists were whole kept x and y of each point in one list, absolute, which is read as none: its load
    /// takes the file's trigger (`overlay_area`).
    #[serde(deserialize_with = "points_or_older")]
    pub geometry: Vec<[f32; 3]>,
    pub vars: Vec<Var>,
    #[serde(default)]
    pub commands: Vec<SavedCommand>,
    #[serde(default)]
    pub current_command: Option<SavedCommand>,
    #[serde(default)]
    pub current_subactions: Option<Vec<SavedSubaction>>,
    /// A reverb or sounds region's preset (TRAR, TRAV; SavegameAreaTriggerReverbPreset 16108): none for the other
    /// kinds.
    #[serde(default)]
    pub reverb: Option<String>,
    /// A sounds region's sound objects (TRAV; 16111), as the region holds them.
    #[serde(default)]
    pub sounds: Vec<SavedSound>,
    /// A music region's states and delays (TRAM; 16113 to 16116).
    #[serde(default)]
    pub music: Option<SavedMusic>,
    /// SavegameAreaTriggerType (16112), the class the engine makes it by (`CCTrigger::Create` 0x0067A690): 0 a plain
    /// trigger, 1 a transition, 2 a trap (each from its template), 3 a reverb region, 4 a reverb region with sounds, 5
    /// a music region. None in a save of Paragon's from before the kinds were kept.
    #[serde(default)]
    pub trigger_type: Option<i32>,
    /// SavegameAreaTriggerDCDetectCheck (16105) and SavegameAreaTriggerDCDisarmCheck (16106): a trap trigger's
    /// difficulties (`TRTP`), kept where present.
    #[serde(default)]
    pub detect_check: Option<i32>,
    #[serde(default)]
    pub disarm_check: Option<i32>,
}

/// A music region's states and delays as its save holds them (`CCTriggerAudioMusicVolume` +0x510 to +0x51C: the delays
/// are seconds once loaded, 0x0079AAA0 reads them as floats).
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedMusic {
    pub enter_state: i32,
    pub exit_state: i32,
    pub enter_delay_s: f32,
    pub exit_delay_s: f32,
}

/// A sound object (`SND1`, `CCSoundObject`) as its save holds it (0x007C2970 writes it, 0x007C2BE0 makes the object
/// from it alone): the fields of an area's `SoundList` entry, placed, with its Active flag as it was left. A script's
/// `ActivateSoundByTag` changes that flag.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedSound {
    pub id: u32,
    /// SoundTag (16900), the object's tag.
    pub tag: String,
    /// SoundName (16902), the FMOD event's path.
    pub event: String,
    pub position: [f32; 3],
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

/// An area of effect (`CCAreaOfEffectObject`), as its save writes it (0x007E4C70 after the object's own fields; DAOLib
/// dev/script_commands/aoe.md): SavegameAOEID 16603 its row, 16604 its shape byte, 16605-16607 radius, width and
/// length, 16608 its creator, 16609 its duration left in ms, 16610 its duration type, 16611 linked, 16750 its ability,
/// 16751 its flags, 16752 stationary; an original save's read by core (`savegame::AreaOfEffect`).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedAoe {
    pub id: u32,
    pub position: [f32; 3],
    pub orientation: [f32; 4],
    /// The object's event script (SavegameObjectEventScript 16221, written as the apply's script set it).
    pub event_script: String,
    /// Its tag: its row's Label, which its load sets again (0x007E5060 through 0x00696590).
    #[serde(default)]
    pub tag: String,
    pub row: i32,
    pub shape: u8,
    pub radius: f32,
    pub width: f32,
    pub length: f32,
    pub creator: u32,
    pub duration_ms: u32,
    pub duration_type: i32,
    pub linked: bool,
    pub ability: i32,
    pub flags: i32,
    pub stationary: bool,
}

/// A waypoint (`WPT1`).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedWaypoint {
    pub id: u32,
    pub tag: String,
    pub position: [f32; 3],
    pub orientation: [f32; 4],
    pub active: bool,
    /// Its map note (SavegameWaypointMapNote 16710 and its enabled, type and text: 16711, 16713, 16714), none where
    /// it has none (16710 zero).
    #[serde(default)]
    pub map_note: Option<crate::MapNote>,
}

/// A store (`STO1`; exe 0x007EB510 writes it, 0x007EC0B0 reads it: DAOLib dev/SAVES.md). The engine reads no ObjectID
/// for a store (it gets a new one at each load) and the struct has no variables; a value the save lacks (none) is the
/// template's, and the buy lists are appended to the template's. Its items are its stock as left.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedStore {
    pub id: u32,
    pub template: String,
    pub tag: String,
    pub position: [f32; 3],
    pub event_script: String,
    /// SavegameStoreMarkUp (16151), percent.
    pub markup: Option<i32>,
    /// SavegameStoreMarkDown (16150), percent.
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

/// A trigger's points as a save of Paragon's keeps them: a list of points, or the one list of absolute x and y an older
/// one wrote (read as none; its load takes the file's trigger).
fn points_or_older<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Vec<[f32; 3]>, D::Error> {
    #[derive(serde::Deserialize)]
    #[serde(untagged)]
    enum Points {
        Points(Vec<[f32; 3]>),
        Older(Vec<f32>),
    }
    Ok(match <Points as serde::Deserialize>::deserialize(d)? {
        Points::Points(p) => p,
        Points::Older(_coordinates) => Vec::new(),
    })
}

/// An area's stores as a save of Paragon's keeps them: a list, or the count an older one wrote (read as none).
fn stores_or_count<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Vec<SavedStore>, D::Error> {
    #[derive(serde::Deserialize)]
    #[serde(untagged)]
    enum Stores {
        List(Vec<SavedStore>),
        Count(usize),
    }
    Ok(match <Stores as serde::Deserialize>::deserialize(d)? {
        Stores::List(l) => l,
        Stores::Count(_count) => Vec::new(),
    })
}

/// An area the save keeps (`ARE1`): the objects in it as they were left.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedArea {
    pub tag: String,
    pub id: u32,
    pub placeables: Vec<SavedPlaceable>,
    pub creatures: Vec<SavedCreature>,
    pub triggers: Vec<SavedTrigger>,
    pub waypoints: Vec<SavedWaypoint>,
    pub rooms_viewed: Vec<u32>,
    pub effects: Vec<SavedEffect>,
    pub vars: Vec<Var>,
    /// How many areas of effect and sound objects it holds (kept for the saves of Paragon's that wrote these alone).
    pub aoes: usize,
    /// Its areas of effect (SavegameAreaAOEs 16013), the list the area's load takes (`CCArea::ReadAreaEffectList`
    /// 0x0067E0D0).
    #[serde(default)]
    pub aoe_objects: Vec<SavedAoe>,
    pub sounds: usize,
    /// Its sound objects (SavegameAreaSounds 16019) as the save holds them: `sounds` of them, or none in a save of
    /// Paragon's from before they were kept (the area's own then).
    #[serde(default)]
    pub sound_objects: Vec<SavedSound>,
    /// Its stores (SavegameAreaStores 16017).
    #[serde(default, deserialize_with = "stores_or_count")]
    pub stores: Vec<SavedStore>,
    /// SavegameAreaMap (16016): the explored grid, `W * H / 8 + 1` bytes, bit `y * W + x` (LSB first) of the cell in
    /// row y and column x of the 6 m cells over the area's map rectangle (exe 0x007C9620, 0x007C9580).
    #[serde(default)]
    pub explored: Vec<u8>,
    /// SavegameAreaMinImportance (AreaMinImportance, 16020): the creature filter the area was saved with (CCArea
    /// +0x23C), read by the creature loader (0x00683820). None for a save of Paragon's from before this was kept: it
    /// keeps every creature it holds.
    #[serde(default)]
    pub min_creature_importance: Option<i32>,
    /// Whether the struct holds every list of the area, as an original save's does: the area's load then takes each
    /// list from it and none from the .are (`CCArea::ReadFromSave` 0x006882C0; the creatures' importance aside). False
    /// in a save of Paragon's from before its lists were whole (no sound objects, no reverb regions, the stores as a
    /// count).
    #[serde(default)]
    pub whole: bool,
}

impl SavedArea {
    /// Whether the engine takes the struct (core's `Area::Used`): `CCArea::Load` 0x0068B1B0 reads its ObjectID
    /// (0x0068B341 `PUSH 0x17`, its default 0 from 0x0068B347) and at 0x0068B350 `CMP EAX,-0x1` / 0x0068B353 `JZ
    /// 0x0068b377` leaves the struct null for -1, so every list is read from the .are alone.
    pub fn used(&self) -> bool {
        self.id != u32::MAX
    }
}

#[cfg(test)]
mod area_tests {
    use super::SavedArea;

    /// `CCArea::Load` (0x0068B1B0) leaves the area's struct only for an ObjectID of -1; core now reads an absent
    /// ObjectID as 0 (the engine's default, 0x0068B347), so such a struct is taken.
    #[test]
    fn a_saved_area_is_taken_unless_its_id_is_minus_one() {
        let area = |id| SavedArea {
            id,
            ..Default::default()
        };
        assert!(area(0).used());
        assert!(!area(u32::MAX).used());
    }
}
