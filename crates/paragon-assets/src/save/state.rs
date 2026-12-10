/// A script variable of an object (`ScriptVarTable`): one struct per variable, the struct's
/// template saying its type (SVI1 int, SVF1 float, SVS1 string, SVO1 object, SVR1 resource).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum VarValue {
    Int(i32),
    Float(f32),
    Text(String),
    Object(u32),
    Resource(String),
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Var {
    pub name: String,
    pub value: VarValue,
}

/// A dataarray (`DTA1`): the typed lists an effect keeps its arguments in.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DataArrays {
    pub ints: Vec<i32>,
    pub floats: Vec<f32>,
    pub bools: Vec<i32>,
    pub objects: Vec<u32>,
    pub strings: Vec<String>,
    pub vectors: Vec<[f32; 3]>,
    #[serde(default)]
    pub quaternions: Vec<[f32; 4]>,
}

/// A command of an object's queue, or the one it has under way (`CMD1`; the `CAQ1`'s sub-actions are not carried).
/// `data` is the command's parameter block as the exe keeps it (`CDataArrays`: DAOLib dev/script_commands/commands.md).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedCommand {
    /// commands.gda's row (`COMMAND_TYPE_*`).
    pub kind: u8,
    pub is_static: bool,
    pub player_issued: bool,
    pub data: DataArrays,
}

/// A sub-action of the command under way (`SAC1`), as the engine puts it back on a load (raw, no rebasing): its type,
/// its flag and interruptable bytes, the elapsed and last-elapsed milliseconds, the duration (0 untimed) and the delay
/// still to spend, and its data.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedSubaction {
    pub kind: u32,
    pub flag: bool,
    pub interruptable: u8,
    pub elapsed_ms: i32,
    pub last_ms: i32,
    pub length_ms: i32,
    pub delay_ms: i32,
    pub data: DataArrays,
}

/// One row of a party member's tactics (`PTE1`).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SavedTacticEntry {
    pub target_object: u32,
    pub condition_object: u32,
    pub enabled: bool,
    pub target: u8,
    pub condition: u16,
    pub command: i32,
    pub command_param: i32,
    pub item_tag: String,
    pub item_resref: String,
}

/// A party member's tactics (`PTT1`): the rows, the preset in use and the custom presets.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SavedTactics {
    pub enabled: bool,
    pub dirty: bool,
    /// 0 none, 1 custom, 2 predefined (DAOLib dev/PARTY.md).
    pub preset_type: u8,
    pub preset_index: u8,
    pub entries: Vec<SavedTacticEntry>,
    /// The predefined presets added (tacticsuserpresets rows).
    pub preset_list: Vec<u8>,
    pub custom: Vec<Vec<SavedTacticEntry>>,
}

/// An event waiting in the AI master's queue (SavegameAIMaster's SavegameEventQueue: `EBAS`, or `ESCR`
/// for a script's), due at a day and milliseconds of the world timer. The game save writes the whole
/// queue (0x0064A9D0) and reads it back (0x0064AAD0; DAOLib dev/LOAD_EVENTS.md); the area's save
/// keeps none.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedEvent {
    /// Its template: "EBAS" or "ESCR".
    pub kind: String,
    pub day: i32,
    pub time: i32,
    pub caller: u32,
    pub target: u32,
    pub id: i32,
    /// A script's event (`SCE1`): its type, creator, target, script and data.
    pub script: Option<SavedScriptEvent>,
}

/// A script event in the queue (`SCE1`).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedScriptEvent {
    pub kind: i32,
    pub creator: u32,
    pub target: u32,
    pub script: String,
    pub data: DataArrays,
}

/// An effect on an object (`GME1`).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedEffect {
    pub id: i32,
    pub kind: i32,
    pub duration_type: i32,
    /// The duration and the time elapsed of it, in milliseconds as the save keeps them (0x40E8, 0x40EA).
    pub duration_ms: i32,
    pub elapsed_ms: i32,
    pub animation: i32,
    pub priority: i32,
    pub creator: u32,
    pub ability: i32,
    /// SavegameEffectResource2 (16625, +0x78): the area-of-effect object's id; none where absent or `-1`.
    #[serde(default)]
    pub aoe_object_id: Option<u32>,
    pub flags: i32,
    pub engine: DataArrays,
    pub data: DataArrays,
}
