//! A creature as a save keeps it: the hero (`CRP1`, the PLYR's 16208), a member of the party's pool (`CRL1`) or one an
//! area keeps (`CRE1`). One reader for the three; a field a struct's template lacks is none.
//!
//! The engine loads the creature's whole template (`.utc`, 0x006ABDC0) and lays the save over it
//! (`CCCreature::LoadFromStruct` 0x006BE980, after `CCObject::LoadFromStruct` 0x00698ED0), so a field that is none
//! keeps the template's value. Its order, which this file's reading follows: the object's fields (position,
//! orientation, looping animation, effects, active, immortal, plot, variables, event script, name, tag, team,
//! interaction radius, commands, action queue); importance (16263, kept only where present and not unset, else -1); the
//! party fields (16203 the follower state, 1 and 7 joining the party; 16279; 16280 to 16282 together, the follow flag 1
//! where absent); the stats (16209, only where the template's Combatant flag +0xBD4 is 0: the writer saves combatants'
//! stats only); tactics (16822, only where 16821 is not 0); group, stealth, plot giver, items scaled, trackable, race,
//! interactive, controllable, class ranks; equipment (16218, 16219), backpack (16210, 16211, 16212); body bag, rank;
//! appearance; sound set and the hero's portrait; roam centre and radius, pool name and availability,
//! no-permanent-death and time since death, each of those last five only where present and not unset
//! (CCCreature.cpp:13514-13550). The hero's morph (16950) is read by the model builder (0x006C0DE0), not by the
//! restore.

use super::effect::{SavedCommand, SavedEffect, SavedSubaction, action_queue, commands, effects};
use super::fields;
use super::item::{SavedItem, items_if_present};
use super::labels as l;
use super::variables::{self, Var};
use crate::gff4::Struct;

/// One of a creature's properties (`SMPL`, `ATTR` or `DPLT`), keyed by its row of properties.gda: the engine restores
/// it into the property of that row (0x00795E30), whose class decides which fields are read, the struct's label never
/// consulted. A field the struct lacks keeps the property's value.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct Stat {
    /// SavegameStatIndex (16353): the row of properties.gda; in the heroic party list (16352) the id less 2000.
    pub property: i32,
    pub base: Option<f32>,
    pub modifier: Option<f32>,
    /// A depletable's current value (health, mana, stamina).
    pub current: Option<f32>,
    /// A depletable's regeneration out of combat and in it (16304, 16303).
    pub regen: Option<i32>,
    pub combat_regen: Option<i32>,
}

impl Stat {
    fn read(s: &Struct<'_>) -> Self {
        Self {
            property: i32::from(fields::word(s, l::STAT_PROPERTY_INDEX).unwrap_or(0)),
            base: fields::float(s, l::STAT_PROPERTY_BASE),
            modifier: fields::float(s, l::STAT_PROPERTY_MODIFIER),
            current: fields::float(s, l::STAT_PROPERTY_CURRENT),
            regen: fields::int(s, l::STAT_PROPERTY_REGEN),
            combat_regen: fields::int(s, l::STAT_PROPERTY_COM_REGEN),
        }
    }
}

/// A quick bar's slot (`CQS1`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct Quickslot {
    pub ability: i32,
    /// The item it is used from, by tag and template; empty for none.
    pub item_tag: String,
    pub template: String,
    /// SavegameQuickslotNumber (16331), the bar's key; none for a slot without one, which the load (0x0062C3D0) keys by
    /// its index in its list (the game's writer 0x0062B1E0 always writes one).
    pub number: Option<i32>,
    /// The list it was in: 0 for SavegameQuickslots (16308), 1 to 4 for SavegameQuickslots1 to 4 (16313 to 16316).
    pub bar: i32,
}

/// The quick bars' lists, by bar.
const QUICKBARS: [u32; 5] = [
    l::QUICKSLOTS,
    l::QUICKSLOTS1,
    l::QUICKSLOTS2,
    l::QUICKSLOTS3,
    l::QUICKSLOTS4,
];

/// A creature's appearance (`APP1` the hero's, `APL1` a pool member's, `APC1` an area's), read by 0x0074A890: whatever
/// fields the struct has; all none where the creature has no appearance struct.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SavedAppearance {
    /// Its row of apr_base (16321).
    pub kind: Option<i32>,
    pub gender: Option<i32>,
    pub original: Option<i32>,
    pub gore: Option<f32>,
    pub decapitated: Option<bool>,
    /// The heraldry's variations (16326, bytes); the load sets seven slots whatever the list's length.
    pub heraldry: Option<Vec<i32>>,
    /// The hero's morph's name (16328).
    pub morph_name: Option<String>,
}

