//! A saved game of the original, read (DAOLib dev/SAVES.md; issue #20): `<name>.das`, GFF4 of type
//! SAVE, walked through the shim's struct-by-struct access to core's generic GFF4 reader. A
//! stopgap for the typed reader core does not have yet (DAOLib dev/PARAGON_SAVES.md asks for it):
//! it copies the file's values into plain Rust, and is to be swapped for core's.
//!
//! Read 2026-10-19 against saves of the profile (a Dalish start at level 1, a level 27 hero with a
//! dog in the Stone Prisoner's tower): the shapes and labels are `tools/gff4.py --dump`'s.

use crate::save_labels as l;
use crate::{Gff4, Gff4Node, Result};
use std::path::Path;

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

fn vars(node: &Gff4Node) -> Vec<Var> {
    node.list(l::SCRIPT_VAR_TABLE)
        .iter()
        .filter_map(|v| {
            let name = v.string(l::SCRIPT_VAR_TABLE_NAME)?;
            let value = match v.label().as_str() {
                "SVI1" => VarValue::Int(v.int(l::SCRIPT_VAR_TABLE_VALUE)? as i32),
                "SVF1" => VarValue::Float(v.float(l::SCRIPT_VAR_TABLE_VALUE)?),
                "SVS1" => VarValue::Text(v.string(l::SCRIPT_VAR_TABLE_VALUE)?),
                "SVO1" => VarValue::Object(v.int(l::SCRIPT_VAR_TABLE_VALUE)? as u32),
                "SVR1" => VarValue::Resource(v.string(l::SCRIPT_VAR_TABLE_VALUE)?),
                _ => return None,
            };
            Some(Var { name, value })
        })
        .collect()
}

fn vec3(node: &Gff4Node, label: u32) -> [f32; 3] {
    let f = node.floats(label);
    [
        f.first().copied().unwrap_or(0.0),
        f.get(1).copied().unwrap_or(0.0),
        f.get(2).copied().unwrap_or(0.0),
    ]
}

fn quat(node: &Gff4Node, label: u32) -> [f32; 4] {
    let f = node.floats(label);
    if f.len() < 4 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    [f[0], f[1], f[2], f[3]]
}

fn int(node: &Gff4Node, label: u32) -> i32 {
    node.int(label).unwrap_or(0) as i32
}

fn flag(node: &Gff4Node, label: u32) -> bool {
    node.int(label).unwrap_or(0) != 0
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
}

fn data_arrays(node: Option<Gff4Node>) -> DataArrays {
    let Some(n) = node else {
        return DataArrays::default();
    };
    DataArrays {
        ints: n
            .numbers(l::SAVEGAME_DATAARRAY_INT)
            .into_iter()
            .map(|v| v as i32)
            .collect(),
        floats: n.float_list(l::SAVEGAME_DATAARRAY_FLOAT),
        bools: n
            .numbers(l::SAVEGAME_DATAARRAY_BOOL)
            .into_iter()
            .map(|v| v as i32)
            .collect(),
        objects: n.numbers(l::SAVEGAME_DATAARRAY_OID),
        strings: n.strings(l::SAVEGAME_DATAARRAY_STRING),
        vectors: n
            .list_bytes(l::SAVEGAME_DATAARRAY_VECTOR, crate::Element::Vector4)
            .as_chunks::<16>()
            .0
            .iter()
            .map(|c| {
                let f = |i: usize| f32::from_le_bytes([c[i], c[i + 1], c[i + 2], c[i + 3]]);
                [f(0), f(4), f(8)]
            })
            .collect(),
    }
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

fn event_of(e: &Gff4Node) -> SavedEvent {
    SavedEvent {
        kind: e.label(),
        day: int(e, l::SAVEGAME_EVENT_DAY),
        time: int(e, l::SAVEGAME_EVENT_TIME),
        caller: int(e, l::SAVEGAME_EVENT_CALLER_ID) as u32,
        target: int(e, l::SAVEGAME_EVENT_TARGET_ID) as u32,
        id: int(e, l::SAVEGAME_EVENT_ID),
        script: e.child(l::SAVEGAME_EVENT_SCRIPT).map(|s| SavedScriptEvent {
            kind: int(&s, l::SAVEGAME_SCRIPT_EVENT_TYPE),
            creator: int(&s, l::SAVEGAME_SCRIPT_EVENT_CREATOR) as u32,
            target: int(&s, l::SAVEGAME_SCRIPT_EVENT_TARGET) as u32,
            script: s.string(l::SAVEGAME_SCRIPT_EVENT_SCRIPT_NAME).unwrap_or_default(),
            data: data_arrays(s.child(l::SAVEGAME_SCRIPT_EVENT_DATA)),
        }),
    }
}

/// An effect on an object (`GME1`).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedEffect {
    pub id: i32,
    pub kind: i32,
    pub duration_type: i32,
    pub duration: f32,
    pub time_index: f32,
    pub animation: i32,
    pub priority: i32,
    pub creator: u32,
    pub ability: i32,
    pub flags: i32,
    pub engine: DataArrays,
    pub data: DataArrays,
}

