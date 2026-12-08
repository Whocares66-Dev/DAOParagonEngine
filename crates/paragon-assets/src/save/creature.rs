use super::{SavedCommand, SavedEffect, SavedSubaction, SavedTactics, Var};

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
    /// ItemPropertyVFXID (1018): the visual effect each property put on its holder, parallel to `properties`.
    #[serde(default)]
    pub property_vfx: Vec<i32>,
    /// The on-hit property whose visual is shown (SavegameItemCurrentVFXPropertyID 16233 and ...Power 16234), none
    /// where the save lacks them.
    #[serde(default)]
    pub current_vfx: Option<i32>,
    #[serde(default)]
    pub current_vfx_power: Option<i32>,
    /// The item's heraldry byte (field 16237 = 0x3F6D, item +0x46C), none where the save lacks it.
    #[serde(default)]
    pub heraldry: Option<i32>,
}

/// One of a creature's properties (`ATTR`, `DPLT`, `SMPL`): by properties.gda's row.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Stat {
    pub property: i32,
    pub base: f32,
    pub modifier: f32,
    /// A depletable's current value (health, mana, stamina).
    pub current: Option<f32>,
    /// A depletable's regeneration properties out of combat and in it (SavegameStatRegen 16304, SavegameStatComRegen
    /// 16303).
    #[serde(default)]
    pub regen: Option<i32>,
    #[serde(default)]
    pub combat_regen: Option<i32>,
}

/// A quickbar slot (`CQS1`): its ability, the item it is used from (by tag and template, empty for none), its slot
/// (`SavegameQuickslotNumber`, the bar's map key; none for a slot without one, which the load 0x0062C3D0 keys by its
/// index in its list, DAOLib #248; the game's writer 0x0062B1E0 always writes one) and its bar (0 to 4: the list it was
/// in, SavegameQuickslots and SavegameQuickslots1 to 4; the load 0x0062C3D0).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Quickslot {
    pub ability: i32,
    pub item_tag: String,
    pub template: String,
    #[serde(default)]
    pub number: Option<i32>,
    #[serde(default)]
    pub bar: i32,
}

/// A follower state, or a bool as Paragon's first saves wrote it (true ACTIVE).
fn state_or_bool<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<i32, D::Error> {
    #[derive(serde::Deserialize)]
    #[serde(untagged)]
    enum Either {
        State(i32),
        Flag(bool),
    }
    Ok(match <Either as serde::Deserialize>::deserialize(d)? {
        Either::State(s) => s,
        Either::Flag(f) => i32::from(f),
    })
}