impl SavedAppearance {
    fn read(s: &Struct<'_>) -> Self {
        Self {
            kind: fields::word(s, l::APPEARANCE_TYPE).map(i32::from),
            gender: fields::byte(s, l::APPEARANCE_GENDER).map(i32::from),
            original: fields::word(s, l::APPEARANCE_ORIGINAL_TYPE).map(i32::from),
            gore: fields::float(s, l::APPEARANCE_GORE),
            decapitated: fields::flag(s, l::APPEARANCE_DECAPITATED),
            heraldry: s.has(l::APPEARANCE_ITEM_HERALDRY_VARIATION).then(|| {
                fields::bytes(s, l::APPEARANCE_ITEM_HERALDRY_VARIATION)
                    .into_iter()
                    .map(i32::from)
                    .collect()
            }),
            morph_name: fields::text(s, l::APPEARANCE_MORPH_NAME),
        }
    }
}

/// The hero's portrait camera (SavegamePlayerPortraitPitch to PositionV, 16332 to 16338): the creature's +0x598 record
/// the portrait is framed by. `CCCreature::ApplySavedPortraitSettings` (0x006ADA50) reads each from the hero's struct
/// only where present and not unset; a field that is none keeps its value.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SavedPortrait {
    pub pitch: Option<f32>,
    pub yaw: Option<f32>,
    pub tint: Option<f32>,
    pub expression: Option<f32>,
    pub distance: Option<f32>,
    pub position_h: Option<f32>,
    pub position_v: Option<f32>,
}

impl SavedPortrait {
    /// A creature's record as `PortraitProperties`' constructor (0x006A9F10) makes it: the distance 0.6 (0x00B0F27C), the
    /// rest 0. `CCCreature::SaveToStruct` (0x006B2470) writes the record whatever it holds, so a hero no save gave a
    /// portrait saves this one.
    pub const CONSTRUCTED: Self = Self {
        pitch: Some(0.0),
        yaw: Some(0.0),
        tint: Some(0.0),
        expression: Some(0.0),
        distance: Some(0.6),
        position_h: Some(0.0),
        position_v: Some(0.0),
    };

    /// The portrait of a creature's struct; none where it holds none of the seven fields.
    fn read(s: &Struct<'_>) -> Option<Self> {
        let f = |label| fields::unset_aware(s, label, fields::float);
        let portrait = Self {
            pitch: f(l::PLAYER_PORTRAIT_PITCH),
            yaw: f(l::PLAYER_PORTRAIT_YAW),
            tint: f(l::PLAYER_PORTRAIT_TINT),
            expression: f(l::PLAYER_PORTRAIT_EXPRESSION),
            distance: f(l::PLAYER_PORTRAIT_DISTANCE),
            position_h: f(l::PLAYER_PORTRAIT_POSITION_H),
            position_v: f(l::PLAYER_PORTRAIT_POSITION_V),
        };
        (portrait != Self::default()).then_some(portrait)
    }
}

/// One row of a party member's tactics (`PTE1`), read by 0x007ADD20. A value the row lacks is the row's default:
/// -1 for the objects, 0 or empty for the rest (DAOLib `TacticEntry`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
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

impl SavedTacticEntry {
    fn read(s: &Struct<'_>) -> Self {
        Self {
            target_object: fields::dword(s, l::TACTIC_ENTRY_TARGET_OBJECT_ID).unwrap_or(super::NO_OBJECT),
            condition_object: fields::dword(s, l::TACTIC_ENTRY_CONDITION_OBJECT_ID).unwrap_or(super::NO_OBJECT),
            enabled: fields::flag(s, l::TACTIC_ENTRY_ENABLED).unwrap_or(false),
            target: fields::byte(s, l::TACTIC_ENTRY_TARGET).unwrap_or(0),
            condition: fields::word(s, l::TACTIC_ENTRY_CONDITION).unwrap_or(0),
            command: fields::int(s, l::TACTIC_ENTRY_COMMAND).unwrap_or(0),
            command_param: fields::int(s, l::TACTIC_ENTRY_COMMAND_PARAM).unwrap_or(0),
            item_tag: fields::text(s, l::TACTIC_ENTRY_COMMAND_ITEM_TAG).unwrap_or_default(),
            item_resref: fields::text(s, l::TACTIC_ENTRY_COMMAND_ITEM_RES_REF).unwrap_or_default(),
        }
    }