fn effects(node: &Gff4Node) -> Vec<SavedEffect> {
    node.list(l::SAVEGAME_EFFECT_LIST)
        .iter()
        .map(|e| SavedEffect {
            id: int(e, l::SAVEGAME_EFFECT_ID),
            kind: int(e, l::SAVEGAME_EFFECT_TYPE),
            duration_type: int(e, l::SAVEGAME_EFFECT_DURATION_TYPE),
            duration: e.float(l::SAVEGAME_EFFECT_DURATION).unwrap_or(0.0),
            time_index: e.float(l::SAVEGAME_EFFECT_TIME_INDEX).unwrap_or(0.0),
            animation: int(e, l::SAVEGAME_EFFECT_ANIMATION),
            priority: int(e, l::SAVEGAME_EFFECT_PRIORITY),
            creator: e.int(l::SAVEGAME_EFFECT_CREATOR).unwrap_or(0) as u32,
            ability: int(e, l::SAVEGAME_EFFECT_ABILITY_ID),
            flags: int(e, l::SAVEGAME_EFFECT_FLAGS),
            engine: data_arrays(e.child(l::SAVEGAME_EFFECT_ENGINE_DATA)),
            data: data_arrays(e.child(l::SAVEGAME_DATAARRAY)),
        })
        .collect()
}

/// An item (`ITL1`) in a creature's equipment, a backpack or a container. In equipment its
/// position is (slot, weapon set, 0).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedItem {
    pub id: u32,
    pub template: String,
    pub tag: String,
    pub position: [f32; 3],
    pub cost: i32,
    pub base_cost: i32,
    pub stack: i32,
    pub ability: i32,
    /// ItemProperties, their powers, and the effect each added (ItemPropertyEffectID).
    pub properties: Vec<i32>,
    pub powers: Vec<i32>,
    pub property_effects: Vec<i32>,
    pub subitems: Vec<String>,
    pub crafting_recipe: i32,
    pub droppable: bool,
    pub damaged: bool,
    pub irremovable: bool,
    pub indestructible: bool,
    pub stealable: bool,
    pub infinite: bool,
    pub plot: bool,
    pub material: i32,
    pub vars: Vec<Var>,
    pub effects: Vec<SavedEffect>,
}

fn items(node: &Gff4Node, label: u32) -> Vec<SavedItem> {
    node.list(label)
        .iter()
        .map(|i| SavedItem {
            id: i.int(l::OBJECT_ID).unwrap_or(0) as u32,
            template: i.string(l::TEMPLATE_RES_REF).unwrap_or_default(),
            tag: i.string(l::SAVEGAME_OBJECT_TAG).unwrap_or_default(),
            position: vec3(i, l::POSITION),
            cost: int(i, l::ITEM_COST),
            base_cost: int(i, l::ITEM_BASE_COST),
            stack: int(i, l::ITEM_STACK_SIZE).max(1),
            ability: int(i, l::ITEM_ABILITY_ID),
            properties: i.numbers(l::ITEM_PROPERTIES).into_iter().map(|v| v as i32).collect(),
            powers: i
                .numbers(l::ITEM_PROPERTY_POWERS)
                .into_iter()
                .map(|v| v as i32)
                .collect(),
            property_effects: i
                .numbers(l::ITEM_PROPERTY_EFFECT_ID)
                .into_iter()
                .map(|v| v as i32)
                .collect(),
            subitems: i.strings(l::ITEM_SUBITEMS_RES_REFS),
            crafting_recipe: int(i, l::ITEM_CRAFTING_RECIPE_ID),
            droppable: flag(i, l::SAVEGAME_ITEM_DROPPABLE),
            damaged: flag(i, l::SAVEGAME_ITEM_DAMAGED),
            irremovable: flag(i, l::SAVEGAME_ITEM_IRREMOVABLE),
            indestructible: flag(i, l::SAVEGAME_ITEM_INDESTRUCTIBLE),
            stealable: flag(i, l::SAVEGAME_ITEM_STEALABLE),
            infinite: flag(i, l::SAVEGAME_ITEM_INFINITE),
            plot: flag(i, l::SAVEGAME_OBJECT_PLOT),
            material: int(i, l::SAVEGAME_ITEM_MATERIAL_TYPE),
            vars: vars(i),
            effects: effects(i),
        })
        .collect()
}

/// One of a creature's properties (`ATTR`, `DPLT`, `SMPL`): by properties.gda's row.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Stat {
    pub property: i32,
    pub base: f32,
    pub modifier: f32,
    /// A depletable's current value (health, mana, stamina).
    pub current: Option<f32>,
}

fn stats(node: &Gff4Node, label: u32) -> Vec<Stat> {
    node.list(label)
        .iter()
        .map(|s| Stat {
            property: int(s, l::SAVEGAME_STAT_PROPERTY_INDEX),
            base: s.float(l::SAVEGAME_STAT_PROPERTY_BASE).unwrap_or(0.0),
            modifier: s.float(l::SAVEGAME_STAT_PROPERTY_MODIFIER).unwrap_or(0.0),
            current: s.float(l::SAVEGAME_STAT_PROPERTY_CURRENT),
        })
        .collect()
}

/// A quickbar slot (`CQS1`).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Quickslot {
    pub ability: i32,
    pub item_tag: String,
    pub template: String,
    pub number: i32,
}