impl SavedCreature {
    /// In the party at the save: ACTIVE (1) or LOCKEDACTIVE (7).
    pub fn in_party(&self) -> bool {
        matches!(self.follower_state, 1 | 7)
    }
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
    /// SavegamePartyMembers (16203): the follower state, GetFollowerState's answer (DAOLib SAVE_WRITER.md): 0 none,
    /// 1 ACTIVE, 2 AVAILABLE (the camp's), 3 UNAVAILABLE, 5 SUSPENDED, 7 LOCKEDACTIVE. Only ACTIVE and LOCKEDACTIVE are
    /// in the party (`in_party`); the others are in the pool alone. Paragon saves from before it was a state wrote
    /// `party_member`, a bool, read as ACTIVE or none.
    #[serde(default, alias = "party_member", deserialize_with = "state_or_bool")]
    pub follower_state: i32,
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
    /// Whether the save's struct lacked SavegameCreatureNoPermDeath (0x4060): the creature then keeps its template's
    /// (`CCCreature::LoadFromStruct` 0x006BE980 stores the field only where the struct has it, CCCreature.cpp:13541).
    /// False for a record made here and not loaded from a file: the game's own writer always writes the field.
    #[serde(default)]
    pub no_perm_death_absent: bool,
    /// The same for SavegameCreatureTimeSinceDeath (0x4061), the corpse's clock.
    #[serde(default)]
    pub time_since_death_absent: bool,
    /// SavegameCreatureBodybagId (16600, the creature's +0x790): the body bag its corpse's loot goes to.
    #[serde(default)]
    pub body_bag_id: Option<u32>,
    pub stealth: i32,
    /// SavegameCreatureItemsScaled (16474): the creature's ItemsScaled byte (+0xCC4), which makes a later
    /// `ScaleEquippedItems` at level 0 do nothing (DAOLib dev/ITEMS.md; saved 0x006B2825, loaded 0x006BEDE5).
    #[serde(default)]
    pub items_scaled: bool,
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
    /// A pool member's availability byte (0x405F, the pool object's +0x1C): none where the save has none.
    pub pool_available: Option<bool>,
    /// False where the save has no stats list for it (core's `stats` none: the template's Combatant flag is set, the
    /// writer saves combatants' stats only): the template's stats stay. Not "never active".
    pub has_stats: bool,
    pub spells: Vec<i32>,
    pub talents: Vec<i32>,
    pub skills: Vec<i32>,
    pub modal_abilities: Vec<i32>,
    pub stats: Vec<Stat>,
    pub heroic_stats: Vec<Stat>,
    /// SavegameHeroicPartyStatList (16352): the party-wide properties (ids 2000 and up), one shared set kept in the
    /// hero's record alone; `Stat::property` is the id less 2000.
    #[serde(default)]
    pub heroic_party_stats: Vec<Stat>,
    pub quickslots: Vec<Quickslot>,
    /// Whether it has the quick bars (a `CPS1`: the party's per-member data), the bar shown (SavegameCurentQbar) and
    /// the bar's lock (SavegameLockQbar).
    #[serde(default)]
    pub has_quickbar: bool,
    #[serde(default)]
    pub current_quickbar: i32,
    #[serde(default)]
    pub quickbar_locked: bool,
    /// Its auto level-up (SavegameAutoLevelUp 16329, party data +0x30, read as a signed byte by `LoadQuickbars`
    /// 0x0062C3D0): 0 off, 1 on, 2 forced (the scripts' value for a follower who levels itself). A save of Paragon's
    /// older JSON kept a bool, always false.
    #[serde(deserialize_with = "state_or_bool")]
    pub auto_level_up: i32,
    /// The hero's module history (the party creature's 16339 and 16340, writers `GetModuleListWithCurrent` 0x0062A3B0
    /// and `GetModuleOverrideListWithCurrent` 0x0062A560): ";"-ended names, "" where the creature has none. An imported
    /// hero brings the modules it has played; a write adds the current one to the first.
    #[serde(default)]
    pub module_names: String,
    #[serde(default)]
    pub module_overrides: String,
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
    /// The commands queued (SavegameCommandList) and the one under way (the action queue's current command).
    #[serde(default)]
    pub commands: Vec<SavedCommand>,
    #[serde(default)]
    pub current_command: Option<SavedCommand>,
    /// The sub-actions of the command under way: none where the save has no action queue struct (a save of Paragon's
    /// own does not keep them), a list, perhaps empty, where it has.
    #[serde(default)]
    pub current_subactions: Option<Vec<SavedSubaction>>,
    /// Its tactics, where the save has a table (SavegameTacticsHasTable).
    #[serde(default)]
    pub tactics: Option<SavedTactics>,
    /// The hero's portrait camera (SavegamePlayerPortrait*): none where the save has none, and for every other
    /// creature.
    #[serde(default)]
    pub portrait: Option<SavedPortrait>,
    /// SavegameObjectLoopingAnimation (16256, 0x3F80): the row its animation hands on to when saved (its next
    /// animation, +0x140, written by `CCObject::SaveToStruct` 0x00697EE0 at 0x00697FB2), which
    /// `CCObject::LoadFromStruct` (0x00698ED0) plays again: a creature saved sitting sits (#566). paragon-formats'
    /// reader gives it for the hero, the pool and an area's creatures alike, Paragon's capture gives it from the
    /// creature's body, and its write lays it over the file (paragon-data's `write_looping_animations`, #571: DAOLib's
    /// typed writer does not carry it). None where the struct has no such field and in a record of Paragon's own model
    /// from before it was kept.
    #[serde(default)]
    pub looping_animation: Option<u32>,
}

/// The hero's portrait camera as the save keeps it (SavegamePlayerPortraitPitch to PositionV, 16332 to 16338), the
/// creature's +0x598 record PortraitRenderer::Render (0x007F46E0) frames the hero by.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedPortrait {
    pub pitch: f32,
    pub yaw: f32,
    pub tint: f32,
    pub expression: f32,
    pub distance: f32,
    pub position_h: f32,
    pub position_v: f32,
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