    fn list(s: &Struct<'_>) -> Vec<Self> {
        s.map_structs(l::TACTICS_LIST, Self::read)
    }
}

/// A party member's tactics (`PTT1`, 16822), read by 0x007AFBF0: the rows, the preset in use and the custom presets.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SavedTactics {
    pub enabled: bool,
    pub dirty: bool,
    /// 0 none, 1 custom, 2 predefined.
    pub preset_type: u8,
    pub preset_index: u8,
    pub entries: Vec<SavedTacticEntry>,
    /// The predefined presets added (tacticsuserpresets rows).
    pub preset_list: Vec<u8>,
    /// Each custom preset's rows (a `PTL1` of 16836 each).
    pub custom: Vec<Vec<SavedTacticEntry>>,
}

impl SavedTactics {
    fn read(s: &Struct<'_>) -> Self {
        Self {
            enabled: fields::flag(s, l::TACTICS_ENABLED).unwrap_or(false),
            dirty: fields::flag(s, l::TACTICS_DIRTY).unwrap_or(false),
            preset_type: fields::byte(s, l::TACTICS_PRESET_TYPE).unwrap_or(0),
            preset_index: fields::byte(s, l::TACTICS_PRESET_INDEX).unwrap_or(0),
            entries: SavedTacticEntry::list(s),
            preset_list: fields::bytes(s, l::TACTICS_PRESET_LIST),
            custom: s.map_structs(l::TACTICS_CUSTOM_LIST, SavedTacticEntry::list),
        }
    }
}