/// A creature: the hero (`CRP1`), a party pool member (`CRL1`) or one an area keeps (`CRE1`).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedCreature {
    /// SavegameIsPlotGiver (16455): SetPlotGiver's flag, which the map points to.
    #[serde(default)]
    pub plot_giver: bool,
    pub id: u32,
    pub template: String,
    pub tag: String,
    pub position: [f32; 3],
    /// A quaternion x, y, z, w.
    pub orientation: [f32; 4],
    pub active: bool,
    /// In the party (SavegamePartyMembers) at the save.
    pub party_member: bool,
    pub event_script: String,
    pub name_strref: Option<u32>,
    /// The name the save gave it itself (the hero's, as typed in character creation).
    pub name: Option<String>,
    pub immortal: bool,
    pub plot: bool,
    pub group: i32,
    pub team: i32,
    pub race: i32,
    pub rank: i32,
    pub importance: i32,
    pub no_perm_death: bool,
    pub time_since_death: i32,
    pub stealth: i32,
    pub can_level_up: i32,
    pub controllable: bool,
    pub interactive: bool,
    pub trackable: bool,
    pub non_party: bool,
    pub follower_substate: i32,
    pub follower_locked: bool,
    pub follower_follow: bool,
    pub roam_radius: f32,
    pub roam_center: [f32; 3],
    pub pool_name: String,
    /// None for a creature that was never active: it has no stats to keep (an area's Duncan).
    pub has_stats: bool,
    pub spells: Vec<i32>,
    pub talents: Vec<i32>,
    pub skills: Vec<i32>,
    pub modal_abilities: Vec<i32>,
    pub stats: Vec<Stat>,
    pub heroic_stats: Vec<Stat>,
    pub quickslots: Vec<Quickslot>,
    pub auto_level_up: bool,
    pub appearance: SavedAppearance,
    pub equipment_set: i32,
    pub equipment: Vec<SavedItem>,
    pub backpack: Vec<SavedItem>,
    pub plot_items: Vec<SavedItem>,
    pub money: i32,
    pub effects: Vec<SavedEffect>,
    pub vars: Vec<Var>,
    /// The hero's head morph: a GFF4 file (MORP) embedded in the save.
    pub morph: Vec<u8>,
    pub sound_set: String,
    pub class_ranks: Vec<(i32, i32)>,
}

/// A creature's appearance (`APP1`, `APL1`, `APC1`): its row of apr_base, gender, gore.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedAppearance {
    pub kind: Option<i32>,
    pub gender: Option<i32>,
    pub original: Option<i32>,
    pub gore: f32,
    pub decapitated: bool,
    pub heraldry: Vec<i32>,
    pub morph_name: String,
}

fn creature(c: &Gff4Node) -> SavedCreature {
    let stats_node = c.child(l::SAVEGAME_CREATURE_STATS);
    let quickslots = |n: &Gff4Node, label: u32| -> Vec<Quickslot> {
        n.list(label)
            .iter()
            .map(|q| Quickslot {
                ability: int(q, l::SAVEGAME_QUICKSLOT_ABILITY),
                item_tag: q.string(l::SAVEGAME_QUICKSLOT_ITEM_TAG).unwrap_or_default(),
                template: q.string(l::SAVEGAME_QUICKSLOT_TEMPLATE).unwrap_or_default(),
                number: int(q, l::SAVEGAME_QUICKSLOT_NUMBER),
            })
            .collect()
    };
    let numbers = |n: &Option<Gff4Node>, label: u32| -> Vec<i32> {
        n.as_ref()
            .map(|n| n.numbers(label).into_iter().map(|v| v as i32).collect())
            .unwrap_or_default()
    };
    let appearance = c.child(l::SAVEGAME_APPEARANCE);
    SavedCreature {
        plot_giver: flag(c, l::SAVEGAME_IS_PLOT_GIVER),
        id: c.int(l::OBJECT_ID).unwrap_or(0) as u32,
        template: c.string(l::TEMPLATE_RES_REF).unwrap_or_default(),
        tag: c.string(l::SAVEGAME_OBJECT_TAG).unwrap_or_default(),
        position: vec3(c, l::POSITION),
        orientation: quat(c, l::ORIENTATION),
        active: flag(c, l::SAVEGAME_OBJECT_ACTIVE),
        party_member: flag(c, l::SAVEGAME_PARTY_MEMBERS),
        event_script: c.string(l::SAVEGAME_OBJECT_EVENT_SCRIPT).unwrap_or_default(),
        name_strref: c.strref(l::SAVEGAME_OBJECT_NAME).filter(|s| *s != 0xFFFF_FFFF),
        name: c.tlk_text(l::SAVEGAME_OBJECT_NAME),
        immortal: flag(c, l::SAVEGAME_OBJECT_IMMORTAL),
        plot: flag(c, l::SAVEGAME_OBJECT_PLOT),
        group: int(c, l::SAVEGAME_GROUP_ID),
        team: c.int(l::SAVEGAME_TEAM_ID).unwrap_or(-1) as i32,
        race: int(c, l::SAVEGAME_CREATURE_RACE),
        rank: int(c, l::SAVEGAME_CREATURE_RANK),
        importance: int(c, l::SAVEGAME_OBJECT_IMPORTANCE),
        no_perm_death: flag(c, l::SAVEGAME_CREATURE_NO_PERM_DEATH),
        time_since_death: int(c, l::SAVEGAME_CREATURE_TIME_SINCE_DEATH),
        stealth: int(c, l::SAVEGAME_CREATURE_STEALTH),
        can_level_up: c.int(l::SAVEGAME_CAN_LEVEL_UP).unwrap_or(0) as i32,
        controllable: flag(c, l::SAVEGAME_CREATURE_CONTROLLABLE),
        interactive: flag(c, l::SAVEGAME_CREATURE_INTERACTIVE),
        trackable: flag(c, l::SAVEGAME_CREATURE_TRACKABLE),
        non_party: flag(c, l::SAVEGAME_NON_PARTY_MEMBERS),
        follower_substate: int(c, l::SAVEGAME_PARTY_MEMBER_SUBSTATE),
        follower_locked: flag(c, l::SAVEGAME_PARTY_MEMBER_LOCKED),
        follower_follow: flag(c, l::SAVEGAME_PARTY_MEMBER_FOLLOW),
        roam_radius: c.float(l::SAVEGAME_CREATURE_ROAM_RADIUS).unwrap_or(0.0),
        roam_center: vec3(c, l::SAVEGAME_CREATURE_ROAM_CENTER),
        pool_name: c.string(l::SAVEGAME_CREATURE_POOL_NAME).unwrap_or_default(),
        has_stats: stats_node.is_some(),
        spells: numbers(&stats_node, l::SAVEGAME_SPELL_LIST),
        talents: numbers(&stats_node, l::SAVEGAME_TALENT_LIST),
        skills: numbers(&stats_node, l::SAVEGAME_SKILL_LIST),
        modal_abilities: numbers(&stats_node, l::SAVEGAME_CREATURE_MODAL_ABILITY_LIST),
        stats: stats_node
            .as_ref()
            .map(|n| stats(n, l::SAVEGAME_STAT_LIST))
            .unwrap_or_default(),
        heroic_stats: stats_node
            .as_ref()
            .map(|n| stats(n, l::SAVEGAME_HEROIC_STAT_LIST))
            .unwrap_or_default(),
        quickslots: stats_node
            .as_ref()
            .map(|n| {
                [l::SAVEGAME_QUICKSLOTS, l::SAVEGAME_QUICKSLOTS1]
                    .into_iter()
                    .flat_map(|label| quickslots(n, label))
                    .collect()
            })
            .unwrap_or_default(),
        auto_level_up: stats_node.as_ref().is_some_and(|n| flag(n, l::SAVEGAME_AUTO_LEVEL_UP)),
        appearance: appearance
            .map(|a| SavedAppearance {
                kind: a.int(l::SAVEGAME_APPEARANCE_TYPE).map(|v| v as i32),
                gender: a.int(l::SAVEGAME_APPEARANCE_GENDER).map(|v| v as i32),
                original: a.int(l::SAVEGAME_APPEARANCE_ORIGINAL_TYPE).map(|v| v as i32),
                gore: a.float(l::SAVEGAME_APPEARANCE_GORE).unwrap_or(0.0),
                decapitated: flag(&a, l::SAVEGAME_APPEARANCE_DECAPITATED),
                heraldry: a
                    .bytes(l::SAVEGAME_APPEARANCE_ITEM_HERALDRY_VARIATION)
                    .into_iter()
                    .map(i32::from)
                    .collect(),
                morph_name: a.string(l::SAVEGAME_APPEARANCE_MORPH_NAME).unwrap_or_default(),
            })
            .unwrap_or_default(),
        equipment_set: int(c, l::SAVEGAME_EQUIPMENT_ACTIVE_SET),
        equipment: items(c, l::SAVEGAME_EQUIPMENT_ITEMS),
        backpack: items(c, l::SAVEGAME_BACKPACK),
        plot_items: items(c, l::SAVEGAME_PLOT_ITEMS),
        money: int(c, l::SAVEGAME_MONEY),
        effects: effects(c),
        vars: vars(c),
        morph: c.bytes(l::SAVEGAME_PLAYER_MORPH),
        sound_set: c.string(l::SAVEGAME_PLAYER_SOUND_SET).unwrap_or_default(),
        class_ranks: c
            .list(l::SAVEGAME_CREATURE_CLASS_RANK_LIST)
            .iter()
            .map(|r| {
                (
                    int(r, l::SAVEGAME_CREATURE_CLASS_ID),
                    int(r, l::SAVEGAME_CREATURE_CLASS_RANK),
                )
            })
            .collect(),
    }
}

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
    pub max_items: i32,
    pub treasure_group: i32,
    pub rank: i32,
    pub team: i32,
    pub pick_lock: i32,
    pub trap_detected: bool,
    pub name_strref: Option<u32>,
    pub body_bag: bool,
    pub effects: Vec<SavedEffect>,
    pub vars: Vec<Var>,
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
    /// The outline, x and y pairs.
    pub geometry: Vec<f32>,
    pub vars: Vec<Var>,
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
    /// How many of each other kind it holds (AOEs, stores, sounds): not read yet.
    pub aoes: usize,
    pub stores: usize,
    pub sounds: usize,
    /// SavegameAreaMap (16016): the explored grid, `W * H / 8 + 1` bytes, bit `y * W + x` (LSB first) of the cell in row y
    /// and column x of the 6 m cells over the area's map rectangle (exe 0x007C9620, 0x007C9580).
    #[serde(default)]
    pub explored: Vec<u8>,
}