/// A creature: the hero, a pool member or one an area keeps.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SavedCreature {
    /// SavegameIsPlotGiver (16455): SetPlotGiver's flag, which the map points to.
    pub plot_giver: Option<bool>,
    pub id: Option<u32>,
    pub template: Option<String>,
    pub tag: Option<String>,
    pub position: Option<[f32; 3]>,
    /// A quaternion x, y, z, w.
    pub orientation: Option<[f32; 4]>,
    /// SavegameObjectInteractionRadius (16262), used to place a conversation partner.
    pub interaction_radius: Option<f32>,
    /// SavegameObjectLoopingAnimation (16256): the row its animation handed on to when saved (the base's next row,
    /// +0x140, `CCObject::SaveToStruct` 0x00697EE0 at 0x00697FB2), which `CCObject::LoadFromStruct` (0x00698ED0, a raw
    /// dword at 0x00698FC6) plays again for the hero, a pool member and an area's creature alike: a creature saved
    /// sitting sits.
    pub looping_animation: Option<u32>,
    pub active: Option<bool>,
    /// SavegamePartyMembers (16203): the follower state, GetFollowerState's answer: 0 none, 1 ACTIVE, 2 AVAILABLE,
    /// 3 UNAVAILABLE, 5 SUSPENDED, 7 LOCKEDACTIVE; 1 and 7 are in the party (`SavedCreature::in_party`).
    pub follower_state: Option<i32>,
    pub event_script: Option<String>,
    /// The name's string reference (16255), as the file has it.
    pub name_strref: Option<u32>,
    /// The name's own text, the hero's as typed in character creation; none where the field has none.
    pub name: Option<String>,
    pub immortal: Option<bool>,
    pub plot: Option<bool>,
    pub group: Option<i32>,
    pub team: Option<i32>,
    pub race: Option<i32>,
    pub rank: Option<i32>,
    /// SavegameCreatureImportance (16263): none where absent or unset, which the loader takes as -1.
    pub importance: Option<i32>,
    /// SavegameCreatureNoPermDeath (16480) and TimeSinceDeath (16481, the corpse's clock in ms).
    pub no_perm_death: Option<bool>,
    pub time_since_death: Option<i32>,
    /// SavegameCreatureBodybagId (16600): the body bag its corpse's loot goes to.
    pub body_bag_id: Option<u32>,
    pub stealth: Option<i32>,
    /// SavegameCreatureIsGhost is the low byte of the controller's ghost word.
    pub ghost: Option<u8>,
    pub is_statue: Option<bool>,
    pub treasure_category: Option<i32>,
    pub can_change_equipment: Option<bool>,
    pub show_as_ally_on_map: Option<bool>,
    /// The party's collapsed skill and talent sections, in their saved order.
    pub minimized_skill_headers: Option<Vec<i16>>,
    pub minimized_talent_headers: Option<Vec<i16>>,
    /// SavegameCreatureItemsScaled (16474).
    pub items_scaled: Option<bool>,
    pub can_level_up: Option<i32>,
    pub controllable: Option<bool>,
    pub interactive: Option<bool>,
    pub trackable: Option<bool>,
    /// SavegameNonPartyMembers (16279).
    pub non_party: Option<bool>,
    /// 16280 to 16282, read together where 16280 is present (the follow flag then 1 where 16282 is absent).
    pub follower_substate: Option<i32>,
    pub follower_locked: Option<bool>,
    pub follower_follow: Option<bool>,
    /// SavegameCreatureHeartbeatInterval (16475): the seconds between two EVENT_TYPE_HEARTBEAT2 (+0xC98), 0 for a
    /// creature with no heartbeat. `CCCreature::SaveToStruct` (0x006B2470) writes it wherever the struct has the field,
    /// and `LoadFromStruct` (0x006BE980) reads it at 0x006BF4E5 where the struct has it.
    pub heartbeat_interval: Option<f32>,
    pub roam_radius: Option<f32>,
    pub roam_center: Option<[f32; 3]>,
    pub pool_name: Option<String>,
    /// A pool member's availability (16479), which the loader applies only with a pool name that is not empty.
    pub pool_available: Option<bool>,
    /// Whether the struct has its stats (16209, a `CRS1` or `CPS1`); false for a template whose Combatant flag is set,
    /// whose stats the writer does not save: the template's stay. The lists below are empty then.
    pub has_stats: bool,
    pub spells: Vec<i32>,
    pub talents: Vec<i32>,
    pub skills: Vec<i32>,
    pub modal_abilities: Vec<i32>,
    pub stats: Vec<Stat>,
    pub heroic_stats: Vec<Stat>,
    /// SavegameHeroicPartyStatList (16352): the party-wide properties, kept in the hero's record alone.
    pub heroic_party_stats: Vec<Stat>,
    /// Every bar's slots, the bar in each.
    pub quickslots: Vec<Quickslot>,
    /// Whether the stats are a `CPS1`, a party member's, with the quick bars.
    pub has_quickbar: bool,
    /// The bar shown (SavegameCurentQbar 16317) and its lock (16318).
    pub current_quickbar: Option<i32>,
    pub quickbar_locked: Option<bool>,
    /// SavegameAutoLevelUp (16329, a signed byte): 0 off, 1 on, 2 forced.
    pub auto_level_up: Option<i32>,
    /// The hero's module history (16339) and its overrides (16340): ";"-ended names.
    pub module_names: Option<String>,
    pub module_overrides: Option<String>,
    pub appearance: SavedAppearance,
    /// The equipment's active weapon set (16218).
    pub equipment_set: Option<i32>,
    pub equipment: Option<Vec<SavedItem>>,
    pub backpack: Option<Vec<SavedItem>>,
    pub plot_items: Option<Vec<SavedItem>>,
    pub money: Option<i32>,
    /// The personal inventory of a creature outside the party pool (16226 and 16227).
    pub max_items: Option<i32>,
    pub recipes: Option<Vec<i32>>,
    pub effects: Vec<SavedEffect>,
    pub vars: Vec<Var>,
    /// The hero's head morph (16950): a GFF4 file (MORP) embedded in the save, raw.
    pub morph: Vec<u8>,
    /// SavegamePlayerSoundSet (16951).
    pub sound_set: Option<String>,
    /// SavegameDefaultSoundSet (16952): the set a rebuilt appearance goes back to.
    pub default_sound_set: Option<String>,
    /// Each class and its rank (16464: 16465, 16466).
    pub class_ranks: Option<Vec<(i32, i32)>>,
    pub commands: Vec<SavedCommand>,
    pub current_command: Option<SavedCommand>,
    /// The sub-actions of the command under way: none where the creature has no action queue.
    pub current_subactions: Option<Vec<SavedSubaction>>,
    /// Its tactics, where SavegameTacticsHasTable (16821) is not 0 and the table is there (the load 0x006BE980 reads it
    /// only then, CCCreature.cpp:13300).
    pub tactics: Option<SavedTactics>,
    /// The hero's portrait camera; none for a creature whose struct has none.
    pub portrait: Option<SavedPortrait>,
}