fn area(a: &Gff4Node) -> SavedArea {
    SavedArea {
        tag: a.string(l::TAG).unwrap_or_default(),
        id: a.int(l::OBJECT_ID).unwrap_or(0) as u32,
        placeables: a
            .list(l::SAVEGAME_AREA_PLACEABLES)
            .iter()
            .map(|p| SavedPlaceable {
                plot_giver: flag(p, l::SAVEGAME_IS_PLOT_GIVER),
                id: p.int(l::OBJECT_ID).unwrap_or(0) as u32,
                template: p.string(l::TEMPLATE_RES_REF).unwrap_or_default(),
                tag: p.string(l::SAVEGAME_OBJECT_TAG).unwrap_or_default(),
                position: vec3(p, l::POSITION),
                orientation: quat(p, l::ORIENTATION),
                state: int(p, l::SAVEGAME_AREA_PLACEABLE_STATE),
                useable: flag(p, l::SAVEGAME_AREA_PLACEABLE_USEABLE),
                active: flag(p, l::SAVEGAME_OBJECT_ACTIVE),
                immortal: flag(p, l::SAVEGAME_OBJECT_IMMORTAL),
                plot: flag(p, l::SAVEGAME_OBJECT_PLOT),
                health: p.float(l::SAVEGAME_OBJECT_HEALTH).unwrap_or(0.0),
                max_health: p.float(l::SAVEGAME_OBJECT_MAX_HEALTH).unwrap_or(0.0),
                event_script: p.string(l::SAVEGAME_OBJECT_EVENT_SCRIPT).unwrap_or_default(),
                items: items(p, l::SAVEGAME_ITEMS),
                max_items: int(p, l::SAVEGAME_MAX_ITEMS),
                treasure_group: int(p, l::SAVEGAME_OBJECT_TREASURE_GROUP),
                rank: int(p, l::SAVEGAME_OBJECT_RANK),
                team: p.int(l::SAVEGAME_TEAM_ID).unwrap_or(-1) as i32,
                pick_lock: int(p, l::SAVEGAME_OBJECT_PICK_LOCK),
                trap_detected: flag(p, l::SAVEGAME_OBJECT_TRAP_DETECTED),
                name_strref: p.strref(l::SAVEGAME_OBJECT_NAME).filter(|s| *s != 0xFFFF_FFFF),
                body_bag: flag(p, l::SAVEGAME_IS_BODYBAG),
                effects: effects(p),
                vars: vars(p),
            })
            .collect(),
        creatures: a.list(l::SAVEGAME_AREA_CREATURES).iter().map(creature).collect(),
        triggers: a
            .list(l::SAVEGAME_AREA_TRIGGERS)
            .iter()
            .map(|t| SavedTrigger {
                id: t.int(l::OBJECT_ID).unwrap_or(0) as u32,
                kind: t.label(),
                template: t.string(l::TEMPLATE_RES_REF).unwrap_or_default(),
                tag: t.string(l::SAVEGAME_OBJECT_TAG).unwrap_or_default(),
                position: vec3(t, l::POSITION),
                orientation: quat(t, l::ORIENTATION),
                active: flag(t, l::SAVEGAME_OBJECT_ACTIVE),
                event_script: t.string(l::SAVEGAME_OBJECT_EVENT_SCRIPT).unwrap_or_default(),
                geometry: t.floats(l::SAVEGAME_AREA_TRIGGER_GEOMETRY),
                vars: vars(t),
            })
            .collect(),
        waypoints: a
            .list(l::SAVEGAME_AREA_WAYPOINTS)
            .iter()
            .map(|w| SavedWaypoint {
                id: w.int(l::OBJECT_ID).unwrap_or(0) as u32,
                tag: w.string(l::SAVEGAME_OBJECT_TAG).unwrap_or_default(),
                position: vec3(w, l::POSITION),
                orientation: quat(w, l::ORIENTATION),
                active: flag(w, l::SAVEGAME_OBJECT_ACTIVE),
                map_note: flag(w, l::SAVEGAME_WAYPOINT_MAP_NOTE).then(|| crate::MapNote {
                    enabled: flag(w, l::SAVEGAME_WAYPOINT_MAP_NOTE_ENABLED),
                    kind: int(w, l::SAVEGAME_WAYPOINT_MAP_NOTE_TYPE),
                    text: w.strref(l::SAVEGAME_WAYPOINT_MAP_NOTE_LOC_TEXT).unwrap_or(u32::MAX),
                }),
            })
            .collect(),
        rooms_viewed: a.numbers(l::SAVEGAME_AREA_ROOMS_VIEWED),
        explored: a.bytes(l::SAVEGAME_AREA_MAP),
        effects: effects(a),
        vars: vars(a),
        aoes: a.list(l::SAVEGAME_AREA_AOES).len(),
        stores: a.list(l::SAVEGAME_AREA_STORES).len(),
        sounds: a.list(l::SAVEGAME_AREA_SOUNDS).len(),
    }
}

/// The plot manager's flags of one plot: its GUID and the four words of 32 flags.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedPlot {
    pub guid: String,
    pub words: [u32; 4],
}

/// The party (`PRTY`).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedParty {
    pub id: u32,
    /// The members of the pool other than the hero.
    pub pool: Vec<SavedCreature>,
    /// The one backpack, the plot items and the purse (copper).
    pub backpack: Vec<SavedItem>,
    pub plot_items: Vec<SavedItem>,
    pub money: i32,
    pub max_items: i32,
    pub recipes: Vec<i32>,
    pub selected: u32,
    pub leader: u32,
    pub approval: Vec<(i32, i32)>,
    pub hold_positions: bool,
    pub run_in_drive_mode: bool,
    pub quickbar_locked: bool,
    pub auto_level_default: bool,
    pub plots: Vec<SavedPlot>,
    pub seen_lines: Vec<u32>,
}

/// A journal entry (`QEST`).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedQuest {
    pub resref: String,
    pub parent: String,
    pub group: String,
    pub completed: bool,
    pub title: Option<u32>,
    pub text: Option<u32>,
}

/// The module and its state (`MODU`).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedCampaign {
    pub id: u32,
    pub resource: String,
    /// The module's variables.
    pub vars: Vec<Var>,
    /// Where the campaign starts, which a save's writing makes where the party is: the area's tag
    /// and its position and facing (the vector of a direction, not a quaternion).
    pub entry_area: String,
    pub entry_area_list: String,
    pub entry_position: [f32; 3],
    pub entry_orientation: [f32; 3],
    /// Group ids and the groups each is hostile to.
    pub groups: Vec<(i32, Vec<i32>)>,
    pub journal_active: Vec<SavedQuest>,
    pub journal_completed: Vec<SavedQuest>,
    /// The plot actions (id, state, count, updated).
    pub plot_actions: Vec<[i32; 4]>,
    pub plot_actions_enabled: bool,
    /// The world map's primary map, and where the party is on it.
    pub world_map: String,
    /// The world map's GUI status (0 no use, 1 read only, 2 use) and each pin's state by map tag and pin tag (the map
    /// pins: 1 not active, 2 active, 3 greyed out, 4 unlockable, 5 completed, 6 destroyed).
    #[serde(default)]
    pub world_map_gui: i32,
    #[serde(default)]
    pub world_map_pins: Vec<(String, String, i32)>,
    /// The journal's plot destinations (SavegameJournalPlotDestinationList 16513): each object tag the map points to, and
    /// the GUIDs of the plots naming it (16514, 16515).
    #[serde(default)]
    pub plot_destinations: Vec<(String, Vec<String>)>,
    /// The journal's active (marked) quest (SavegameJournal's own SavegameJournalResRef, 16510): its plot's resref, or ""
    /// for none (DAOLib dev/SAVES.md).
    #[serde(default)]
    pub journal_marked: String,
}

fn quests(j: &Gff4Node, label: u32) -> Vec<SavedQuest> {
    j.list(label)
        .iter()
        .map(|q| SavedQuest {
            resref: q.string(l::SAVEGAME_JOURNAL_RES_REF).unwrap_or_default(),
            parent: q.string(l::SAVEGAME_JOURNAL_PARENT_PLOT).unwrap_or_default(),
            group: q.string(l::SAVEGAME_JOURNAL_QUEST_GROUP).unwrap_or_default(),
            completed: flag(q, l::SAVEGAME_JOURNAL_QUEST_COMPLETED),
            title: q.strref(l::SAVEGAME_JOURNAL_TITLE),
            text: q.strref(l::SAVEGAME_JOURNAL_TEXT),
        })
        .collect()
}

/// A save's metadata (`.das.met`): what the load screen shows.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Meta {
    pub area: String,
    pub character: String,
    pub name: String,
    pub seconds_played: i32,
    pub level: i32,
    pub class: i32,
    pub gender: i32,
    pub race: i32,
    pub background: i32,
}

impl Meta {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let file = Gff4::parse(bytes)?;
        let m = file.root().ok_or_else(crate::last_error)?;
        Ok(Self {
            area: m.string(16800).unwrap_or_default(),
            seconds_played: int(&m, 16801),
            level: int(&m, 16802),
            class: int(&m, 16803),
            gender: int(&m, 16804),
            race: int(&m, 16805),
            background: int(&m, 16806),
            character: m.string(16807).unwrap_or_default(),
            name: m.string(16808).unwrap_or_default(),
        })
    }
}

/// A save, opened: its campaign, the hero, the party and the plots read whole; the areas kept in
/// the file and read as asked (a save of a long game holds a hundred and more, 17 MB).
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Save {
    #[serde(skip)]
    file: Option<Gff4>,
    /// Areas the save holds whole, as Paragon's own saves keep them (an original's are read from the file).
    #[serde(default)]
    pub areas: Vec<SavedArea>,
    pub campaign: SavedCampaign,
    pub hero: SavedCreature,
    pub party: SavedParty,
    /// The seconds played (SavegamePlayerTimePlayed).
    pub seconds_played: i32,
    /// The build that wrote the save (SavegameVersion).
    pub build: i32,
    /// The tags of the areas the save keeps.
    pub area_tags: Vec<String>,
    /// The world timer (SavegameWorldTimer): the day and the milliseconds into it.
    pub world_timer: (i32, i32),
    /// The effect counter (SavegameEffectStartingID): the id of the next effect made.
    pub next_effect_id: i32,
    /// The last id of the world database's group 0 (SavegameWorldDBLastID): where the game numbered the
    /// objects it made, so the next is one more.
    pub last_object_id: u32,
    /// The AI master's queue: the events still to come, by the world timer.
    #[serde(default)]
    pub events: Vec<SavedEvent>,
}

impl Save {
    /// A save made of its parts, with no file behind it (Paragon's own saves: Paragon's `capture.rs`).
    pub fn from_parts(
        campaign: SavedCampaign,
        hero: SavedCreature,
        party: SavedParty,
        areas: Vec<SavedArea>,
        area_tags: Vec<String>,
        seconds_played: i32,
        last_object_id: u32,
    ) -> Self {
        Self {
            file: None,
            areas,
            campaign,
            hero,
            party,
            seconds_played,
            build: 0,
            area_tags,
            world_timer: (0, 0),
            events: Vec::new(),
            next_effect_id: 0,
            last_object_id,
        }
    }