/// The follower states that are in the party: ACTIVE and LOCKEDACTIVE (the load 0x006BE980 makes the creature active
/// for these).
const IN_PARTY_STATES: [i32; 2] = [1, 7];

impl SavedCreature {
    /// In the party at the save: ACTIVE (1) or LOCKEDACTIVE (7).
    pub fn in_party(&self) -> bool {
        self.follower_state.is_some_and(|s| IN_PARTY_STATES.contains(&s))
    }

    pub(super) fn read(s: &Struct<'_>) -> Self {
        let stats = s.child(l::CREATURE_STATS);
        let st = stats.as_ref();
        let numbers = |label| st.map_or_default(|t| fields::ints(t, label));
        let stat_list = |label| st.map_or_default(|t| t.map_structs(label, Stat::read));
        let quickslots: Vec<Quickslot> = st.map_or_default(|t| {
            QUICKBARS
                .iter()
                .zip(0..)
                .flat_map(|(&label, bar)| {
                    t.structs_iter(label).map(move |q| Quickslot {
                        ability: fields::int(&q, l::QUICKSLOT_ABILITY).unwrap_or(0),
                        item_tag: fields::text(&q, l::QUICKSLOT_ITEM_TAG).unwrap_or_default(),
                        template: fields::text(&q, l::QUICKSLOT_TEMPLATE).unwrap_or_default(),
                        number: fields::sbyte(&q, l::QUICKSLOT_NUMBER),
                        bar,
                    })
                })
                .collect()
        });
        let (current_command, current_subactions) = action_queue(s);
        let name = s.tlk_text(l::OBJECT_NAME).filter(|n| !n.is_empty());
        let tactics = fields::byte(s, l::TACTICS_HAS_TABLE)
            .filter(|has| *has != 0)
            .and_then(|_| s.child(l::TACTICS_TABLE))
            .map(|t| SavedTactics::read(&t));
        let set_int = |label| fields::unset_aware(s, label, fields::int);
        let headers = |label| {
            s.has(label).then(|| {
                s.map_structs(label, |h| {
                    fields::word(h, l::CREATURE_ABILITY_HEADER_ID).unwrap_or(0) as i16
                })
            })
        };
        Self {
            plot_giver: fields::flag(s, l::IS_PLOT_GIVER),
            id: fields::dword(s, l::OBJECT_ID),
            template: fields::text(s, l::TEMPLATE_RES_REF),
            tag: fields::text(s, l::OBJECT_TAG),
            position: fields::vec3(s, l::POSITION),
            orientation: fields::quat(s, l::ORIENTATION),
            interaction_radius: fields::float(s, l::OBJECT_INTERACTION_RADIUS),
            looping_animation: fields::dword(s, l::OBJECT_LOOPING_ANIMATION),
            active: fields::flag(s, l::OBJECT_ACTIVE),
            follower_state: fields::sbyte(s, l::PARTY_MEMBERS),
            event_script: fields::text(s, l::OBJECT_EVENT_SCRIPT),
            name_strref: s.tlk(l::OBJECT_NAME).map(|t| t.strref),
            name,
            immortal: fields::flag(s, l::OBJECT_IMMORTAL),
            plot: fields::flag(s, l::OBJECT_PLOT),
            group: fields::int(s, l::GROUP_ID),
            team: fields::int(s, l::TEAM_ID),
            race: fields::byte(s, l::CREATURE_RACE).map(i32::from),
            rank: fields::int(s, l::CREATURE_RANK),
            importance: set_int(l::OBJECT_IMPORTANCE),
            no_perm_death: fields::unset_aware(s, l::CREATURE_NO_PERM_DEATH, fields::flag),
            time_since_death: set_int(l::CREATURE_TIME_SINCE_DEATH),
            body_bag_id: fields::dword(s, l::BODYBAG_ID),
            stealth: fields::byte(s, l::CREATURE_STEALTH).map(i32::from),
            ghost: fields::byte(s, l::CREATURE_IS_GHOST),
            is_statue: fields::flag(s, l::CREATURE_IS_STATUE),
            treasure_category: fields::int(s, l::OBJECT_TREASURE_GROUP),
            can_change_equipment: fields::flag(s, l::CREATURE_CAN_CHANGE_EQUIPMENT),
            show_as_ally_on_map: fields::flag(s, l::CREATURE_SHOW_AS_ALLY_ON_MAP),
            minimized_skill_headers: headers(l::CREATURE_MINIMIZED_SKILL_HEADER_LIST),
            minimized_talent_headers: headers(l::CREATURE_MINIMIZED_TALENT_HEADER_LIST),
            items_scaled: fields::flag(s, l::CREATURE_ITEMS_SCALED),
            can_level_up: fields::sbyte(s, l::CAN_LEVEL_UP),
            controllable: fields::flag(s, l::CREATURE_CONTROLLABLE),
            interactive: fields::flag(s, l::CREATURE_INTERACTIVE),
            trackable: fields::flag(s, l::CREATURE_TRACKABLE),
            non_party: fields::sbyte(s, l::NON_PARTY_MEMBERS).map(|v| v != 0),
            follower_substate: fields::int(s, l::PARTY_MEMBER_SUBSTATE),
            follower_locked: fields::flag(s, l::PARTY_MEMBER_LOCKED),
            follower_follow: fields::flag(s, l::PARTY_MEMBER_FOLLOW),
            heartbeat_interval: fields::float(s, l::CREATURE_HEARTBEAT_INTERVAL),
            roam_radius: fields::unset_aware(s, l::CREATURE_ROAM_RADIUS, fields::float),
            roam_center: fields::unset_aware(s, l::CREATURE_ROAM_CENTER, fields::vec3),
            pool_name: fields::unset_aware(s, l::CREATURE_POOL_NAME, fields::text),
            pool_available: fields::flag(s, l::CREATURE_POOL_AVAILABLE),
            has_stats: stats.is_some(),
            spells: numbers(l::SPELL_LIST),
            talents: numbers(l::TALENT_LIST),
            skills: numbers(l::SKILL_LIST),
            modal_abilities: numbers(l::CREATURE_MODAL_ABILITY_LIST),
            stats: stat_list(l::STAT_LIST),
            heroic_stats: stat_list(l::HEROIC_STAT_LIST),
            heroic_party_stats: stat_list(l::HEROIC_PARTY_STAT_LIST),
            quickslots,
            has_quickbar: st.is_some_and(|t| t.label() == "CPS1"),
            current_quickbar: st.and_then(|t| fields::int(t, l::CURENT_QBAR)),
            quickbar_locked: st.and_then(|t| fields::sbyte(t, l::LOCK_QBAR)).map(|v| v != 0),
            auto_level_up: st.and_then(|t| fields::sbyte(t, l::AUTO_LEVEL_UP)),
            module_names: st.and_then(|t| fields::text(t, l::LABEL_16339)),
            module_overrides: st.and_then(|t| fields::text(t, l::LABEL_16340)),
            appearance: s.child(l::APPEARANCE).map_or_default(|a| SavedAppearance::read(&a)),
            equipment_set: fields::int(s, l::EQUIPMENT_ACTIVE_SET),
            equipment: items_if_present(s, l::EQUIPMENT_ITEMS),
            backpack: items_if_present(s, l::BACKPACK),
            plot_items: items_if_present(s, l::PLOT_ITEMS),
            money: fields::int(s, l::MONEY),
            max_items: fields::int(s, l::MAX_ITEMS),
            recipes: s
                .has(l::CRAFTING_RECIPE_LIST)
                .then(|| fields::ints(s, l::CRAFTING_RECIPE_LIST)),
            effects: effects(s),
            vars: variables::read(s),
            morph: fields::bytes(s, l::PLAYER_MORPH),
            sound_set: fields::text(s, l::PLAYER_SOUND_SET),
            default_sound_set: fields::text(s, l::DEFAULT_SOUND_SET),
            class_ranks: s.has(l::CREATURE_CLASS_RANK_LIST).then(|| {
                s.map_structs(l::CREATURE_CLASS_RANK_LIST, |r| {
                    (
                        fields::int(r, l::CREATURE_CLASS_ID).unwrap_or(0),
                        fields::int(r, l::CREATURE_CLASS_RANK).unwrap_or(0),
                    )
                })
            }),
            commands: commands(s),
            current_command,
            current_subactions,
            tactics,
            portrait: SavedPortrait::read(s),
        }
    }
}