    /// A save's `.das` file.
    pub fn open(path: &Path) -> Result<Self> {
        let bytes = std::fs::read(path).map_err(|e| crate::Error(format!("{}: {e}", path.display())))?;
        Self::parse(&bytes)
    }

    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let file = Gff4::parse(bytes)?;
        let root = file.root().ok_or_else(crate::last_error)?;
        let campaign = root
            .child(l::SAVEGAME_CAMPAIGN)
            .ok_or_else(|| crate::Error("no SavegameCampaign".to_owned()))?;
        let journal = campaign.child(l::SAVEGAME_JOURNAL);
        let actions = campaign.child(l::SAVEGAME_PLOT_ACTIONS);
        let campaign = SavedCampaign {
            id: campaign.int(l::OBJECT_ID).unwrap_or(0) as u32,
            resource: campaign.string(l::SAVEGAME_CAMPAIGN_RESOURCE).unwrap_or_default(),
            vars: vars(&campaign),
            entry_area: campaign.string(l::CAMPAIGN_CIFENTRY_AREA).unwrap_or_default(),
            entry_area_list: campaign.string(l::CAMPAIGN_CIFENTRY_AREA_LIST).unwrap_or_default(),
            entry_position: vec3(&campaign, l::CAMPAIGN_CIFENTRY_POSITION),
            entry_orientation: vec3(&campaign, l::CAMPAIGN_CIFENTRY_ORIENTATION),
            groups: campaign
                .list(l::SAVEGAME_GROUP_LIST)
                .iter()
                .map(|g| {
                    (
                        int(g, l::SAVEGAME_GROUP_ID),
                        g.numbers(l::SAVEGAME_GROUP_HOSTILES)
                            .into_iter()
                            .map(|v| v as i32)
                            .collect(),
                    )
                })
                .collect(),
            journal_active: journal
                .as_ref()
                .map(|j| quests(j, l::SAVEGAME_JOURNAL_ACTIVE_LIST))
                .unwrap_or_default(),
            journal_completed: journal
                .as_ref()
                .map(|j| quests(j, l::SAVEGAME_JOURNAL_COMPLETE_LIST))
                .unwrap_or_default(),
            journal_marked: journal
                .as_ref()
                .and_then(|j| j.string(l::SAVEGAME_JOURNAL_RES_REF))
                .unwrap_or_default(),
            plot_destinations: journal
                .as_ref()
                .map(|j| {
                    j.list(l::SAVEGAME_JOURNAL_PLOT_DESTINATION_LIST)
                        .iter()
                        .map(|d| {
                            (
                                d.string(l::SAVEGAME_JOURNAL_PLOT_DESTINATION_TAG).unwrap_or_default(),
                                d.strings(l::SAVEGAME_JOURNAL_PLOT_DESTINATION_GUID_LIST),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default(),
            plot_actions: actions
                .as_ref()
                .map(|a| {
                    a.list(l::SAVEGAME_PLOT_ACTIONS_LIST)
                        .iter()
                        .map(|p| {
                            [
                                int(p, l::SAVEGAME_PLOT_ACTION_ID),
                                int(p, l::SAVEGAME_PLOT_ACTION_STATE),
                                p.int(l::SAVEGAME_PLOT_ACTION_COUNT).unwrap_or(-1) as i32,
                                int(p, l::SAVEGAME_PLOT_ACTION_UPDATED),
                            ]
                        })
                        .collect()
                })
                .unwrap_or_default(),
            plot_actions_enabled: actions
                .as_ref()
                .is_some_and(|a| flag(a, l::SAVEGAME_PLOT_ACTIONS_ENABLED)),
            world_map: campaign
                .child(l::SAVEGAME_WORLDMAP)
                .and_then(|w| w.string(l::SAVEGAME_WORLDMAP_PRIMARY_MAP))
                .unwrap_or_default(),
            world_map_gui: campaign
                .child(l::SAVEGAME_WORLDMAP)
                .map_or(0, |w| int(&w, l::SAVEGAME_WORLDMAP_GUISTATUS)),
            world_map_pins: campaign
                .child(l::SAVEGAME_WORLDMAP)
                .map(|w| {
                    w.list(l::SAVEGAME_WORLDMAP_MAP_LIST)
                        .iter()
                        .flat_map(|m| {
                            let map = m.string(l::SAVEGAME_WORLDMAP_MAP_TAG).unwrap_or_default();
                            m.list(l::SAVEGAME_WORLDMAP_MAP_PIN_LIST)
                                .iter()
                                .map(|p| {
                                    (
                                        map.clone(),
                                        p.string(l::SAVEGAME_WORLDMAP_MAP_PIN_TAG).unwrap_or_default(),
                                        int(p, l::SAVEGAME_WORLDMAP_MAP_PIN_STATE),
                                    )
                                })
                                .collect::<Vec<_>>()
                        })
                        .collect()
                })
                .unwrap_or_default(),
        };
        let player = root.child(l::SAVEGAME_PLAYERCHAR);
        let hero = player
            .as_ref()
            .and_then(|p| p.child(l::SAVEGAME_PLAYER_CHAR_CHAR))
            .map(|c| creature(&c))
            .ok_or_else(|| crate::Error("no SavegamePlayerCharChar".to_owned()))?;
        let party_node = root.child(l::SAVEGAME_PARTY_LIST);
        let party = party_node
            .map(|p| SavedParty {
                id: p.int(l::OBJECT_ID).unwrap_or(0) as u32,
                pool: p.list(l::SAVEGAME_PARTY_POOL_MEMBERS).iter().map(creature).collect(),
                backpack: items(&p, l::SAVEGAME_BACKPACK),
                plot_items: items(&p, l::SAVEGAME_PLOT_ITEMS),
                money: int(&p, l::SAVEGAME_MONEY),
                max_items: int(&p, l::SAVEGAME_MAX_ITEMS),
                recipes: p
                    .numbers(l::SAVEGAME_CRAFTING_RECIPE_LIST)
                    .into_iter()
                    .map(|v| v as i32)
                    .collect(),
                selected: p.int(l::SAVEGAME_SELECTED_CHARACTER).unwrap_or(0) as u32,
                leader: p.int(l::SAVEGAME_PARTY_LEADER).unwrap_or(0) as u32,
                approval: p
                    .list(l::SAVEGAME_PARTY_APPROVAL_LIST)
                    .iter()
                    .map(|a| {
                        (
                            int(a, l::SAVEGAME_PARTY_APPROVAL_ID),
                            int(a, l::SAVEGAME_PARTY_APPROVAL_LEVEL),
                        )
                    })
                    .collect(),
                hold_positions: flag(&p, l::SAVEGAME_PARTY_HOLD_POSITIONS),
                run_in_drive_mode: flag(&p, l::SAVEGAME_PARTY_RUN_IN_DRIVE_MODE),
                quickbar_locked: flag(&p, l::SAVEGAME_PARTY_QUICKBAR_LOCKED),
                auto_level_default: flag(&p, l::SAVEGAME_PARTY_AUTO_LEVEL_DEFAULT),
                plots: p
                    .child(l::SAVEGAME_PLOT_MANAGER)
                    .map(|m| {
                        m.list(l::SAVEGAME_PLOT_LIST)
                            .iter()
                            .filter_map(|e| {
                                Some(SavedPlot {
                                    guid: e.string(l::SAVEGAME_PLOT_GUID)?,
                                    words: [
                                        e.int(l::SAVEGAME_PLOT_FLAGS1).unwrap_or(0) as u32,
                                        e.int(l::SAVEGAME_PLOT_FLAGS2).unwrap_or(0) as u32,
                                        e.int(l::SAVEGAME_PLOT_FLAGS3).unwrap_or(0) as u32,
                                        e.int(l::SAVEGAME_PLOT_FLAGS4).unwrap_or(0) as u32,
                                    ],
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                seen_lines: p.numbers(l::SAVEGAME_PARTY_SEEN_LINES),
            })
            .unwrap_or_default();
        let area_tags = root
            .list(l::SAVEGAME_AREA_LIST)
            .iter()
            .map(|a| a.string(l::TAG).unwrap_or_default())
            .collect();
        Ok(Self {
            seconds_played: player.as_ref().map_or(0, |p| int(p, l::SAVEGAME_PLAYER_TIME_PLAYED)),
            build: root
                .child(l::SAVEGAME_VERSION)
                .map_or(0, |v| v.int(l::SAVEGAME_BUILD_NUMBER).unwrap_or(0) as i32),
            world_timer: root
                .child(l::SAVEGAME_GAME_STATE)
                .and_then(|g| g.child(l::SAVEGAME_WORLD_TIMER))
                .map_or((0, 0), |t| {
                    (
                        int(&t, l::SAVEGAME_WORLD_TIMER_DAY),
                        int(&t, l::SAVEGAME_WORLD_TIMER_TIME),
                    )
                }),
            next_effect_id: root
                .child(l::SAVEGAME_GAME_STATE)
                .map_or(0, |g| int(&g, l::SAVEGAME_EFFECT_STARTING_ID)),
            last_object_id: root
                .list(l::SAVEGAME_WORLD_DATABASE)
                .iter()
                .find(|g| int(g, l::SAVEGAME_WORLD_DBIDGROUP) == 0)
                .map_or(0, |g| g.int(l::SAVEGAME_WORLD_DBLAST_ID).unwrap_or(0) as u32),
            events: root
                .child(l::SAVEGAME_GAME_STATE)
                .and_then(|g| g.child(l::SAVEGAME_AIMASTER))
                .map(|ai| ai.list(l::SAVEGAME_EVENT_QUEUE).iter().map(event_of).collect())
                .unwrap_or_default(),
            file: Some(file),
            areas: Vec::new(),
            campaign,
            hero,
            party,
            area_tags,
        })
    }

    /// The area the save keeps under a tag, read whole; none if it keeps none.
    pub fn area(&self, tag: &str) -> Option<SavedArea> {
        if let Some(a) = self.areas.iter().find(|a| a.tag.eq_ignore_ascii_case(tag)) {
            return Some(a.clone());
        }
        let root = self.file.as_ref()?.root()?;
        root.list(l::SAVEGAME_AREA_LIST)
            .iter()
            .find(|a| a.string(l::TAG).is_some_and(|t| t.eq_ignore_ascii_case(tag)))
            .map(area)
    }
}

/// A character's saves under the profile (`<documents>\BioWare\Dragon Age\Characters\<name>\Saves\<slot>`):
/// the slot's folder for a character and a slot name such as `Slot_4` or `AutoSave_1`.
pub fn slot_folder(characters: &Path, character: &str, slot: &str) -> std::path::PathBuf {
    characters.join(character).join("Saves").join(slot)
}

/// The `.das` of a slot's folder (its name is the save's, `savegame` for an autosave).
pub fn slot_file(folder: &Path) -> Option<std::path::PathBuf> {
    std::fs::read_dir(folder)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("das")))
}

/// The folders a profile keeps its characters in, `Documents\BioWare\Dragon Age\Characters`, found as
/// the interface finds DragonAge.ini: PARAGON_DOCUMENTS (the `Dragon Age` folder), else the user
/// profile's Documents and its OneDrive's. Only those that exist.
pub fn characters_dirs() -> Vec<std::path::PathBuf> {
    let mut roots: Vec<std::path::PathBuf> = std::env::var_os("PARAGON_DOCUMENTS")
        .map(Into::into)
        .into_iter()
        .collect();
    if let Some(home) = std::env::var_os("USERPROFILE").map(std::path::PathBuf::from) {
        for base in [home.join("Documents"), home.join("OneDrive").join("Documents")] {
            roots.push(base.join("BioWare").join("Dragon Age"));
        }
    }
    roots
        .into_iter()
        .map(|r| r.join("Characters"))
        .filter(|r| r.is_dir())
        .collect()
}

/// The `.das` of a saved game named `<character>/<slot>` (`Hero/Slot_4`, `Hero/AutoSave_1`) in the profile.
pub fn find_save(name: &str) -> Option<std::path::PathBuf> {
    let (character, slot) = name.split_once(['/', '\\'])?;
    characters_dirs()
        .into_iter()
        .find_map(|dir| slot_file(&slot_folder(&dir, character, slot)))
}
