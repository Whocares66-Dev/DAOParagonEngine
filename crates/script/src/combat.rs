//! Script functions of a creature in a fight (dev/plan.md, workstream 3): its health, mana and
//! stamina and its other properties, its threat table, what it perceives, its cooldowns and
//! abilities, its tactics, its weapons and its body. Combat itself is not played yet: no attack is
//! made, no ring of melee kept, no body bag dropped, and the functions that would read them answer
//! as for a creature out of a fight.

use std::collections::{BTreeMap, HashMap};

use crate::functions::Functions;
use crate::machine::Machine;
use crate::value::{OBJECT_INVALID, Value};
use crate::world::{ObjectType, World};

pub(crate) use crate::properties::{BASE, CURRENT, TOTAL};

/// script.ldf's `PROPERTY_DEPLETABLE_HEALTH` and `PROPERTY_DEPLETABLE_MANA_STAMINA` (a creature
/// has mana or stamina by its class, one property for both).
pub(crate) const HEALTH: i32 = 7;
pub(crate) const MANA_STAMINA: i32 = 8;

/// How far `TriggerPerception` sees, on the ground (0x006A2BB0's double 60.0 at 0x00B03BF8; its doc comment: "the
/// visual radius (about 60m)").
const VISUAL_RADIUS: f32 = 60.0;

/// The int[] and object[] type bytes.
const INTS: u8 = 0x40;
const OBJECTS: u8 = 0x43;

/// One of a creature's tactics: a `PartyTacticEntry` (0x160 bytes, ctor 0x007AD310; DAOLib dev/PARTY.md), saved as a
/// PTE1. `SetTacticEntry` writes the first five; the screen writes those, the objects and `command_item`; the item
/// refresh ([`refresh_tactic_items`], 0x007ACDF0) copies the item's tag and resref from `command_item`.
#[derive(Clone, Debug, PartialEq)]
pub struct Tactic {
    /// `Enabled` +0x58, `Target` +0x68, `Condition` +0x88, `Command` +0xA8, `CommandParam` +0xB8.
    pub enabled: bool,
    pub target_type: i32,
    pub condition: i32,
    pub command: i32,
    pub param: i32,
    /// `TargetID` +0x78 and `ConditionID` +0x98, the objects a per-follower tactic names: written by the screen and a
    /// save's load (`SetTacticEntry` sets neither: GetTacticTargetObject, GetTacticConditionObject).
    pub target_object: Option<u32>,
    pub condition_object: Option<u32>,
    /// `CommandItem` +0xC8: the id of the item a Use Item (7) row uses, OBJECT_INVALID for none (the ctor's -1). The
    /// screen writes it; a save does not keep it (PTE1 has no field), so a loaded row has none until the screen picks one.
    pub command_item: u32,
    /// The item's tag (+0x128, `GetTacticCommandItemTag`) and resref (+0x144), saved (16837, 16838): copied from
    /// `command_item` by the refresh, kept when the item is gone.
    pub item_tag: String,
    pub item_resref: String,
}

impl Default for Tactic {
    /// A new entry (0x007AD310): on (its last write, `Enabled` 1), the rest 0, `CommandItem` -1, the strings empty.
    fn default() -> Self {
        Tactic {
            enabled: true,
            target_type: 0,
            condition: 0,
            command: 0,
            param: 0,
            target_object: None,
            condition_object: None,
            command_item: OBJECT_INVALID,
            item_tag: String::new(),
            item_resref: String::new(),
        }
    }
}

/// Table 141's Use Item command.
pub const TACTIC_USE_ITEM: i32 = 7;

impl Tactic {
    /// An entry's reset (0x007ABEC0, from `SetTacticPresetID` and `LoadPreset` "Off"): `Enabled` 1, `Target`,
    /// `Condition`, `Command` and `CommandParam` 0, `CommandItem` -1, `ItemName`, `ItemIcon` and the item's tag (+0x128)
    /// and resref (+0x144) emptied. `TargetID` and `ConditionID` are not written.
    pub fn reset(&mut self) {
        *self = Tactic {
            target_object: self.target_object,
            condition_object: self.condition_object,
            ..Tactic::default()
        };
    }
}

/// `RefreshTacticsData` (0x007AD170): the item refresh 0x007ACDF0 of each of a creature's rows (0x007AD070). A Use Item
/// row with an item: the item found by its id (0x005D5870) gives the row its tag (item +0xB8), its resref (+0x1CC) and,
/// as `CommandParam`, its ability (+0x660); the item gone, `CommandItem` becomes -1 and the tag and resref stay. A Use
/// Item row with no item keeps its strings (with the message's flag the exe looks its name and icon up by the resref,
/// 0x007532E0: the screen's to show). Any other row: `CommandItem` -1 and the strings emptied. The name and the icon
/// (+0xD8, +0x100) are the screen's, from the item or the resref. False for a creature with no tactics object.
pub fn refresh_tactic_items(world: &mut World, o: u32) -> bool {
    if !crate::party::in_pool(world, o) {
        return false;
    }
    let Some(mut rows) = world.get(o).map(|c| c.creature.tactics.clone()) else {
        return false;
    };
    for t in rows.values_mut() {
        if t.command != TACTIC_USE_ITEM {
            t.command_item = OBJECT_INVALID;
            t.item_tag.clear();
            t.item_resref.clear();
        } else if t.command_item != OBJECT_INVALID {
            match world.get(t.command_item).filter(|i| i.kind == ObjectType::Item) {
                Some(i) => {
                    t.item_tag = i.tag.clone();
                    t.item_resref = i.resref.clone();
                    t.param = i.item.as_ref().map_or(0, |d| d.ability);
                }
                None => t.command_item = OBJECT_INVALID,
            }
        }
    }
    if let Some(c) = world.get_mut(o) {
        c.creature.tactics = rows;
    }
    true
}

/// A creature's tactics as the exe's `PartyTactics` keeps them and a save writes them (PTT1; DAOLib dev/PARTY.md,
/// "Tactics: the engine's share"): `restore_tactics` puts them back, `tactics_of` reads them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TacticsData {
    pub enabled: bool,
    pub dirty: bool,
    /// 0 none, 1 custom, 2 predefined.
    pub preset_type: u8,
    pub preset_index: u8,
    pub entries: Vec<Tactic>,
    pub presets: Vec<i32>,
    pub custom: Vec<Vec<Tactic>>,
}

/// The custom preset slots a new `PartyTactics` has (`NumCustomSlots`, resized at 0x007B1625).
const CUSTOM_SLOTS: usize = 3;

/// A creature's tactics, as the exe has them: none unless it is in the party's pool.
pub fn tactics_of(world: &World, o: u32) -> Option<TacticsData> {
    if !crate::party::in_pool(world, o) {
        return None;
    }
    let c = &world.get(o)?.creature;
    Some(TacticsData {
        enabled: !c.party_ai_off,
        dirty: c.tactic_dirty,
        preset_type: c.tactic_preset_type,
        preset_index: c.tactic_preset_index,
        entries: (1..=c.num_tactics)
            .map(|i| c.tactics.get(&i).cloned().unwrap_or_default())
            .collect(),
        presets: c.tactic_presets.clone(),
        custom: c.tactic_custom.clone(),
    })
}

/// A saved game's load puts a party member's tactics back (`PartyTactics::Load`, 0x007AFBF0, from the creature's
/// restore 0x006BE980 when SavegameTacticsHasTable is set): its rules replace the template's, not merged
/// (DAOLib dev/SAVES.md). A creature outside the pool has no tactics object and is left alone: false.
pub fn restore_tactics(world: &mut World, o: u32, t: TacticsData) -> bool {
    if !crate::party::in_pool(world, o) {
        return false;
    }
    let Some(obj) = world.get_mut(o) else { return false };
    let c = &mut obj.creature;
    fresh_tactics(c);
    c.party_ai_off = !t.enabled;
    c.tactic_dirty = t.dirty;
    c.tactic_preset_type = t.preset_type;
    c.tactic_preset_index = t.preset_index;
    c.num_tactics = t.entries.len() as i32;
    c.tactics = t
        .entries
        .into_iter()
        .enumerate()
        .map(|(i, e)| (i as i32 + 1, e))
        .collect();
    c.tactic_presets = t.presets;
    c.tactic_custom = t.custom;
    true
}

/// script.ldf's `EVENT_TYPE_LOAD_TACTICS_PRESET`.
const LOAD_TACTICS_PRESET: i32 = 83;

/// #34: the rows a new tactics object has (`PartyTactics`' ctor 0x007B1120 resizes its list to 4,
/// 0x007B162E; DAOLib dev/PARTY.md, "Tactics: the engine's share").
pub const TACTICS_AT_FIRST: i32 = 4;

/// #34: a creature's tactics as a new `PartyTactics` has them (0x007B1120): 4 rows, on (`Enabled`
/// 1), no presets. A creature gets one when it enters the party's follower map (0x0063A100, in
/// 0x0063A020) and loses it when its entry is erased (0x006A3710 from 0x0063B8B0); party.rs makes
/// and drops it with the pool.
pub(crate) fn fresh_tactics(c: &mut CreatureData) {
    c.tactics.clear();
    c.num_tactics = TACTICS_AT_FIRST;
    // PresetType 1 (custom), PresetIndex 0 and Dirty 1: the constructor's (DAOLib dev/PARTY.md).
    c.tactic_preset_type = 1;
    c.tactic_preset_index = 0;
    c.tactic_dirty = true;
    c.tactic_presets.clear();
    c.tactic_custom = vec![Vec::new(); CUSTOM_SLOTS];
    c.party_ai_off = false;
}

impl CreatureData {
    /// What GetTacticPresetID answers (0x00651650): `PresetIdList[PresetIndex]` only if PresetType is 2 and the
    /// preset is not dirty, else 0.
    fn tactic_preset(&self) -> i32 {
        if self.tactic_preset_type == 2 && !self.tactic_dirty {
            self.tactic_presets
                .get(usize::from(self.tactic_preset_index))
                .copied()
                .unwrap_or(0)
        } else {
            0
        }
    }
}

/// A creature's cast record as `SetAbilityResult` fills it (the exe's 0x50-byte record behind
/// creature+0xB54: DAOLib dev/script_commands/spells_combat.md).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CastRecord {
    /// Its current command's int 0, the ability (+0).
    pub ability: i32,
    /// The target (+4): the current command's object 0 by `SetAbilityResult`, the effect's object 1 by an effect shown
    /// (`0x006A3B90`); ABILITY_CAST_IMPACT's object 2 and target field.
    pub target: u32,
    /// nResistanceCheckResult (+8), ABILITY_CAST_IMPACT's int 1.
    pub resistance: i32,
    /// The impacts' counter (+0xC): an animation's impact (`0x006AF430`) gives it as int 2 and then adds 1.
    pub hits: i32,
    /// The current command's vector 0 (+0x10), by `SetAbilityResult`: an animation's impact's location 0.
    pub point: [f32; 3],
    /// The current command's object 1, the item (+0x3C), by `SetAbilityResult`: an animation's impact's object 1 for an
    /// item ability.
    pub item: u32,
    /// nProjectileTarget (+0x40); what reads it is not read.
    pub projectile_target: i32,
}

impl CastRecord {
    /// The record as its constructor 0x00696690 and its reset 0x00695420 leave it: +0 0, +4 -1, +8 0x80000000, +0xC 1,
    /// +0x40 0 (the vector 0, the event string empty, the item +0x3C -1; spells_combat.md, "The record's defaults").
    pub const RESET: CastRecord = CastRecord {
        ability: 0,
        target: OBJECT_INVALID,
        resistance: i32::MIN,
        hits: 1,
        point: [0.0; 3],
        item: OBJECT_INVALID,
        projectile_target: 0,
    };
}

impl Default for CastRecord {
    fn default() -> Self {
        Self::RESET
    }
}

/// A threat entry's value to every reader and to the sort: the stored threat (+4, the scripts') plus the proximity
/// bonus (+8, the engine's, rewritten each frame by `decay_threat`) (DAOLib dev/script_commands/threatsystem.md,
/// "The engine's per-frame update").
pub(crate) fn threat_total(e: &(u32, f32, f32)) -> f32 {
    e.1 + e.2
}

/// The creature's property 40 total is the threat the engine takes from every entry each second
/// (`PROPERTY_SIMPLE_THREAT_DECREASE_RATE`, -0.5 by the scripts' `AS_SetCommonStats`); inside 60 m (flat) an enemy
/// adds up to 100 to its entry.
const THREAT_DECREASE_RATE: i32 = 40;
const PROXIMITY_RANGE: f32 = 60.0;
const PROXIMITY_BONUS: f32 = 100.0;

/// The engine's per-frame threat update, 0x00741AC0 (called from 0x006AB620, from `CCCreature::Update` at
/// 0x006BE7EE; DAOLib dev/script_commands/threatsystem.md, "The engine's per-frame update"): for a creature that is
/// alive, is not a non-combatant (`Combatant`, +0xBD4, is 0; byte +0xC94, unread, taken as 0) and is in combat (state
/// non-zero), each entry's stored threat becomes max(threat + ms * 0.001 * rate, 0) (entries at 0 stay), its
/// proximity term becomes 100 * (60 - d) / 60 for the flat distance d to that enemy under 60 (0 otherwise, or if it
/// is not a creature), and the table is sorted again by stored plus proximity, stably (see `sort_threat`).
pub fn decay_threat(f: &mut Functions<'_>, ms: f32) {
    let rows = f.property_rows();
    let world = &mut *f.world;
    for id in world.ids() {
        if world.update_held(id) || world.creature_dead(id) {
            continue;
        }
        let Some(o) = world.get(id) else { continue };
        if o.kind != ObjectType::Creature
            || o.creature.threat.is_empty()
            || o.state.get("combatant").copied().unwrap_or(0) != 0
            || o.state.get("combat_state").copied().unwrap_or(0) == 0
        {
            continue;
        }
        let rate = crate::properties::get(&rows, o, THREAT_DECREASE_RATE, TOTAL);
        let at = o.position;
        let near: Vec<f32> = o
            .creature
            .threat
            .iter()
            .map(|e| {
                world
                    .get(e.0)
                    .filter(|x| x.kind == ObjectType::Creature)
                    .map_or(0.0, |x| {
                        let d = ((x.position[0] - at[0]).powi(2) + (x.position[1] - at[1]).powi(2)).sqrt();
                        if d < PROXIMITY_RANGE {
                            PROXIMITY_BONUS * (PROXIMITY_RANGE - d) / PROXIMITY_RANGE
                        } else {
                            0.0
                        }
                    })
            })
            .collect();
        let Some(o) = world.get_mut(id) else { continue };
        for (e, near) in o.creature.threat.iter_mut().zip(near) {
            e.1 = (e.1 + ms * 0.001 * rate).max(0.0);
            e.2 = near;
        }
        sort_threat(&mut o.creature.threat);
    }
}

/// The table sorted most hated first, as 0x00741920 sorts it: MSVC's `std::sort`, which below 33 entries is the
/// insertion sort 0x00741610 alone, moving an entry before another only when its stored plus proximity is strictly
/// greater; so equal entries keep their order, a stable sort. The table never holds more than 7.
fn sort_threat(table: &mut [(u32, f32, f32)]) {
    table.sort_by(|a, b| threat_total(b).total_cmp(&threat_total(a)));
}

/// An enemy's threat changed, as `UpdateThreatTable` (0x00741D80, DAOLib
/// dev/script_commands/threatsystem.md) changes the table: an entry's threat never below 0; a
/// new enemy appended with its change (at least 0) and no proximity yet, but at 5 entries only if its change is at
/// least the fifth's stored plus proximity; then sorted, most hated (stored plus proximity) first, and, if there were
/// more than 5 before, the entry at the old size's last index erased (the exe's cap, off by one: the table reaches 6,
/// and a 7th newcomer erases the 6th-ranked, not itself).
pub(crate) fn update_threat(table: &mut Vec<(u32, f32, f32)>, enemy: u32, change: f32) {
    let n = table.len();
    match table.iter().rposition(|e| e.0 == enemy) {
        Some(i) => table[i].1 = (table[i].1 + change).max(0.0),
        None if n == 5 && change < threat_total(&table[4]) => return,
        None => table.push((enemy, change.max(0.0), 0.0)),
    }
    sort_threat(table);
    if n > 5 {
        table.remove(n - 1);
    }
}

/// What a creature keeps of a fight and of its party life besides its properties.
#[derive(Clone, Debug, Default)]
pub struct CreatureData {
    /// Its attack target (the combat data's +4, what `GetAttackTarget` reads, 0x00655000): written when an attack command
    /// begins (the start, 0x00742FD0: the command's target, once it names an object; DAOLib
    /// dev/script_commands/commands.md) and put back to none on leaving combat (`CCCreature::SetCombatState`'s leave,
    /// 0x006ABBF0: DAOLib dev/ANIMATION.md). `GetAttackTarget` reads it at 0x00655063 (`[[creature+0xC60]+4]`). Written
    /// at UseAbility's start (0x00744204: `World::ability_target_written`); cleared by the combat record's method
    /// (0x007C3490, called from the creature's update; `[this+4] = -1` at 0x007C34B2 when the target is gone or dead:
    /// `World::validate_attack_targets`) and at UseAbility's end (0x00746D32: `World::ability_target_ended`). Nothing
    /// clears it at an attack's end: it stays through it, so an enemy between two swings still has its target (the AI's
    /// "being attacked by a melee attack" condition reads it).
    pub attack_target: Option<u32>,
    /// Its threat table: each enemy, its stored threat (the entry's +4, the scripts') and its proximity term (+8, the
    /// engine's, `decay_threat`), the most hated (stored plus proximity) first (the AI's
    /// `GetThreatEnemy(oCreature, 0)`: "0 is the most hated"). The one home of both; readers add them.
    pub threat: Vec<(u32, f32, f32)>,
    /// When each ability's cooldown ends (the world's time), by ability and its item's tag.
    pub cooldowns: HashMap<(i32, String), f64>,
    /// Its perception list, in the order perceived (perception.rs, `TriggerPerception`).
    pub perceived: Vec<u32>,
    /// Where its model's crust nodes are, by `MMHNodeCrustHookID`, in the order the model has them (the first of an
    /// id is the node the engine finds, `0x00547D20`), in the game's space: the animated nodes' world positions as
    /// the host last placed them. The host writes them as it writes the creature's place; the melee rings 1 to 9
    /// are centred on them (melee_ring.rs, DAOLib dev/TURN_BASED.md).
    pub crust_nodes: Vec<(i32, [f32; 3])>,
    /// Where its model's node `Prop01` (the right hand) is, in the game's space, as the host last posed it: where a plain
    /// ranged attack's arrow is held and leaves from (0x007E80E0, DAOLib dev/COMBAT.md:149); none where it has no such node.
    pub prop01: Option<[f32; 3]>,
    /// How far its model's node `head` is above the model's own z, as the host last posed it (slot 0x1B0, 0x006A1A30 with 1;
    /// the attack's sight test raises each end by it, 0x0067C750); none with no model or no such node (then 1.75 m).
    pub head: Option<f32>,
    /// Whether each one perceived was hostile when last announced (APPEAR) (perception.rs).
    pub announced: HashMap<u32, bool>,
    /// Those perceived whose hostility a change of group or of group hostility may have changed,
    /// to be announced again at the next perception update (the exe's pending list, +0xC28:
    /// DAOLib dev/script_commands/reaction.md).
    pub pending: Vec<u32>,
    /// How far it perceives newcomers, in metres; 0 for perception.rs's default (the engine's
    /// source of the value is not read). The host sets it.
    pub perception_range: f32,
    /// Its stealth countdown in milliseconds (+0xC38): armed to `STEALTH_CHECK_INTERVAL_MS` when it sees a stealthed
    /// hostile, counted down by each perception update (perception.rs). The stealth flag itself is the creature's
    /// state "stealth" and nothing else.
    pub stealth_countdown_ms: f32,
    /// Its tactics by index, how many it may have, its preset and the presets added it.
    pub tactics: BTreeMap<i32, Tactic>,
    pub num_tactics: i32,
    /// The preset in use as the exe keeps it: its type (0 none, 1 custom, 2 predefined), its index in the list of
    /// presets added, whether the rows were changed since (which makes GetTacticPresetID answer 0), and the custom
    /// presets' rows.
    pub tactic_preset_type: u8,
    pub tactic_preset_index: u8,
    pub tactic_dirty: bool,
    pub tactic_custom: Vec<Vec<Tactic>>,
    pub tactic_presets: Vec<i32>,
    /// #34: its party AI switched off (the tactics' `Enabled` false, +0x5C; party.rs's
    /// `party_ai`).
    pub party_ai_off: bool,
    /// Its appearance before `SetAppearanceType` changed it.
    pub original_appearance: Option<i32>,
    /// Its heartbeat's interval in seconds, while it beats (`InitHeartbeat`). Raising
    /// EVENT_TYPE_HEARTBEAT on it is the host's.
    pub heartbeat: Option<f32>,
    /// Its rank in each class, as `SetClassRank` set it (creature.rs), by class.
    pub class_ranks: HashMap<i32, i32>,
    /// Its attack's record: the swing's results, times and damage effects (attack.rs).
    pub attack: crate::attack::AttackRecord,
    /// Its weapons' trails as `EnableWeaponTrail` last set them (0x006A01B0 keeps the flag at +0xB6D and switches the
    /// trails of its main and off hand weapons, 0x00A676F0); the host draws them (trails.rs).
    pub weapon_trail: bool,
    /// The milliseconds counted toward its next regeneration step (properties.rs).
    pub regenerate_ms: f32,
    /// Its cast record, as `SetAbilityResult` last filled it.
    pub cast: Option<CastRecord>,
    /// Its modal (sustained) abilities switched on, as `Engine_SetModalAbilityGUI` set them
    /// (effect_upkeep_h's upkeep effect does on its apply and its removal); read by
    /// `IsModalAbilityActive`.
    pub modal: std::collections::HashSet<i32>,
    /// The passives applied to its property modifiers, by ability, what each added
    /// (properties.rs, `sync_passives`).
    pub passives: BTreeMap<i32, Vec<(i32, f32)>>,
    /// The weapon condition its conditional passives were last applied for (the stats' +0x1B8:
    /// 1 one weapon, 2 weapon and shield, 4 two-handed, 8 dual melee, 16 ranged or staff, 0xFF
    /// none; properties.rs, `passive_condition`); `None` before the first equip or unequip stands
    /// for the 0xFF the stats' constructor stores (0x0071E940, `mov [esi+0x1b8],0xff` at 0x0071EA8F).
    pub passive_condition: Option<i32>,
    /// Whether `ScaleEquippedItems` has scaled its items (the exe's ItemsScaled, +0xCC4, saved as
    /// SavegameCreatureItemsScaled): a later call with level 0 does nothing (items.rs).
    pub items_scaled: bool,
    /// The corpse decay's state (decay.rs): the milliseconds since death (+0xC88), whether a delay was
    /// set (+0xC8C), whether the decay step has run (+0x794), and the fade's alpha (+0x190) while it runs.
    pub decay: crate::decay::CorpseDecay,
    /// The areas of effect and triggers it stands in (+0xBA8, a `std::vector<unsigned int>`, one record for both): set by
    /// its own crossings (0x006AE100) and by an area of effect's scan (0x007E5950) (aoe.rs); what `IsInAOE` (0x006AE2B0)
    /// and `GetCreaturesInAOE` (0x007E5E60) read.
    pub regions: Vec<u32>,
}

/// The default float answer of the weapon getters' shared handler (0x0066A3B0): -0.1, the
/// constant at 0x00B0839C.
const WEAPON_DEFAULT: f32 = -0.1;

/// An object's property of a value type, as `GetCreatureProperty` answers it, without
/// properties.gda's rows at hand (properties.rs's stand-ins), for tests; the script functions
/// have the rows (`Functions::property`).
#[cfg(test)]
pub(crate) fn property(o: &crate::world::Object, property: i32, kind: i32) -> f32 {
    crate::properties::get(&crate::properties::Rows::new(), o, property, kind)
}

/// The use conditions' talk-table reasons as 0x0071C310 writes them through its third argument (DAOLib
/// dev/script_commands/abilities.md, CanUseConditionedAbility; dev/ABILITIES.md, "Why an ability is greyed").
pub const REASON_RANGED: i32 = 222_425;
pub const REASON_MELEE: i32 = 222_426;
pub const REASON_SHIELD: i32 = 222_427;
pub const REASON_DUAL: i32 = 315_522;
pub const REASON_TWO_HANDED: i32 = 378_484;
pub const REASON_APPEARANCE_GROUP: i32 = 383_166;
pub const REASON_MODE: i32 = 311_941;

/// Why a creature fails an ability's use conditions, as `ScriptBackend::ForScript_CanUseConditionedAbility` 0x0071C310
/// tests them, for CanUseConditionedAbility (819) and for `CanUseAbility` (`kCCCreatureStats_CanUseAbility`, its fourth
/// test; DAOLib dev/ABILITIES.md, "Why an ability is greyed"): those of abi_base's Conditions also in `asked`; none,
/// passed (None). Some is the talk-table reason 0x0071C310 writes (abilities.md: 0x364D9 ranged 222425, 0x364DA melee,
/// 0x364DB shield, 0x4D082 dual, 0x5C674 two-handed, 0x5D8BE group, 0x5D8BF to 0x5D8C1 class, 0x4BE85 mode).
///
/// The weapon bits (melee 0x1, shield 0x2, ranged 0x4, dual weapons 0x40, two-handed 0x80) by the active set's main and
/// off hand items' class (bitm_base `Type`, +0x6E0, ITEMS.md:517: 2 melee, 3 shield, 6 ranged; two-handed is
/// `EquippableSlots == 1`, 0x00A664C0): ranged a ranged main hand, deciding alone; melee a melee weapon in either hand or
/// an empty main hand; shield one in the off hand; dual a melee weapon in each; two-handed a two-handed melee weapon,
/// failing at once. The bits each overwrite one flag, so the last tested decides, with its reason (melee and shield give
/// shield's answer, as read; the order is the bits', abilities.md:8). So Pinning Shot (803, Conditions 4) without a bow
/// is refused by its own row, 222425. The appearance-group bit (0x100): Condition_AppGroup & the appearance row's group
/// (`CCCreatureAppearance::GetRestrictionGroup` 0x0071A210, row +0x9C) must be non-zero (the columns are apr_base's
/// AppearanceRestrictionGroup and abi_base's Condition_AppGroup by name [I: hash 0xC7E5BB24 and the row offset are not
/// matched to them]). The class bits (warrior 0x800, mage 0x200, rogue 0x400), when any is asked, need CurrentClass's
/// (property 27) bit, another class passing; the reason is 0x5D8BF, 0x5D8C0 or 0x5D8C1 [I: which class takes which is
/// not read; given here in the bits' order, mage, rogue, warrior]. The mode bit (0x10): Condition_Mode, when non-zero,
/// must be in the creature's active modal abilities (the +0xF8 vector, `CCCreatureStats::HasActiveModalAbility`
/// 0x0066DD60 called at 0x0071C5F2). The tests in abilities.md's order: weapons, group (0x0071C4BA), class, mode
/// (0x0071C5BC). Behind the target (0x8) the exe does not test (the scripts do).
pub(crate) fn conditions_refusal(
    world: &World,
    data: Option<&dyn crate::game::Data>,
    rows: &crate::properties::Rows,
    o: u32,
    ability: i32,
    asked: i32,
) -> Option<i32> {
    let column = |c: &str| data.and_then(|d| d.m2da_int(1, c, ability, "")).unwrap_or(0);
    let mask = column("Conditions") & asked;
    if mask == 0 {
        return None;
    }
    if mask & 0xC7 != 0 {
        let (main, off, two_handed) = crate::items::hand_types(world, data, o);
        let melee = |t: i32| t == 2;
        let (ok, reason) = if mask & 0x4 != 0 {
            (main == 6, REASON_RANGED)
        } else {
            let mut answer = (true, 0);
            if mask & 0x1 != 0 {
                answer = (melee(main) || melee(off) || main == 0, REASON_MELEE);
            }
            if mask & 0x2 != 0 {
                answer = (off == 3, REASON_SHIELD);
            }
            if mask & 0x40 != 0 {
                answer = (melee(main) && melee(off), REASON_DUAL);
            }
            if mask & 0x80 != 0 {
                if !(melee(main) && two_handed) {
                    return Some(REASON_TWO_HANDED);
                }
                answer = (true, 0);
            }
            answer
        };
        if !ok {
            return Some(reason);
        }
    }
    if mask & 0x100 != 0 {
        let group = world
            .get(o)
            .and_then(|c| data.and_then(|d| d.m2da_int(2, "AppearanceRestrictionGroup", c.appearance, "")))
            .unwrap_or(0);
        if column("Condition_AppGroup") & group == 0 {
            return Some(REASON_APPEARANCE_GROUP);
        }
    }
    // The class bits (0x0071C310's 0xE00 block): the class is property 27's BASE (0x0071B010, slot 5); a warrior
    // (1) without 0x800 is refused 383167 (0x5D8BF), a mage (2) without 0x200 383168 (0x5D8C0), a rogue (3) without
    // 0x400 383169 (0x5D8C1); any other class passes.
    if mask & 0xE00 != 0 {
        let class = world.get(o).map_or(0.0, |c| crate::properties::get(rows, c, 27, BASE)) as i32;
        if let Some(reason) = class_refusal(class, mask) {
            return Some(reason);
        }
    }
    if mask & 0x10 != 0 {
        let mode = column("Condition_Mode");
        if mode != 0 && !world.get(o).is_some_and(|c| c.creature.modal.contains(&mode)) {
            return Some(REASON_MODE);
        }
    }
    None
}

/// The class condition's refusal (`ForScript_CanUseConditionedAbility` 0x0071C310): the warrior's bit is 0x800, the
/// mage's 0x200, the rogue's 0x400, each refused with its own string; another class is never refused.
fn class_refusal(class: i32, mask: i32) -> Option<i32> {
    match class {
        1 if mask & 0x800 == 0 => Some(383_167),
        2 if mask & 0x200 == 0 => Some(383_168),
        3 if mask & 0x400 == 0 => Some(383_169),
        _ => None,
    }
}

/// Whether `a` and `b` are hostile, as the exe's IsObjectHostile (0x0064B900, DAOLib
/// dev/script_commands/reaction.md) answers it: never unless both are creatures; of different
/// groups, where either has a reaction override (SetReactionOverride), hostile if either's is 1
/// exactly; else, and always within one group, their groups' hostility.
pub fn hostile_to(world: &World, a: u32, b: u32) -> bool {
    let (Some(x), Some(y)) = (world.get(a), world.get(b)) else {
        return false;
    };
    if x.kind != ObjectType::Creature || y.kind != ObjectType::Creature {
        return false;
    }
    let group = |o: &crate::world::Object| o.state.get("group").copied().unwrap_or(0);
    let over = |o: &crate::world::Object| o.state.get("reaction_override").copied();
    let (gx, gy) = (group(x), group(y));
    if gx != gy && (over(x).is_some() || over(y).is_some()) {
        return over(x) == Some(1) || over(y) == Some(1);
    }
    world.hostile(gx, gy)
}

impl Functions<'_> {
    /// An object's property as the engine answers it (properties.rs); 0 for no object.
    pub(crate) fn property(&mut self, o: u32, p: i32, kind: i32) -> Option<f32> {
        let rows = self.property_rows();
        self.world.get(o).map(|o| crate::properties::get(&rows, o, p, kind))
    }

    /// Sets an object's property as `SetCreatureProperty` does.
    pub(crate) fn set_property(&mut self, o: u32, p: i32, kind: i32, value: f32) {
        let rows = self.property_rows();
        let was_dead = self.world.creature_dead(o);
        if let Some(x) = self.world.get_mut(o) {
            crate::properties::set(&rows, x, p, kind, value);
        }
        self.revived(o, was_dead);
        self.party_health_edge(o, was_dead);
    }

    /// Adds to an object's property as `UpdateCreatureProperty` does.
    pub(crate) fn update_property(&mut self, o: u32, p: i32, kind: i32, delta: f32) {
        let rows = self.property_rows();
        let was_dead = self.world.creature_dead(o);
        if let Some(x) = self.world.get_mut(o) {
            crate::properties::update(&rows, x, p, kind, delta);
        }
        self.revived(o, was_dead);
        self.party_health_edge(o, was_dead);
    }

    /// The health-change handler's (`0x006BC4B0`) recompute of the party's tracking after a death (0x006BC533) and a
    /// revive (0x006BC5C5), only for a creature whose `IsInParty` byte (+0x504) is set (DAOLib dev/PARTY.md, 4d425e0;
    /// COMBAT.md, "When 0x00631F30 runs"): [`crate::party::in_party`].
    pub(crate) fn party_health_edge(&mut self, o: u32, was_dead: bool) {
        if was_dead != self.world.creature_dead(o) && crate::party::in_party(self.world, o) {
            self.refresh_survival();
        }
    }

    /// A creature whose health went from 0 or less to above 0 has its death effects taken off: the
    /// health-change handler's revive branch (0x006BC4B0, old <= 0 and new > 0) calls the effects
    /// holder's slot 0x54 (SEffectsHolder::vfunction22), which removes every effect of duration
    /// type DEATH (matcher 0x00695400, 6), each with its REMOVE_EFFECT (read in Ghidra, 2026-10-19).
    /// Without it a resurrected creature stayed `IsDying` and its COMMAND_COMPLETE was discarded.
    /// The same branch (0x006BC603-0x006BC631) makes a creature that started dead
    /// (CREATURE_SPAWN_DEAD 1) so no longer (lib-agent-2-spawndead.md, DAOLib dev/COMBAT.md).
    fn revived(&mut self, o: u32, was_dead: bool) {
        if !was_dead || self.world.creature_dead(o) {
            return;
        }
        if let Some(x) = self.world.get_mut(o)
            && x.locals.ints.get(crate::effects::SPAWN_DEAD) == Some(&1)
        {
            x.locals.ints.insert(crate::effects::SPAWN_DEAD.to_owned(), 0);
        }
        let ids: Vec<i32> = self
            .world
            .get(o)
            .map(|x| {
                x.effects
                    .iter()
                    .filter(|e| e.duration_type == crate::effects::DURATION_DEATH && !e.invalid)
                    .map(|e| e.id)
                    .collect()
            })
            .unwrap_or_default();
        for id in ids {
            self.remove_effect(o, id);
        }
    }

    fn creature_data(&self, o: u32) -> Option<&CreatureData> {
        self.world.get(o).map(|o| &o.creature)
    }

    fn creature_data_mut(&mut self, o: u32) -> Option<&mut CreatureData> {
        self.world.get_mut(o).map(|o| &mut o.creature)
    }

    /// A creature's own data; none for any other object (the exe's handlers find the creature
    /// with `GetCreatureById`, null for anything else).
    fn creature_only_mut(&mut self, o: u32) -> Option<&mut CreatureData> {
        self.world
            .get_mut(o)
            .filter(|o| o.kind == ObjectType::Creature)
            .map(|o| &mut o.creature)
    }

    fn is_creature(&self, o: u32) -> bool {
        self.world.get(o).is_some_and(|o| o.kind == ObjectType::Creature)
    }

    /// Whether a creature could take an ability, as `CCCreatureStats` 0x0071BEF0 answers IsAbilityAvailable (DAOLib
    /// dev/script_commands/stats.md, "What 0x0071BEF0 reads"). It reads the GUI ability record found by `GuiAbilityRecords::Find` 0x0062C730 (null:
    /// FALSE), not an abi_base row: +0x168 PrereqAbility (non-zero: the creature has it), +0x178 PrereqLevel (the level,
    /// property 15, at least), +0x188 PrereqAttribute (non-zero: its total at least +0x198 PrereqAttValue): 0x0062C730
    /// reads the columns (hashes 0x04D6C80A, 0xE17EF364, 0xB15C2B51, 0x7CFE85D1) into locals and stores them through
    /// each attribute's slot +0x54 at 0x0062CAFE-0x0062CB54, in that order. And the combat-training test
    /// (0x0071BFA9-0x0071C057): when AbilityType (hash 0xE1A8F4EA) is 1 and the GUIType's guitypes row (table 111) has
    /// CombatTraining, the record's +0x1F8 must be at most the rank (skill 100103 gives 4, 100102 3, 100101 2, 100100 1, else
    /// 0). +0x1F8 is the PrereqAbility tree's depth [C] (DAOLib dev/CHARGEN.md "The trees": 0x0062DB40 writes it at
    /// 0x0062DC4D..54; the depth adds 1 unless the row's GUIType (+0x1B8) is 12, 0x0062DC64, recursing into the children at
    /// 0x0062DCAC; 0x0062E050 starts each AbilityType tree at depth 1, so a root is 1 and the next 2). Whether it has the
    /// ability already is
    /// not asked. The exe's 0 for a creature with no stats+0x1B4 (the party's data, made lazily by `CCCreatureStats::EnsurePartyData` 0x0071CCD0 and tested by
    /// the command's stats getter `CCCreature::GetStats` 0x0069FE20, not by 0x0071BEF0) is not kept: Paragon makes no such record. With no tables
    /// at hand there is no row, so FALSE.
    pub(crate) fn ability_available(&mut self, o: u32, ability: i32) -> bool {
        let Some(d) = self.data else { return false };
        let column = |c: &str| d.m2da_int(1, c, ability, "");
        let Some(kind) = column("AbilityType") else {
            return false;
        };
        let level = self.property(o, 15, TOTAL).unwrap_or(0.0);
        if level < column("PrereqLevel").unwrap_or(0) as f32 {
            return false;
        }
        let has = |w: &World, id: i32| w.get(o).is_some_and(|c| c.abilities.contains(&id));
        let needs = column("PrereqAbility").unwrap_or(0);
        if needs != 0 && !has(self.world, needs) {
            return false;
        }
        let attribute = column("PrereqAttribute").unwrap_or(0);
        if attribute != 0
            && self.property(o, attribute, TOTAL).unwrap_or(0.0) < column("PrereqAttValue").unwrap_or(0) as f32
        {
            return false;
        }
        if kind == 1 {
            let gui = column("GUIType").unwrap_or(0);
            if d.m2da_int(111, "CombatTraining", gui, "").unwrap_or(0) != 0 {
                let rank = (0..4).find(|i| has(self.world, 100_103 - i)).map_or(0, |i| 4 - i);
                if ability_depth(d, ability) > rank {
                    return false;
                }
            }
        }
        true
    }

    /// Whether a creature meets an ability's use conditions, as `ScriptBackend::ForScript_CanUseConditionedAbility`
    /// 0x0071C310 tests them for CanUseConditionedAbility (DAOLib dev/script_commands/abilities.md): [`conditions_refusal`]
    /// passed.
    fn conditions_met(&mut self, o: u32, ability: i32, asked: i32) -> bool {
        let rows = self.property_rows();
        conditions_refusal(self.world, self.data, &rows, o, ability, asked).is_none()
    }

    /// #34: whether a creature has a tactics object (creature +0xC00): only one in the party's
    /// follower map, the pool's (DAOLib dev/PARTY.md: "non-followers have no object: every getter
    /// answers its default, and GetNumTactics answers 0"; a monster runs its package table).
    fn has_tactics(&self, o: u32) -> bool {
        self.is_creature(o) && crate::party::in_pool(self.world, o)
    }

    /// The tactics data of a creature with a tactics object, to change.
    fn tactics_mut(&mut self, o: u32) -> Option<&mut CreatureData> {
        if !self.has_tactics(o) {
            return None;
        }
        self.creature_only_mut(o)
    }

    /// Whether a creature has a tactic at `index`, counted from 1 to its number of tactics (the
    /// exe's entry by index, 0x007ADCF0, takes index - 1 unsigned).
    fn has_tactic(&self, o: u32, index: i32) -> bool {
        self.has_tactics(o)
            && self
                .creature_data(o)
                .is_some_and(|c| (1..=c.num_tactics).contains(&index))
    }

    /// Whether `SetTacticEntry` takes a tactic (0x006615F0, DAOLib dev/script_commands/Party.md, read 2026-10-29 by
    /// lib-agent-2): the FollowerAI column non-zero at the condition's row of TacticsConditions (137), at its
    /// ConditionBase's row of the base conditions (139), at the target type's row of 140 and at the command type's of
    /// 141; then the validity test 0x007B0040 (`tactic_command_valid`), handed the exe's quirks: the base condition's
    /// FollowerAI flag (1 on a write) where the list builders pass its row, the item -1 (0x0066179D), so the item test
    /// never runs, and the ability parameter not compared. With no tables at hand every tactic is taken.
    fn tactic_allowed(&self, o: u32, t: &Tactic) -> bool {
        let Some(d) = self.data else { return true };
        let ai = |table: i32, row: i32| d.m2da_int(table, "FollowerAI", row, "").unwrap_or(0);
        let base = d.m2da_int(137, "ConditionBase", t.condition, "").unwrap_or(0);
        let base_ai = ai(139, base);
        ai(137, t.condition) != 0
            && base_ai != 0
            && ai(140, t.target_type) != 0
            && ai(141, t.command) != 0
            && self.tactic_command_valid(d, o, t.target_type, base_ai, t.command)
    }

    /// The tactics' validity test (0x007B0040 through `CommandsValid` 0x007AFE80, Party.md "The validity test"): the
    /// command type's row (141) needs FollowerAI, and its ValidForTarget AND the target type's (140) Type non-zero; then
    /// by its UseType: 0 valid; 4 valid when the creature's ability list is not empty, or with UseItem the party's
    /// item list; 2 when its modal list is not empty; any other never. `base` is the base condition's row the abilities'
    /// AOE filter reads (139 FilterAOE).
    fn tactic_command_valid(&self, d: &dyn crate::game::Data, o: u32, target: i32, base: i32, command: i32) -> bool {
        let int = |table: i32, column: &str, row: i32| d.m2da_int(table, column, row, "").unwrap_or(0);
        if int(141, "FollowerAI", command) == 0 || int(141, "ValidForTarget", command) & int(140, "Type", target) == 0 {
            return false;
        }
        let ability = |a: i32, column: &str| int(1, column, a);
        // The creature's talents, spells and skills (stats +0x150, +0x160, +0x170; not +0x180's item abilities),
        // by UseType and ShowIntactics: 0x007AED50 for 4, whose TargetType test (0x007AC000's 1, 2 or 4 against 7)
        // every target passes, and AOE_Type when the base condition filters; 0x007AEF50 for 2, the mode's state not
        // tested.
        let abilities = |use_type: i32, filter: bool| {
            self.world.get(o).is_some_and(|c| {
                c.abilities
                    .talents_spells_skills(|a| d.m2da_int(1, "AbilityType", a, ""))
                    .into_iter()
                    .any(|a| {
                        ability(a, "UseType") == use_type
                            && ability(a, "ShowIntactics") != 0
                            && (!filter || ability(a, "AOE_Type") != 0)
                    })
            })
        };
        match int(141, "UseType", command) {
            0 => true,
            4 if int(141, "UseItem", command) != 0 => {
                // 0x007AF6C0: the party inventory's items (party +0x20C; [I] that it walks the backpack without the
                // equipped items, Party.md) whose ability (item +0x660) shows in tactics and has the target type's
                // bit (0x007AC000: Self 1, Enemy 4, any other 2) in its TargetType.
                let bit = match target {
                    1 => 1,
                    3 => 4,
                    _ => 2,
                };
                self.world.backpack(self.world.party()).iter().any(|&i| {
                    self.world.get(i).and_then(|i| i.item.as_ref()).is_some_and(|i| {
                        ability(i.ability, "ShowIntactics") != 0 && ability(i.ability, "TargetType") & bit != 0
                    })
                })
            }
            4 => abilities(4, int(139, "FilterAOE", base) != 0),
            2 => abilities(2, false),
            _ => false,
        }
    }

    /// Whether a creature perceives a hostile, living one.
    /// Whether a creature perceives a hostile (0x006AC230, get_nearest.md): each of its perception
    /// list asked `IsObjectHostile`, with no test of death or activity, so one that died counts
    /// until perception drops it. Nothing is updated.
    fn perceives_hostiles(&self, o: u32) -> bool {
        self.creature_data(o)
            .is_some_and(|c| c.perceived.iter().any(|&p| hostile_to(self.world, o, p)))
    }

    fn tactic(&self, o: u32, index: i32) -> Tactic {
        if !self.has_tactics(o) {
            return Tactic::default();
        }
        self.creature_data(o)
            .and_then(|c| c.tactics.get(&index))
            .cloned()
            .unwrap_or_default()
    }

    /// A combat function by its number (one `arity` lists).
    pub(crate) fn combat_function(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        match command {
            // Properties.
            233 => {
                // GetHealth (0x0065A1E0, the object's slot +0x120; DAOLib
                // dev/script_commands/stats.md): a creature's health's current, truncated; a
                // placeable's health (+0x66C, as SetPlaceableHealth keeps it); a waypoint's slot
                // answers 1; every other object, and no object, -1.
                // IsDead (game.rs) answers from the same slot.
                let o = m.pop_object()?;
                self.property_rows();
                m.push(Value::Int(self.world.health_of(o)));
            }
            236 => {
                // SetMaxHealth (0x0065A330, stats.md): the value sign-extended from its low 16
                // bits. A creature's slot (0x006AB5B0) sets its health's CURRENT, not its maximum
                // (script.ldf's "maximum health" is not what the exe does): within its minimum and
                // its total, the base and modifier untouched. A placeable's (0x00750F70) keeps it as
                // its maximum (+0x670), its health left as it is. Anything else, nothing.
                let o = m.pop_object()?;
                let n = i32::from(m.pop_int()? as i16);
                match self.world.get(o).map(|o| o.kind) {
                    Some(ObjectType::Creature) => self.set_property(o, HEALTH, CURRENT, n as f32),
                    Some(ObjectType::Placeable) => {
                        if let Some(o) = self.world.get_mut(o) {
                            o.state.insert(crate::objects::MAX_HEALTH, n);
                        }
                    }
                    _ => {}
                }
            }
            241 | 245 => {
                // SetCreatureMaxStamina, SetCreatureMaxMana (one handler, 0x0066CE90, stats.md):
                // property 8's SetBase, so the maximum is the value plus WIL's share and the
                // modifier; the current is pulled down to a lower total, not filled to a higher.
                // A creature alone.
                let o = m.pop_object()?;
                let n = m.pop_int()? as f32;
                if self.is_creature(o) {
                    self.set_property(o, MANA_STAMINA, BASE, n);
                }
            }
            242 | 244 | 238 | 240 => {
                // GetCreatureMana, GetCreatureMaxMana, GetCreatureStamina, GetCreatureMaxStamina
                // (0x0066CC30 and 0x0066CDC0, each pair one handler, stats.md): property 8's
                // current or total, truncated, whatever the class; -1 for anything not a creature.
                let o = m.pop_object()?;
                let kind = if command == 242 || command == 238 {
                    CURRENT
                } else {
                    TOTAL
                };
                let v = if self.is_creature(o) {
                    self.property(o, MANA_STAMINA, kind).map_or(0, |v| v as i32)
                } else {
                    -1
                };
                m.push(Value::Int(v));
            }
            243 | 239 => {
                // SetCreatureMana, SetCreatureStamina (one handler, 0x0066CD00, stats.md): property
                // 8's current, within its minimum and its total; a creature alone.
                let o = m.pop_object()?;
                let n = m.pop_int()?;
                if self.is_creature(o) {
                    self.set_property(o, MANA_STAMINA, CURRENT, n as f32);
                }
            }
            741 => {
                // UpdateCreatureProperty: adds to a current or a modifier; the others are not
                // updated (its doc comment).
                let o = m.pop_object()?;
                let p = m.pop_int()?;
                let delta = m.pop_float()?;
                let kind = m.pop_int()?;
                self.update_property(o, p, kind, delta);
            }
            248 => {
                // GetCreatureAttribute (0x0066D0A0 over GetCreatureProperty's helper 0x0066CF60,
                // stats.md): the value truncated; -1 for anything not a creature or a value type
                // outside 1 to 4 (the helper's -1.0).
                let o = m.pop_object()?;
                let p = m.pop_int()?;
                let kind = m.pop_int()?;
                let v = if self.is_creature(o) && (TOTAL..=crate::properties::MODIFIER).contains(&kind) {
                    self.property(o, p, kind).map_or(-1, |v| v as i32)
                } else {
                    -1
                };
                m.push(Value::Int(v));
            }
            333 => {
                // ClearCreatureProperties (0x00795C10 by 0x0066BE50, stats.md): each property of
                // the main list (ids below 1000) given max(Min, 0) within Max as its base and, a
                // depletable, its current, as the template load resets them (so health 1,
                // DamageScale 1, Healing_Effect_Factor 100, not script.ldf's "all else 0"). The
                // modifiers are kept, ids of 1000 and up untouched; no event, no notice. A creature
                // alone.
                let o = m.pop_object()?;
                if let Some(o) = self.world.get_mut(o).filter(|o| o.kind == ObjectType::Creature) {
                    o.properties
                        .retain(|&(p, kind), _| p >= 1000 || kind == crate::properties::MODIFIER);
                }
            }

            // The threat table.
            201 => {
                let o = m.pop_object()?;
                let n = self.creature_data(o).map_or(0, |c| c.threat.len());
                m.push(Value::Int(n as i32));
            }
            200 | 199 => {
                let o = m.pop_object()?;
                let i = usize::try_from(m.pop_int()?).unwrap_or(usize::MAX);
                let entry = self.creature_data(o).and_then(|c| c.threat.get(i)).copied();
                m.push(match command {
                    200 => Value::Object(entry.map_or(OBJECT_INVALID, |e| e.0)),
                    _ => Value::Float(entry.map_or(0.0, |e| threat_total(&e))),
                });
            }
            198 => {
                let o = m.pop_object()?;
                let enemy = m.pop_object()?;
                let v = self
                    .creature_data(o)
                    .and_then(|c| c.threat.iter().find(|e| e.0 == enemy))
                    .map_or(0.0, threat_total);
                m.push(Value::Float(v));
            }
            204 => {
                // UpdateThreatTable (0x00741D80, DAOLib dev/script_commands/threatsystem.md), on a
                // creature alone; the enemy is not checked (an invalid one is an entry too).
                let o = m.pop_object()?;
                let enemy = m.pop_object()?;
                let change = m.pop_float()?;
                if let Some(c) = self.creature_only_mut(o) {
                    update_threat(&mut c.threat, enemy, change);
                }
            }
            202 => {
                // ClearThreatTable (0x00673030): emptied, no event.
                let o = m.pop_object()?;
                if let Some(c) = self.creature_only_mut(o) {
                    c.threat.clear();
                }
            }
            203 => {
                // ClearEnemyThreat (0x00741900): the enemy's entry erased; the rest not sorted again.
                let o = m.pop_object()?;
                let enemy = m.pop_object()?;
                if let Some(c) = self.creature_only_mut(o) {
                    c.threat.retain(|e| e.0 != enemy);
                }
            }

            // Perception: the list is kept by perception.rs's update (the host calls it) and
            // TriggerPerception. GetNearestObject*'s nCheckPerceived reads the same set: membership
            // in the source creature's perceived list (+0xC18), creature.rs's `nearest`.
            170 => {
                let a = m.pop_object()?;
                let b = m.pop_object()?;
                let creature = |id| self.world.get(id).is_some_and(|o| o.kind == ObjectType::Creature);
                let yes = creature(a) && creature(b) && self.creature_data(a).is_some_and(|c| c.perceived.contains(&b));
                m.push(Value::Int(yes.into()));
            }
            164 => {
                // IsPerceivingHostiles (0x006AC230, DAOLib dev/script_commands/get_nearest.md):
                // any hostile in the creature's perception list; FALSE for anything not a
                // creature.
                let o = m.pop_object()?;
                let creature = self.world.get(o).is_some_and(|x| x.kind == ObjectType::Creature);
                let yes = creature && self.perceives_hostiles(o);
                m.push(Value::Int(yes.into()));
            }
            165 => {
                // IsPartyPerceivingHostiles (0x0062F9F0, get_nearest.md): the creature is only a
                // gate (FALSE unless it is a creature); the answer is the active party's, whoever
                // asks: any member perceiving a hostile. The pool outside the party is not asked.
                let o = m.pop_object()?;
                let creature = self.world.get(o).is_some_and(|x| x.kind == ObjectType::Creature);
                let yes = creature
                    && crate::party::members_in_order(self.world)
                        .into_iter()
                        .any(|p| self.perceives_hostiles(p));
                m.push(Value::Int(yes.into()));
            }
            166 => {
                // `ScriptCommand::TRIGGERPERCEPTION` (0x0065A7B0): the perceiver (the first argument) a creature with an
                // area and a room (its room id +0x150 found by 0x0067B430), else 0. Then 0x006B32A0 on the perceiver:
                // 0 for itself or one already in its set (0x008704D0), and no event; else `CCCreature::CanPerceive`
                // (0x006A2BB0, read 2026-10-25 for #240 at 0x006A2BB9-0x006A2C9x): the other a creature in the same area
                // (+0x254), in a room the perceiver's room sees (0x00A285D0 on its +0x41C, `Data::room_views`), the
                // PERCEIVER NOT DEAD (its slot 0x1D0, 0x006A2C14-0x006A2C23), the other active (+0x70 slot 0x6C) and
                // not dead, and under 60.0 on the ground (0x0067A000, x and y alone); no sight test. Then
                // `CCCreature::AddPerceived` 0x006B3240 always raises EVENT_TYPE_PERCEPTION_APPEAR
                // (`CCCreature::SendPerceptionAppear` 0x006AFCF0) but puts the other in the perceived set (+0xC18) only
                // if it is not a stealthed hostile (CCCreature::IsStealthedHostileTo, 0x006A44D0): perception::trigger,
                // and answers 1 (DAOLib dev/COMBAT.md, dev/script_commands/get_nearest.md). The dead perceiver's test
                // matters at a fight's end (#240): rules_core's ATTACKED handler triggers perception both ways, and a
                // corpse struck must neither take its attacker into its list (which no update empties again: the
                // update skips a dead perceiver) nor get the APPEAR that puts a party member back in combat state.
                let a = m.pop_object()?;
                let b = m.pop_object()?;
                let creature = |id: u32| self.world.get(id).filter(|o| o.kind == ObjectType::Creature);
                let seen = match (creature(a), creature(b)) {
                    (Some(x), Some(y)) => {
                        let d = (0..2).map(|i| (x.position[i] - y.position[i]).powi(2)).sum::<f32>();
                        a != b
                            && !x.creature.perceived.contains(&b)
                            && x.area == y.area
                            && self
                                .data
                                .and_then(|data| data.room_views(self.world, a, b))
                                .unwrap_or(true)
                            && !self.world.creature_dead(a)
                            && y.is_active()
                            && !self.world.creature_dead(b)
                            && d < VISUAL_RADIUS * VISUAL_RADIUS
                    }
                    _ => false,
                };
                if seen {
                    crate::perception::trigger(self.world, a, b);
                }
                m.push(Value::Int(seen.into()));
            }
            169 => {
                let o = m.pop_object()?;
                let hostile_only = m.pop_int()? != 0;
                let list = self.creature_data(o).map_or(Vec::new(), |c| c.perceived.clone());
                let found = list
                    .into_iter()
                    .filter(|&p| self.world.get(p).is_some())
                    .filter(|&p| !hostile_only || hostile_to(self.world, o, p))
                    .map(Value::Object)
                    .collect();
                m.push(Value::Array(OBJECTS, found));
            }
            446 => {
                let o = m.pop_object()?;
                if let Some(c) = self.creature_data_mut(o) {
                    c.perceived.clear();
                    c.announced.clear();
                }
            }

            // GetAttackTarget (0x00655000): the combat data's +4; none for a non-creature or a creature that has
            // none (OBJECT_INVALID).
            522 => {
                let o = m.pop_object()?;
                let target = self.creature_only_mut(o).and_then(|c| c.attack_target);
                m.push(Value::Object(target.unwrap_or(OBJECT_INVALID)));
            }
            205 => {
                // GetCreaturesInMeleeRing: who holds places on the owner's ring (melee_ring.rs).
                let owner = m.pop_object()?;
                let start = m.pop_float()?;
                let end = m.pop_float()?;
                let hostile_only = m.pop_int()? != 0;
                let ring = m.pop_int()?;
                let found = crate::melee_ring::creatures_in_ring(self.world, owner, start, end, hostile_only, ring)
                    .into_iter()
                    .map(Value::Object)
                    .collect();
                m.push(Value::Array(OBJECTS, found));
            }

            // Cooldowns, against the world's clock.
            195 => {
                let o = m.pop_object()?;
                let ability = m.pop_int()?;
                let tag = m.pop_string()?.to_ascii_lowercase();
                let now = self.world.now;
                let left = self
                    .creature_data(o)
                    .and_then(|c| c.cooldowns.get(&(ability, tag)))
                    .map_or(0.0, |&end| (end - now).max(0.0));
                m.push(Value::Float(left as f32));
            }
            194 => {
                let o = m.pop_object()?;
                let ability = m.pop_int()?;
                let seconds = m.pop_float()?;
                let tag = m.pop_string()?.to_ascii_lowercase();
                let end = self.world.now + f64::from(seconds.max(0.0));
                if let Some(c) = self.creature_data_mut(o) {
                    c.cooldowns.insert((ability, tag), end);
                }
            }

            // Abilities.
            859 => {
                // GetAbilityList (oCreature, nAbilityType, bOnCooldownOnly; ScriptCommand::GETABILITYLIST
                // 0x00673080 over 0x0071D920, not declared in script.ldf): a creature's (GetStats) type vectors
                // (abilities.rs), for type 0 talents, spells and skills appended in turn (0x0071D410 for 0x007199D0's
                // 1, 2, 3), for 1 to 3 that one, for 4 or another none. With the third, the list is walked from its
                // end and an ability whose ForScript_GetRemainingCooldown(ability, "") is not above 0 is taken out by
                // moving the last into its place (0x0071D580), so the order left is the exe's swap-removal's.
                let o = m.pop_object()?;
                let kind = m.pop_int()?;
                let cooling = m.pop_int()? != 0;
                let data = self.data;
                let type_of = |a: i32| data.and_then(|d| d.m2da_int(1, "AbilityType", a, ""));
                let now = self.world.now;
                let found: Vec<i32> =
                    self.world
                        .get(o)
                        .filter(|c| c.kind == ObjectType::Creature)
                        .map_or(Vec::new(), |c| {
                            let mut found = match kind {
                                0 => c.abilities.talents_spells_skills(type_of),
                                1..=3 => c.abilities.of_type(kind, type_of),
                                _ => Vec::new(),
                            };
                            if cooling {
                                let left = |a: i32| {
                                    c.creature
                                        .cooldowns
                                        .get(&(a, String::new()))
                                        .map_or(0.0, |&end| end - now)
                                };
                                for i in (0..found.len()).rev() {
                                    if left(found[i]) <= 0.0 {
                                        found.swap_remove(i);
                                    }
                                }
                            }
                            found
                        });
                m.push(Value::Array(INTS, found.into_iter().map(Value::Int).collect()));
            }
            610 => {
                // IsAbilityAvailable (0x0065A690 over 0x0071BEF0, stats.md): 0 for a creature without the party's
                // per-member data (stats+0x1B4, made by 0x0071CCD0 as it joins the pool; the getter 0x0069FE20).
                let o = m.pop_object()?;
                let ability = m.pop_int()?;
                let yes = self.is_creature(o)
                    && crate::interface::has_party_data(self.world, o)
                    && self.ability_available(o, ability);
                m.push(Value::Int(yes.into()));
            }
            615 => {
                // GetAbilityCount (0x0071A2F0, stats.md): the stats keep an ability in its
                // AbilityType's list (1 talents, 2 spells, 3 skills, 4 item abilities); nType 0
                // counts the four, 1 to 4 one, any other the talents (0x007199D0's fallback).
                // nGUIType 0 counts all, another only those of that GUIType; an ability with no
                // abi_base row is in no list. Anything not a creature, 0.
                let o = m.pop_object()?;
                let kind = m.pop_int()?;
                let gui = m.pop_int()?;
                let abilities: Vec<i32> = self
                    .world
                    .get(o)
                    .filter(|o| o.kind == ObjectType::Creature)
                    .map_or(Vec::new(), |o| o.abilities.iter().copied().collect());
                let types = match kind {
                    0 => 1..=4,
                    1..=4 => kind..=kind,
                    _ => 1..=1,
                };
                let data = self.data;
                let column = |a: i32, c: &str| data.and_then(|d| d.m2da_int(1, c, a, ""));
                let n = abilities
                    .into_iter()
                    .filter(|&a| column(a, "AbilityType").is_some_and(|t| types.contains(&t)))
                    .filter(|&a| gui == 0 || column(a, "GUIType") == Some(gui))
                    .count();
                m.push(Value::Int(n as i32));
            }
            389 => {
                // In no area of effect (none is made yet).
                m.pop_object()?;
                m.push(Value::Array(INTS, Vec::new()));
            }
            816 => {
                // GetConditionedAbilities (0x006743A0 over `ScriptBackend::ForScript_GetConditionedAbilities`
                // 0x0071DD10): the creature's modal abilities switched on (the stats' +0xF8 list) whose asked
                // conditions fail now (`ForScript_CanUseConditionedAbility` 0x0071C310 not 1); empty for an invalid
                // or non-creature. player_core's UNEQUIP asks 0xC7 and removes their upkeep (#321).
                // [I] The exe walks the list in the order the modes were switched on; Paragon keeps a set, so in
                // the order of their ids, as modal.rs's walk does (#169).
                let o = m.pop_object()?;
                let conditions = m.pop_int()?;
                let mut modes: Vec<i32> = self
                    .world
                    .get(o)
                    .filter(|o| o.kind == ObjectType::Creature)
                    .map_or(Vec::new(), |o| o.creature.modal.iter().copied().collect());
                modes.sort_unstable();
                modes.retain(|&a| !self.conditions_met(o, a, conditions));
                m.push(Value::Array(INTS, modes.into_iter().map(Value::Int).collect()));
            }
            731 => {
                // Conjuring: no ability is used yet.
                m.pop_object()?;
                m.push(Value::Int(0));
            }
            819 => {
                // CanUseConditionedAbility (0x0066C1F0 over 0x0071C310, DAOLib
                // dev/script_commands/abilities.md); no shipped script calls it.
                let o = m.pop_object()?;
                let ability = m.pop_int()?;
                let conditions = m.pop_int()?;
                let yes = self.is_creature(o) && self.conditions_met(o, ability, conditions);
                m.push(Value::Int(yes.into()));
            }

            // Tactics: kept as scripts set them; the engine evaluates none (the scripts' ai_main_h_2
            // does: DAOLib dev/PARTY.md, "Does the engine evaluate tactics? No"). #34: only a
            // creature in the party's pool has them (`has_tactics`); the rest answer the defaults.
            772 | 365 => {
                // #34: GetNumTactics (0x0066D580) answers 0 while the party AI is off, or with no
                // tactics. GetTacticPresetID (0x00651650) answers the preset SetTacticPresetID made
                // the creature's (PresetType 2), else 0, and 0 while Dirty (the screen's change of a
                // row, `DirtyPreset`: a save may carry it).
                let o = m.pop_object()?;
                let v = self.creature_data(o).filter(|_| self.has_tactics(o)).map_or(0, |c| {
                    if command == 772 {
                        c.num_tactics
                    } else {
                        c.tactic_preset()
                    }
                });
                let off = command == 772 && self.creature_data(o).is_some_and(|c| c.party_ai_off);
                m.push(Value::Int(if off { 0 } else { v }));
            }
            773 => {
                // SetNumTactics (0x0066D600, Party.md): a creature's tactics resized to n, those past
                // it deleted, no clamp; bSendNotification's notice of new slots is the interface's.
                // A negative n changes nothing: the exe's compare is unsigned (0x007AF31F). What a huge n
                // does there (a resize past memory) is [I]: not ported.
                let o = m.pop_object()?;
                let n = m.pop_int()?;
                m.pop_int()?;
                if let Some(c) = self.tactics_mut(o)
                    && n >= 0
                {
                    c.num_tactics = n;
                    c.tactics.retain(|&i, _| i <= n);
                    // Every custom preset is resized with it (Party.md).
                    for custom in &mut c.tactic_custom {
                        custom.resize(n as usize, Tactic::default());
                    }
                }
            }
            367 => {
                // AddTacticPresetID (0x007AF4E0): any id, once, on a creature.
                let o = m.pop_object()?;
                let preset = m.pop_int()?;
                if let Some(c) = self.tactics_mut(o)
                    && !c.tactic_presets.contains(&preset)
                {
                    c.tactic_presets.push(preset);
                }
            }
            366 => {
                // SetTacticPresetID (0x007ADB40, Party.md): only a preset AddTacticPresetID added.
                // Every tactic is reset (enabled, the rest 0), EVENT_TYPE_LOAD_TACTICS_PRESET (83)
                // delivered at once to the creature (object 0 the creature, int 0 the preset) for
                // its scripts to fill them, and only then is the preset its own.
                let o = m.pop_object()?;
                let preset = m.pop_int()?;
                let Some(c) = self.tactics_mut(o).filter(|c| c.tactic_presets.contains(&preset)) else {
                    return Ok(());
                };
                // 0x007ABEC0 on each row: the per-follower objects kept.
                for i in 1..=c.num_tactics {
                    c.tactics.entry(i).or_default().reset();
                }
                let mut e = crate::events::EventData::new(LOAD_TACTICS_PRESET);
                e.creator = o;
                e.target = o;
                e.objects = vec![o];
                e.ints = vec![preset];
                if let Err(error) = self.run_on_object(o, e) {
                    self.log.push(format!("LOAD_TACTICS_PRESET of {o}: {error}"));
                }
                // PresetIndex, PresetType 2 (0x007ADB40); a preset just loaded is not dirty.
                if let Some(c) = self.creature_only_mut(o) {
                    c.tactic_preset_index = c.tactic_presets.iter().position(|&p| p == preset).unwrap_or(0) as u8;
                    c.tactic_preset_type = 2;
                    c.tactic_dirty = false;
                }
            }
            774..=778 => {
                let o = m.pop_object()?;
                let index = m.pop_int()?;
                let t = self.tactic(o, index);
                m.push(Value::Int(match command {
                    // #34: IsTacticEnabled (0x0066ACC0): on, and a target, a condition and a
                    // command all set; the party AI switch not read.
                    774 => (t.enabled && t.target_type != 0 && t.condition != 0 && t.command != 0).into(),
                    775 => t.target_type,
                    776 => t.condition,
                    777 => t.command,
                    _ => t.param,
                }));
            }
            372 | 373 => {
                // GetTacticTargetObject, GetTacticConditionObject (Party.md): the objects a
                // per-follower tactic names, which SetTacticEntry sets none of: a row none was given
                // answers its constructor's 0 (0x007AD310 makes TargetID and ConditionID 0). Out of
                // range, or not a creature, the target's handler answers object 0 too (`xor esi,esi`);
                // the condition's OBJECT_INVALID.
                let o = m.pop_object()?;
                let index = m.pop_int()?;
                let none = if command == 373 && !self.has_tactic(o, index) {
                    OBJECT_INVALID
                } else {
                    0
                };
                let t = self.tactic(o, index);
                m.push(Value::Object(
                    if command == 372 {
                        t.target_object
                    } else {
                        t.condition_object
                    }
                    .unwrap_or(none),
                ));
            }
            374 => {
                // GetTacticCommandItemTag (0x006614F0): +0x128, the item's tag, which SetTacticEntry does not
                // set (a save's load and the item refresh, refresh_tactic_items, do).
                let o = m.pop_object()?;
                let index = m.pop_int()?;
                m.push(Value::String(self.tactic(o, index).item_tag.as_str().into()));
            }
            319 => {
                // SetTacticEntry (0x006615F0, Party.md): the index counted from 1, within the
                // creature's number of tactics; a tactic its tables or the validity test refuse
                // (tactic_allowed) is silently not set, and nothing is pushed either way. The preset is not marked changed. Only +0x58, +0x68, +0x88, +0xA8
                // and +0xB8 are written: the row's objects, its item and the item's strings stay.
                let o = m.pop_object()?;
                let index = m.pop_int()?;
                let t = Tactic {
                    enabled: m.pop_int()? != 0,
                    target_type: m.pop_int()?,
                    condition: m.pop_int()?,
                    command: m.pop_int()?,
                    param: m.pop_int()?,
                    ..Tactic::default()
                };
                if self.has_tactic(o, index)
                    && self.tactic_allowed(o, &t)
                    && let Some(c) = self.tactics_mut(o)
                {
                    let e = c.tactics.entry(index).or_default();
                    (e.enabled, e.target_type, e.condition, e.command, e.param) =
                        (t.enabled, t.target_type, t.condition, t.command, t.param);
                }
            }

            // Weapons and appearance.
            354 => {
                // GetWeaponStyle (0x00668A20 to 0x006A3C30, DAOLib dev/script_commands/
                // spells_combat.md): the style of its combat animation set, 0 for anything not a
                // creature. The set is not kept: it is taken from the weapons in hand (items.rs).
                let o = m.pop_object()?;
                m.push(Value::Int(self.weapon_style(o)));
            }
            700 => {
                // DEPRECATED_GetCreatureStrengthModifier (0x0066A490, spells_combat.md): computes
                // nothing; 0 for a creature (which has its stats), -1 for anything else.
                let o = m.pop_object()?;
                m.push(Value::Int(if self.is_creature(o) { 0 } else { -1 }));
            }
            693 | 699 | 703 => {
                // GetWeaponAttackRating, GetWeaponBaseDamage, GetWeaponArmorPenetration: a
                // bitm_base column of the hand's weapon (items.rs). Their shared handler,
                // 0x0066A3B0, starts its float answer at -0.1 (0x00B0839C) and its int at -1, and
                // keeps them for an attacker that is no creature (GetCreatureById 0x005D58C0), or
                // with 703 a target that is none (read by lib-agent-2, 2026-10-18,
                // lib-agent-2-wstyle.md); 703's target is otherwise unused.
                let o = m.pop_object()?;
                let target = if command == 703 { Some(m.pop_object()?) } else { None };
                let main_hand = m.pop_int()? == 1;
                let valid = self.is_creature(o) && target.is_none_or(|t| self.is_creature(t));
                m.push(match (command, valid) {
                    (699, false) => Value::Int(-1),
                    (_, false) => Value::Float(WEAPON_DEFAULT),
                    (699, true) => Value::Int(self.weapon_column(o, main_hand, command) as i32),
                    _ => Value::Float(self.weapon_column(o, main_hand, command)),
                });
            }
            701 => {
                // GetWeaponStrengthModifier: always -0.1. Its case in 0x0066A3B0 (0x0066A4B6)
                // pops the hand, then looks up a target it never popped (handle -1, always none)
                // and so answers the handler's default float, -0.1 (0x00B0839C); the backend
                // reading bitm_base's StrengthModifier (0x006A8770) is never reached (read by
                // lib-agent-2, 2026-10-18, lib-agent-2-wstyle.md; seen in play: -0.1 for a
                // longsword and daggers, either hand). No shipped script calls it.
                for _ in 0..arity(command).expect("listed") {
                    m.pop()?;
                }
                m.push(Value::Float(WEAPON_DEFAULT));
            }
            273 => {
                // To the set asked, or the other of the two for INVALID_WEAPON_SET (-1); the
                // weapons change hands (items.rs).
                let o = m.pop_object()?;
                let set = m.pop_int()?;
                if let Some(now) = self
                    .world
                    .get(o)
                    .map(|o| o.state.get("weapon_set").copied().unwrap_or(0))
                {
                    let next = if set == 0 || set == 1 { set } else { 1 - now };
                    self.switch_weapon_set(o, next);
                }
            }
            178 => {
                // SetAppearanceType (0x00674C80, DAOLib dev/script_commands/bio_appearance.md), on
                // a creature alone: only -1 (back to the original row) or a row above 0, taken as
                // its low 16 bits. bSetAsOriginal with a row makes it the original first; the same
                // row as now changes nothing. The row is not checked against apr_base, and the
                // racial type is not touched. The model rebuilt, the head morph cleared for a new
                // row, and the exe's refusal of a row whose ModelType the creature's graphics
                // object cannot take, are the host's.
                let o = m.pop_object()?;
                let id = m.pop_int()?;
                let as_original = m.pop_int()? != 0;
                if !(id == -1 || id > 0) {
                    return Ok(());
                }
                let row = id & 0xFFFF;
                if let Some(c) = self.world.get_mut(o).filter(|o| o.kind == ObjectType::Creature) {
                    let original = c.creature.original_appearance.get_or_insert(c.appearance);
                    if as_original && id > 0 {
                        *original = row;
                    }
                    let original = *original;
                    if id > 0 && row == c.appearance {
                        return Ok(());
                    }
                    let before = c.appearance;
                    c.appearance = if id == -1 { original } else { row };
                    let changed = c.appearance != before;
                    // 0x006C1400 sets the animation player up again, which works the weapon style out (items.rs).
                    self.appearance_changed(o);
                    // A changed row (not forced: SetAppearanceType passes force 0) has the stats' modal check
                    // 0x0071DEE0(0, 0, 1) at 0x006C1591 (modal.rs): while shapechanged, every mode but the shape's
                    // own is switched off. [I] Taken as the model being loaded (+0x7B4): without it the exe sets the
                    // row with no SetAppearance, so no check.
                    if changed {
                        self.check_modal_abilities(o, false, 0, true);
                    }
                }
            }
            388 => {
                // Moving while a move command is under way.
                let o = m.pop_object()?;
                let moving = self.world.get(o).and_then(|o| o.current.as_ref()).is_some_and(|c| {
                    c.kind == crate::commands::MOVE_TO_LOCATION || c.kind == crate::commands::MOVE_TO_OBJECT
                });
                m.push(Value::Int(moving.into()));
            }

            // Death and bodies.
            184 => {
                // GetCanDiePermanently (0x006645A0, spells_combat.md): a creature not in the party
                // pool whose template's NoPermDeath (+0xBD8, where the host gives it:
                // "no_perm_death") is 0; anything not a creature FALSE. Death is not consulted.
                let o = m.pop_object()?;
                let can = self.is_creature(o)
                    && !crate::party::pool(self.world).contains(&o)
                    && self
                        .world
                        .get(o)
                        .is_some_and(|o| o.state.get("no_perm_death").copied().unwrap_or(0) == 0);
                m.push(Value::Int(can.into()));
            }
            827 => {
                // The body bag SpawnBodyBag left it (the exe's CCCreature +0x790), else none.
                let o = m.pop_object()?;
                m.push(Value::Object(body_bag(self.world, o)));
            }
            672 => {
                let o = m.pop_object()?;
                let force = m.pop_int()? != 0;
                let before = body_bag(self.world, o);
                spawn_body_bag(self.world, o, force);
                // A made bag of a DecayBehaviour 3 creature (Rage Demon, Shade, Ash Wraith) sets the decay
                // delay to 1000 ms: it fades about a second after (COMBAT.md, 0x0069F360(1000)).
                if before == OBJECT_INVALID
                    && body_bag(self.world, o) != OBJECT_INVALID
                    && crate::decay::behaviour(self, o) == 3
                {
                    crate::decay::set_decay_delay(self.world, o, 1000.0);
                }
            }
            729 => {
                // SetDead: the exe registers no handler for 729 (the coverage example's handler
                // column is empty; no shipped script calls it), so ExecuteCommand (0x0064DD60)
                // answers -642 before popping anything and the calling script aborts, as for 649
                // and 650 (interface.rs). IsDead is health at or below 0, there is no flag to set.
                return Err(format!(
                    "script function {command} has no implementation in the game (-642): the script aborts"
                ));
            }

            715 => {
                // SetAbilityResult (0x0065E050, spells_combat.md): the creature's cast record
                // takes its current command's ability and the two results, which the impact's
                // ABILITY_CAST_IMPACT gives back (ability.rs's cast_impact). Nothing for anything
                // not a creature or a creature with no command under way.
                let o = m.pop_object()?;
                let resistance = m.pop_int()?;
                let projectile_target = m.pop_int()?;
                if let Some(x) = self.world.get_mut(o).filter(|x| x.kind == ObjectType::Creature)
                    && let Some(current) = x.current.as_ref()
                {
                    // +0 the command's int 0, +4 its object 0, +0x10 its vector 0, +0x3C its object 1 (the item), +8
                    // and +0x40 the arguments; the counter (+0xC) is kept (spells_combat.md, corrected 2026-10-24).
                    let ability = current.ints.first().copied().unwrap_or(0);
                    let target = current.objects.first().copied().unwrap_or(OBJECT_INVALID);
                    let item = current.objects.get(1).copied().unwrap_or(OBJECT_INVALID);
                    let point = current.location.map_or([0.0; 3], |l| l.position);
                    let record = x.creature.cast.get_or_insert(CastRecord::RESET);
                    record.ability = ability;
                    record.target = target;
                    record.point = point;
                    record.item = item;
                    record.resistance = resistance;
                    record.projectile_target = projectile_target;
                }
            }
            // PlayAdditiveAnimation(object, animation, bForceRestart): the animation row asked of the
            // creature for the host to play over what it does (the hit reaction's 103, an override
            // layer: lib-agent-2, anim2-hits).
            // The first argument is on top, as for every command (rules_core 0x678e pushes 0, 103,
            // then the target).
            196 => {
                let o = m.pop_object()?;
                let row = m.pop_int()?;
                let _restart = m.pop_int()?;
                self.world.additive_animations.push((o, row));
            }
            // SetBodybagDecayDelay (0x0066BE50): the corpse's decay delay (0x0069F360) on the bag's creature
            // (a creature given is taken as it is; decay.rs).
            698 => {
                let o = m.pop_object()?;
                let ms = m.pop_int()?;
                let creature = self
                    .world
                    .get(o)
                    .and_then(|b| b.state.get("body_bag_of"))
                    .map_or(o, |&c| c as u32);
                crate::decay::set_decay_delay(self.world, creature, f64::from(ms));
            }
            _ => unreachable!("arity() lists only these"),
        }
        Ok(())
    }
}

/// The template of the placeable a body bag is (the exe's `gen_ip_bodybag`, which
/// `CCCreature::ForScript_SpawnBodyBag` names) and what the host needs of it here: its script
/// (the template's EventScript).
const BODY_BAG: &str = "gen_ip_bodybag";
const BODY_BAG_SCRIPT: &str = "placeable_core";

/// A creature's body bag, where SpawnBodyBag left one that is still there.
pub(crate) fn body_bag(world: &World, creature: u32) -> u32 {
    world
        .get(creature)
        .and_then(|o| o.state.get("body_bag"))
        .map(|&b| b as u32)
        .filter(|&b| world.get(b).is_some())
        .unwrap_or(OBJECT_INVALID)
}

/// The ability tree's depth of an ability, the record's +0x1F8 (0x0062DB40, called by 0x0062E050 with depth 1 for a root): 1 for
/// a root (PrereqAbility 0), else the PrereqAbility's depth, plus one unless that parent is a GUIType 12 row (0x0062DC64).
fn ability_depth(d: &dyn crate::game::Data, ability: i32) -> i32 {
    let mut depth = 1;
    let mut at = ability;
    for _ in 0..16 {
        let parent = d.m2da_int(1, "PrereqAbility", at, "").unwrap_or(0);
        if parent == 0 {
            break;
        }
        if d.m2da_int(1, "GUIType", parent, "").unwrap_or(0) != 12 {
            depth += 1;
        }
        at = parent;
    }
    depth
}

/// Whether a creature has anything to loot (`CCCreature::HasLootableItems` `0x006A90D0`, DAOLib dev/COMBAT.md, "Loot"): money first (the count at
/// +0xBF0), then a droppable item (`CCItem::IsDroppableByte` `0x006A4440`, item +0x4B0) in the equipment (+0xBE0), then one in the inventory
/// (+0xBF0).
pub(crate) fn has_loot(world: &World, o: &crate::world::Object) -> bool {
    let purse = world.get(world.pack_of(o.id));
    purse.is_some_and(|p| p.state.get("money").is_some_and(|&m| m > 0))
        || world
            .backpack(o.id)
            .iter()
            .chain(o.equipped.values())
            .chain(o.weapon_sets.values())
            .any(|&i| world.get(i).and_then(|i| i.item.as_ref()).is_some_and(|i| i.droppable))
}

/// SpawnBodyBag, as `CCCreature::ForScript_SpawnBodyBag` (`0x006A91E0`, read here): unless forced, only for a creature
/// dead and with loot or a bag already, and with its +0xB60 zero (what sets that is not read; INFERRED zero here,
/// #169). Made ammunition is no loot (#320, `default_ammo`). The bag is the placeable `gen_ip_bodybag` at the
/// creature's place and facing, active, made once and moved there again after; the creature keeps its body bag and the
/// bag its creature (+0x664 on the placeable: kept as "body_bag_of"). Nothing moves into it here (the bag's slot 0x130
/// only copies the creature's name, lib-agent-2's reading): the creature's droppable items, backpack then worn, and its
/// money go into the bag when it is opened or the corpse decays (0x006B9620), which is not played yet. Nothing for a
/// creature in no area. The bag is the script world's: drawing it is the host's.
fn spawn_body_bag(world: &mut World, creature: u32, force: bool) {
    let Some(o) = world.get(creature) else { return };
    if o.kind != ObjectType::Creature || world.get(o.area).is_none() {
        return;
    }
    let bag = body_bag(world, creature);
    if !force && !(world.creature_dead(creature) && (has_loot(world, o) || bag != OBJECT_INVALID)) {
        return;
    }
    let (area, position, facing) = (o.area, o.position, o.facing);
    let bag = if bag == OBJECT_INVALID {
        world.add(ObjectType::Placeable, BODY_BAG, BODY_BAG, area, position)
    } else {
        bag
    };
    if let Some(b) = world.get_mut(bag) {
        b.area = area;
        b.position = position;
        b.facing = facing;
        b.active = true;
        b.script = BODY_BAG_SCRIPT.to_owned();
        b.state.insert("interactive", 1);
        b.state.insert("body_bag_of", creature as i32);
    }
    if let Some(o) = world.get_mut(creature) {
        o.state.insert("body_bag", bag as i32);
    }
}

/// The arguments the combat functions take (script.ldf).
pub(crate) fn arity(command: u16) -> Option<u8> {
    Some(match command {
        // GetHealth, GetCreatureMana, GetCreatureMaxMana, GetThreatTableSize, ClearThreatTable,
        // IsPerceivingHostiles, IsPartyPerceivingHostiles, ClearPerceptionList, GetAttackTarget,
        // GetAbilitiesDueToAOEs, IsConjuring, GetNumTactics, GetTacticPresetID, GetWeaponStyle,
        // IsMoving, GetCanDiePermanently, GetCreatureBodyBag
        233 | 242 | 244 | 201 | 202 | 164 | 165 | 446 | 522 | 389 | 731 | 772 | 365 | 354 | 388 | 184 | 827 => 1,
        // GetCreatureStamina, GetCreatureMaxStamina, ClearCreatureProperties,
        // DEPRECATED_GetCreatureStrengthModifier
        238 | 240 | 333 | 700 => 1,
        // SetCreatureMaxStamina, SetCreatureMaxMana, GetWeaponAttackRating, GetWeaponBaseDamage,
        // GetWeaponStrengthModifier, SetDead
        241 | 245 | 693 | 699 | 701 | 729 => 2,
        // GetWeaponArmorPenetration, SetAbilityResult, CanUseConditionedAbility
        703 | 715 | 819 => 3,
        // SetMaxHealth, SetCreatureMana, SetCreatureStamina, GetThreatEnemy, GetThreatValueBy*,
        // ClearEnemyThreat, IsPerceiving, TriggerPerception, GetPerceivedCreatureList,
        // IsAbilityAvailable, GetConditionedAbilities, Set/AddTacticPresetID, the tactic getters,
        // SwitchWeaponSet, SetBodybagDecayDelay, SpawnBodyBag (SetAttackDuration and
        // SetAimLoopDuration are attack.rs's)
        236
        | 243
        | 239
        | 200
        | 199
        | 198
        | 203
        | 170
        | 166
        | 169
        | 610
        | 816
        | 366
        | 367
        | 774..=778
        | 372
        | 373
        | 374
        | 273
        | 698
        | 672 => 2,
        // GetCreatureAttribute, UpdateThreatTable, GetRemainingCooldown, GetAbilityCount,
        // SetNumTactics, SetAppearanceType, PlayAdditiveAnimation
        248 | 204 | 195 | 615 | 773 | 178 | 196 => 3,
        859 => 3,       // GetAbilityList, not in script.ldf (the exe's registration)
        741 | 194 => 4, // UpdateCreatureProperty, SetCooldown
        205 => 5,       // GetCreaturesInMeleeRing (SetAttackResult is attack.rs's)
        319 => 7,       // SetTacticEntry
        _ => return None,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::machine::{Op, Script};

    /// Calls a script function with its arguments (the first first) as `caller`, and returns
    /// what it left on the stack.
    pub(crate) fn call(world: &mut World, caller: u32, command: u16, args: &[Value]) -> Vec<Value> {
        let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command,
            args: args.len() as u8,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = caller;
        machine.run(&script, &mut Functions::new(world)).unwrap();
        machine.stack().to_vec()
    }

    fn creature(world: &mut World) -> u32 {
        let area = world.add(ObjectType::Area, "a", "a", world.module(), [0.0; 3]);
        world.add(ObjectType::Creature, "c", "c", area, [0.0; 3])
    }

    use Value::{Float as F, Int as I, Object as O};

    /// abi_base (m2da 1) as the ability tests need it: 100 a talent (GUIType 5) at level 3 and
    /// STR 12, conditioned on melee and shield; 101 a spell (GUIType 6) after 100, for a warrior or
    /// a mage; 102 an item ability conditioned on modal ability 200. 103 has no row.
    struct AbilityRows;

    impl crate::game::Data for AbilityRows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            // guitypes' CombatTraining: GUIType 20 has it. apr_base's AppearanceRestrictionGroup by row.
            match (table, column, row) {
                (111, "CombatTraining", 20) => return Some(1),
                (111, "CombatTraining", _) => return Some(0),
                (2, "AppearanceRestrictionGroup", 5) => return Some(2),
                (2, "AppearanceRestrictionGroup", _) => return Some(0),
                _ => {}
            }
            if table != 1 {
                return None;
            }
            let cells: &[(&str, i32)] = match row {
                100 => &[
                    ("AbilityType", 1),
                    ("GUIType", 5),
                    ("PrereqLevel", 3),
                    ("PrereqAttribute", 1),
                    ("PrereqAttValue", 12),
                    ("Conditions", 0x3),
                ],
                101 => &[
                    ("AbilityType", 2),
                    ("GUIType", 6),
                    ("PrereqAbility", 100),
                    ("Conditions", 0xA00),
                ],
                102 => &[("AbilityType", 4), ("Conditions", 0x10), ("Condition_Mode", 200)],
                // A combat-training chain: 110 the first rank (depth 0), 111 under it (1), 112 under that (2).
                110 => &[("AbilityType", 1), ("GUIType", 20)],
                111 => &[("AbilityType", 1), ("GUIType", 20), ("PrereqAbility", 110)],
                112 => &[("AbilityType", 1), ("GUIType", 20), ("PrereqAbility", 111)],
                // A talent of another GUI type with the same depth is not asked for a rank.
                113 => &[("AbilityType", 1), ("GUIType", 5), ("PrereqAbility", 110)],
                114 => &[("AbilityType", 2), ("Conditions", 0x100), ("Condition_AppGroup", 2)],
                // A sustained mode needing a ranged weapon (Rapid Shot's condition).
                115 => &[("AbilityType", 1), ("Conditions", 0x4)],
                _ => return None,
            };
            Some(cells.iter().find(|c| c.0 == column).map_or(0, |c| c.1))
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        /// properties.gda's Type for STR, health and the level.
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            let kind = match (table, column, row) {
                (98, "Type", 1) => "ATTRIBUTE",
                (98, "Type", 7) => "DEPLETABLE",
                (98, "Type", 15) => "SIMPLE",
                _ => return None,
            };
            Some(kind.into())
        }
    }

    /// `call` with the abilities' table at hand.
    fn call_abi(world: &mut World, command: u16, args: &[Value]) -> Vec<Value> {
        let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command,
            args: args.len() as u8,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let mut f = Functions::new(world);
        f.data = Some(&AbilityRows);
        machine.run(&script, &mut f).unwrap();
        machine.stack().to_vec()
    }

    /// The class condition as 0x0071C310 reads: each class's own bit, its own string, and only the three classes.
    #[test]
    fn class_condition_refuses_each_class_by_its_own_bit() {
        assert_eq!(class_refusal(1, 0x200), Some(383_167));
        assert_eq!(class_refusal(2, 0x800), Some(383_168));
        assert_eq!(class_refusal(3, 0x200), Some(383_169));
        assert_eq!(class_refusal(1, 0x800), None);
        assert_eq!(class_refusal(2, 0x200), None);
        assert_eq!(class_refusal(3, 0x400), None);
        assert_eq!(class_refusal(4, 0x200), None);
    }

    #[test]
    fn abilities_available_counted_removed_and_conditioned() {
        let mut w = World::default();
        let c = creature(&mut w);
        // The party's per-member data, which a pool member has and IsAbilityAvailable asks for.
        w.interface.quickbars.insert(c, Default::default());
        // IsAbilityAvailable: level 3 and STR 12 for 100; 100 had for 101; a row needed.
        assert_eq!(call_abi(&mut w, 610, &[O(c), I(100)]), [I(0)]);
        call(&mut w, c, 740, &[O(c), I(15), F(3.0), I(BASE)]);
        assert_eq!(call_abi(&mut w, 610, &[O(c), I(100)]), [I(0)]);
        call(&mut w, c, 740, &[O(c), I(1), F(12.0), I(BASE)]);
        assert_eq!(call_abi(&mut w, 610, &[O(c), I(100)]), [I(1)]);
        let kept = w.interface.quickbars.remove(&c).unwrap();
        assert_eq!(
            call_abi(&mut w, 610, &[O(c), I(100)]),
            [I(0)],
            "no party data (0x0069FE20)"
        );
        w.interface.quickbars.insert(c, kept);
        assert_eq!(call_abi(&mut w, 610, &[O(c), I(101)]), [I(0)]);
        w.get_mut(c).unwrap().abilities.extend([100, 101, 102, 103]);
        assert_eq!(call_abi(&mut w, 610, &[O(c), I(101)]), [I(1)]);
        assert_eq!(call_abi(&mut w, 610, &[O(c), I(103)]), [I(0)]);
        assert_eq!(call_abi(&mut w, 610, &[O(OBJECT_INVALID), I(100)]), [I(0)]);
        // GetAbilityCount: no row, no list; another type counts the talents.
        let count = |w: &mut World, kind, gui| call_abi(w, 615, &[O(c), I(kind), I(gui)]);
        assert_eq!(count(&mut w, 0, 0), [I(3)]);
        assert_eq!(count(&mut w, 1, 0), [I(1)]);
        assert_eq!(count(&mut w, 4, 0), [I(1)]);
        assert_eq!(count(&mut w, 9, 0), [I(1)]);
        assert_eq!(count(&mut w, 0, 6), [I(1)]);
        // CanUseConditionedAbility: melee and shield come to shield's answer, none held.
        let can = |w: &mut World, ability, asked| call_abi(w, 819, &[O(c), I(ability), I(asked)]);
        assert_eq!(can(&mut w, 100, -1), [I(0)]);
        assert_eq!(can(&mut w, 100, 0x1), [I(1)]);
        assert_eq!(can(&mut w, 100, 0x4), [I(1)]);
        // A rogue may not use the warrior's or mage's; a mage may.
        call(&mut w, c, 740, &[O(c), I(27), F(3.0), I(BASE)]);
        assert_eq!(can(&mut w, 101, -1), [I(0)]);
        call(&mut w, c, 740, &[O(c), I(27), F(2.0), I(BASE)]);
        assert_eq!(can(&mut w, 101, -1), [I(1)]);
        // The mode's modal ability on.
        assert_eq!(can(&mut w, 102, -1), [I(0)]);
        w.get_mut(c).unwrap().creature.modal.insert(200);
        assert_eq!(can(&mut w, 102, -1), [I(1)]);
        assert_eq!(call_abi(&mut w, 819, &[O(OBJECT_INVALID), I(103), I(-1)]), [I(0)]);
        // GetConditionedAbilities: the modes on whose asked conditions fail now; 200 has no row, so none.
        w.get_mut(c).unwrap().creature.modal.insert(115);
        let off = |w: &mut World, o, asked| call_abi(w, 816, &[O(o), I(asked)]);
        assert_eq!(
            off(&mut w, c, 0xC7),
            [Value::Array(INTS, vec![I(115)])],
            "no bow in the main hand"
        );
        assert_eq!(
            off(&mut w, c, 0x1),
            [Value::Array(INTS, vec![])],
            "the ranged bit not asked"
        );
        assert_eq!(off(&mut w, OBJECT_INVALID, 0xC7), [Value::Array(INTS, vec![])]);
        w.get_mut(c).unwrap().creature.modal.remove(&115);
        // The combat-training rank: skills 100100 to 100103 give 1 to 4; a talent of depth d (a root 1) needs a rank of at least d.
        let mut w2 = World::default();
        let t = creature(&mut w2);
        w2.interface.quickbars.insert(t, Default::default());
        let avail = |w: &mut World, ability| call_abi(w, 610, &[O(t), I(ability)]);
        assert_eq!(avail(&mut w2, 110), [I(0)], "a root is depth 1: rank 0 is too low");
        assert_eq!(avail(&mut w2, 113), [I(0)], "its prerequisite 110 is not had");
        w2.get_mut(t).unwrap().abilities.extend([110, 111]);
        assert_eq!(avail(&mut w2, 113), [I(1)], "no combat training in its GUI type");
        w2.get_mut(t).unwrap().abilities.insert(100_100);
        assert_eq!(avail(&mut w2, 110), [I(1)], "rank 1");
        assert_eq!(avail(&mut w2, 111), [I(0)], "depth 2 with rank 1");
        w2.get_mut(t).unwrap().abilities.insert(100_101);
        assert_eq!(avail(&mut w2, 111), [I(1)], "rank 2");
        assert_eq!(avail(&mut w2, 112), [I(0)], "depth 3 with rank 2");
        w2.get_mut(t).unwrap().abilities.insert(100_102);
        assert_eq!(avail(&mut w2, 112), [I(1)], "rank 3");
        // The appearance group (0x100): Condition_AppGroup & the appearance row's group, non-zero.
        let group = |w: &mut World| call_abi(w, 819, &[O(t), I(114), I(0x100)]);
        assert_eq!(group(&mut w2), [I(0)], "row 0: group 0");
        w2.get_mut(t).unwrap().appearance = 5;
        assert_eq!(group(&mut w2), [I(1)], "row 5: group 2");
        // RemoveAbility: an item ability and one with no row are kept.
        for a in [102, 103, 101] {
            call_abi(&mut w, 254, &[O(c), I(a)]);
        }
        let mut left: Vec<i32> = w.get(c).unwrap().abilities.iter().copied().collect();
        left.sort_unstable();
        assert_eq!(left, [100, 102, 103]);
        // GetCreaturePropertyType: the store's class; 0 for a property it has not, or no creature.
        let area = w.get(c).unwrap().area;
        let p = w.add(ObjectType::Placeable, "p", "p", area, [0.0; 3]);
        let kind = |w: &mut World, o, property| call_abi(w, 739, &[O(o), I(property)]);
        assert_eq!(kind(&mut w, c, 1), [I(1)]);
        assert_eq!(kind(&mut w, c, 15), [I(2)]);
        assert_eq!(kind(&mut w, c, 7), [I(3)]);
        assert_eq!(kind(&mut w, c, 99), [I(0)]);
        assert_eq!(kind(&mut w, p, 7), [I(0)]);
    }

    #[test]
    fn appearance_gender_race_gore_and_death_effect() {
        let mut w = World::default();
        let c = creature(&mut w);
        // PlayAdditiveAnimation(oTarget, 103, FALSE), as effect_damage_h calls it on a hit.
        assert!(call(&mut w, c, 196, &[O(c), I(103), I(0)]).is_empty());
        assert_eq!(w.additive_animations, [(c, 103)]);
        w.additive_animations.clear();
        let area = w.get(c).unwrap().area;
        let p = w.add(ObjectType::Placeable, "p", "p", area, [0.0; 3]);
        let wp = w.add(ObjectType::Waypoint, "w", "w", area, [0.0; 3]);
        // SetAppearanceType: -1 or a row above 0, its low 16 bits.
        call(&mut w, c, 178, &[O(c), I(42), I(0)]);
        assert_eq!(call(&mut w, c, 150, &[O(c)]), [I(42)]);
        call(&mut w, c, 178, &[O(c), I(0), I(0)]);
        call(&mut w, c, 178, &[O(c), I(-2), I(0)]);
        assert_eq!(call(&mut w, c, 150, &[O(c)]), [I(42)]);
        call(&mut w, c, 178, &[O(c), I(-1), I(0)]);
        assert_eq!(call(&mut w, c, 150, &[O(c)]), [I(0)]);
        call(&mut w, c, 178, &[O(c), I(7), I(1)]);
        call(&mut w, c, 178, &[O(c), I(65536 + 9), I(0)]);
        assert_eq!(call(&mut w, c, 150, &[O(c)]), [I(9)]);
        call(&mut w, c, 178, &[O(c), I(-1), I(0)]);
        assert_eq!(call(&mut w, c, 150, &[O(c)]), [I(7)]);
        // A placeable's row; -1 for a waypoint or nothing; no change but a creature's.
        w.get_mut(p).unwrap().appearance = 3;
        call(&mut w, c, 178, &[O(p), I(5), I(0)]);
        assert_eq!(call(&mut w, c, 150, &[O(p)]), [I(3)]);
        assert_eq!(call(&mut w, c, 150, &[O(wp)]), [I(-1)]);
        assert_eq!(call(&mut w, c, 150, &[O(OBJECT_INVALID)]), [I(-1)]);
        // Gender and race: -1 but for a creature; the race set on a creature alone.
        assert_eq!(call(&mut w, c, 263, &[O(c)]), [I(1)]);
        assert_eq!(call(&mut w, c, 263, &[O(p)]), [I(-1)]);
        assert_eq!(call(&mut w, c, 269, &[O(OBJECT_INVALID)]), [I(-1)]);
        call(&mut w, c, 270, &[O(p), I(2)]);
        call(&mut w, c, 270, &[O(c), I(2)]);
        assert_eq!(call(&mut w, c, 269, &[O(p)]), [I(-1)]);
        assert_eq!(call(&mut w, c, 269, &[O(c)]), [I(2)]);
        // Gore: within 0 and 1, a creature's.
        call(&mut w, c, 720, &[O(c), F(2.5)]);
        call(&mut w, c, 720, &[O(p), F(0.5)]);
        assert_eq!(call(&mut w, c, 719, &[O(c)]), [F(1.0)]);
        assert_eq!(call(&mut w, c, 719, &[O(p)]), [F(0.0)]);
        // HasDeathEffect: a valid death effect held, not death by health alone.
        w.set_dead_for_test(c, true);
        assert_eq!(call(&mut w, c, 326, &[O(c), I(0)]), [I(0)]);
        let death = crate::effects::EffectData {
            duration_type: 6,
            ..Default::default()
        };
        w.get_mut(c).unwrap().effects.push(death.clone());
        w.get_mut(p).unwrap().effects.push(death);
        assert_eq!(call(&mut w, c, 326, &[O(c), I(0)]), [I(1)]);
        assert_eq!(call(&mut w, c, 326, &[O(p), I(0)]), [I(0)]);
        w.get_mut(c).unwrap().effects[0].invalid = true;
        assert_eq!(call(&mut w, c, 326, &[O(c), I(1)]), [I(0)]);
        // Revived (health from 0 to above 0, as the scripts' resurrection sets it): the death effect
        // goes (0x006BC4B0's revive branch, the holder's slot 0x54), so it is no longer dying.
        w.get_mut(c).unwrap().effects[0].invalid = false;
        w.set_dead_for_test(c, true);
        assert_eq!(call(&mut w, c, 326, &[O(c), I(1)]), [I(1)]);
        call(&mut w, c, 236, &[O(c), I(25)]);
        assert!(!w.creature_dead(c));
        assert_eq!(call(&mut w, c, 326, &[O(c), I(1)]), [I(0)]);
        assert!(w.get(c).unwrap().effects.is_empty());
    }

    #[test]
    fn health_and_mana() {
        let mut w = World::default();
        let c = creature(&mut w);
        // GetHealth of nothing is -1; a creature's health 1 before anything sets it (its Min).
        assert_eq!(call(&mut w, c, 233, &[O(OBJECT_INVALID)]), [I(-1)]);
        assert_eq!(call(&mut w, c, 233, &[O(c)]), [I(1)]);
        // SetMaxHealth sets the current, not the maximum (0x006AB5B0): within the total.
        call(&mut w, c, 740, &[O(c), I(HEALTH), F(50.0), I(BASE)]);
        call(&mut w, c, 236, &[O(c), I(30)]);
        assert_eq!(call(&mut w, c, 233, &[O(c)]), [I(30)]);
        assert_eq!(call(&mut w, c, 235, &[O(c)]), [I(50)]);
        assert_eq!(call(&mut w, c, 248, &[O(c), I(HEALTH), I(TOTAL)]), [I(50)]);
        call(&mut w, c, 236, &[O(c), I(80)]);
        assert_eq!(call(&mut w, c, 233, &[O(c)]), [I(50)]);
        // The value's low 16 bits, sign-extended.
        call(&mut w, c, 236, &[O(c), I(65536 + 20)]);
        assert_eq!(call(&mut w, c, 233, &[O(c)]), [I(20)]);
        call(&mut w, c, 741, &[O(c), I(HEALTH), F(10.0), I(CURRENT)]);
        assert_eq!(call(&mut w, c, 233, &[O(c)]), [I(30)]);
        // GetCreatureProperty (game.rs) reads the same.
        assert_eq!(call(&mut w, c, 738, &[O(c), I(HEALTH), I(CURRENT)]), [F(30.0)]);
        // GetCreatureAttribute: -1 for a value type outside 1 to 4.
        assert_eq!(call(&mut w, c, 248, &[O(c), I(HEALTH), I(5)]), [I(-1)]);
        // No current below 0.
        call(&mut w, c, 741, &[O(c), I(HEALTH), F(-100.0), I(CURRENT)]);
        assert_eq!(call(&mut w, c, 233, &[O(c)]), [I(0)]);
        // Mana is held to its total: 0 before a maximum is given; stamina is the same property.
        call(&mut w, c, 243, &[O(c), I(15)]);
        assert_eq!(call(&mut w, c, 242, &[O(c)]), [I(0)]);
        call(&mut w, c, 740, &[O(c), I(MANA_STAMINA), F(10.0), I(BASE)]);
        call(&mut w, c, 239, &[O(c), I(15)]);
        assert_eq!(call(&mut w, c, 242, &[O(c)]), [I(10)]);
        assert_eq!(call(&mut w, c, 244, &[O(c)]), [I(10)]);
    }

    #[test]
    fn health_of_placeables_waypoints_and_the_rest() {
        let mut w = World::default();
        let c = creature(&mut w);
        let area = w.get(c).unwrap().area;
        let p = w.add(ObjectType::Placeable, "p", "p", area, [0.0; 3]);
        let wp = w.add(ObjectType::Waypoint, "w", "w", area, [0.0; 3]);
        let item = w.add(ObjectType::Item, "i", "i", area, [0.0; 3]);
        // A placeable's maximum is SetMaxHealth's, its health left as it is.
        assert_eq!(call(&mut w, c, 233, &[O(p)]), [I(0)]);
        call(&mut w, c, 236, &[O(p), I(70)]);
        assert_eq!(call(&mut w, c, 235, &[O(p)]), [I(70)]);
        assert_eq!(call(&mut w, c, 233, &[O(p)]), [I(0)]);
        // A waypoint's health is 1, its maximum -1; an item's both -1.
        assert_eq!(call(&mut w, c, 233, &[O(wp)]), [I(1)]);
        assert_eq!(call(&mut w, c, 235, &[O(wp)]), [I(-1)]);
        assert_eq!(call(&mut w, c, 233, &[O(item)]), [I(-1)]);
        call(&mut w, c, 236, &[O(item), I(5)]);
        assert_eq!(call(&mut w, c, 235, &[O(item)]), [I(-1)]);
        // Mana, stamina and the attributes are a creature's: -1 for anything else.
        for command in [238, 240, 242, 244] {
            assert_eq!(call(&mut w, c, command, &[O(p)]), [I(-1)]);
            assert_eq!(call(&mut w, c, command, &[O(OBJECT_INVALID)]), [I(-1)]);
        }
        assert_eq!(call(&mut w, c, 248, &[O(p), I(HEALTH), I(TOTAL)]), [I(-1)]);
        call(&mut w, c, 241, &[O(p), I(40)]);
        call(&mut w, c, 239, &[O(p), I(40)]);
        assert!(w.get(p).unwrap().properties.is_empty());
    }

    /// IsDead (237) is GetHealth (233) at or below 0 for every kind of object (0x0065A3A0 and
    /// 0x0065A1E0 call the same slot +0x120); an invalid object is not dead.
    #[test]
    fn is_dead_and_get_health_agree() {
        let mut w = World::default();
        let c = creature(&mut w);
        let area = w.get(c).unwrap().area;
        let p = w.add(ObjectType::Placeable, "p", "p", area, [0.0; 3]);
        let wp = w.add(ObjectType::Waypoint, "w", "w", area, [0.0; 3]);
        let item = w.add(ObjectType::Item, "i", "i", area, [0.0; 3]);
        let check = |w: &mut World, o: u32| {
            let health = call(w, c, 233, &[O(o)]);
            let Value::Int(h) = health[0] else { panic!() };
            assert_eq!(call(w, c, 237, &[O(o)]), [I((h <= 0).into())], "object {o}, health {h}");
            h
        };
        // A creature before anything sets its health (1): alive; 0.4 truncates to 0: dead.
        assert_eq!(check(&mut w, c), 1);
        w.get_mut(c).unwrap().properties.insert((HEALTH, CURRENT), 0.4);
        w.get_mut(c).unwrap().properties.insert((HEALTH, BASE), 50.0);
        assert_eq!(check(&mut w, c), 0);
        assert_eq!(call(&mut w, c, 237, &[O(c)]), [I(1)]);
        w.get_mut(c).unwrap().properties.insert((HEALTH, CURRENT), 12.0);
        assert_eq!(check(&mut w, c), 12);
        // A placeable: its health (none set, 0); a waypoint 1; an item -1; no object -1, not dead.
        assert_eq!(check(&mut w, p), 0);
        w.get_mut(p).unwrap().state.insert("health", 30);
        assert_eq!(check(&mut w, p), 30);
        assert_eq!(check(&mut w, wp), 1);
        assert_eq!(check(&mut w, item), -1);
        assert_eq!(call(&mut w, c, 237, &[O(OBJECT_INVALID)]), [I(0)]);
        assert!(!w.creature_dead(c) && !w.creature_dead(item) && w.is_dead(item));
    }

    /// SetDead has no handler in the exe: the calling script aborts (-642), as for 649 and 650.
    #[test]
    fn set_dead_aborts_the_script() {
        let mut w = World::default();
        let c = creature(&mut w);
        let ops = vec![
            Op::Const(I(1)),
            Op::Const(O(c)),
            Op::Action { command: 729, args: 2 },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let error = Machine::default()
            .run(&script, &mut Functions::new(&mut w))
            .unwrap_err();
        assert!(error.what.contains("-642"), "{error}");
    }

    #[test]
    fn stamina_cleared_and_dead() {
        let mut w = World::default();
        let c = creature(&mut w);
        // A maximum of stamina; the current set above it is held to it, and is the mana too.
        call(&mut w, c, 241, &[O(c), I(40)]);
        assert_eq!(call(&mut w, c, 240, &[O(c)]), [I(40)]);
        call(&mut w, c, 239, &[O(c), I(55)]);
        assert_eq!(call(&mut w, c, 238, &[O(c)]), [I(40)]);
        assert_eq!(call(&mut w, c, 242, &[O(c)]), [I(40)]);
        // A lower maximum of mana takes the current down with it.
        call(&mut w, c, 245, &[O(c), I(25)]);
        assert_eq!(call(&mut w, c, 244, &[O(c)]), [I(25)]);
        assert_eq!(call(&mut w, c, 238, &[O(c)]), [I(25)]);
        // SetCreatureMaxMana sets the base: the modifier adds to it.
        call(
            &mut w,
            c,
            740,
            &[O(c), I(MANA_STAMINA), F(5.0), I(crate::properties::MODIFIER)],
        );
        call(&mut w, c, 245, &[O(c), I(25)]);
        assert_eq!(call(&mut w, c, 244, &[O(c)]), [I(30)]);
        // ClearCreatureProperties: health 1, the bases and currents to their defaults, the
        // modifiers kept.
        call(&mut w, c, 740, &[O(c), I(HEALTH), F(50.0), I(BASE)]);
        call(&mut w, c, 333, &[O(c)]);
        assert_eq!(call(&mut w, c, 233, &[O(c)]), [I(1)]);
        assert_eq!(call(&mut w, c, 235, &[O(c)]), [I(1)]);
        assert_eq!(call(&mut w, c, 240, &[O(c)]), [I(5)]);
        assert_eq!(call(&mut w, c, 238, &[O(c)]), [I(0)]);
        // IsDead is health at or below 0.
        assert_eq!(call(&mut w, c, 237, &[O(c)]), [I(0)]);
        w.get_mut(c).unwrap().properties.insert((HEALTH, CURRENT), 0.0);
        assert_eq!(call(&mut w, c, 237, &[O(c)]), [I(1)]);
        // No attack under way: the weapons' values are 0.
        assert_eq!(call(&mut w, c, 693, &[O(c), I(1)]), [F(0.0)]);
        assert_eq!(call(&mut w, c, 699, &[O(c), I(1)]), [I(0)]);
        assert_eq!(call(&mut w, c, 819, &[O(c), I(10), I(-1)]), [I(1)]);
    }

    #[test]
    fn threat_table() {
        let mut w = World::default();
        let c = creature(&mut w);
        let a = w.add(ObjectType::Creature, "a", "a", w.module(), [0.0; 3]);
        let b = w.add(ObjectType::Creature, "b", "b", w.module(), [0.0; 3]);
        call(&mut w, c, 204, &[O(c), O(a), F(5.0)]);
        call(&mut w, c, 204, &[O(c), O(b), F(3.0)]);
        call(&mut w, c, 204, &[O(c), O(b), F(4.0)]);
        assert_eq!(call(&mut w, c, 201, &[O(c)]), [I(2)]);
        // The most hated first.
        assert_eq!(call(&mut w, c, 200, &[O(c), I(0)]), [O(b)]);
        assert_eq!(call(&mut w, c, 199, &[O(c), I(1)]), [F(5.0)]);
        assert_eq!(call(&mut w, c, 198, &[O(c), O(b)]), [F(7.0)]);
        assert_eq!(call(&mut w, c, 200, &[O(c), I(5)]), [O(OBJECT_INVALID)]);
        call(&mut w, c, 203, &[O(c), O(b)]);
        assert_eq!(call(&mut w, c, 200, &[O(c), I(0)]), [O(a)]);
        call(&mut w, c, 202, &[O(c)]);
        assert_eq!(call(&mut w, c, 201, &[O(c)]), [I(0)]);
    }

    #[test]
    fn cooldowns_expire() {
        let mut w = World::default();
        let c = creature(&mut w);
        let s = |t: &str| Value::String(Arc::from(t));
        call(&mut w, c, 194, &[O(c), I(10), F(6.0), s("")]);
        assert_eq!(call(&mut w, c, 195, &[O(c), I(10), s("")]), [F(6.0)]);
        // Another item's is its own.
        assert_eq!(call(&mut w, c, 195, &[O(c), I(10), s("ring")]), [F(0.0)]);
        w.now = 4.0;
        assert_eq!(call(&mut w, c, 195, &[O(c), I(10), s("")]), [F(2.0)]);
        w.now = 7.0;
        assert_eq!(call(&mut w, c, 195, &[O(c), I(10), s("")]), [F(0.0)]);
    }

    /// IsPerceivingHostiles counts a dead hostile still in the list; IsPartyPerceivingHostiles
    /// answers the active party's for any creature, nothing for anything else (get_nearest.md).
    #[test]
    fn perceiving_hostiles_alone_and_as_a_party() {
        let mut w = World::default();
        let c = creature(&mut w);
        let area = w.get(c).unwrap().area;
        let hero = w.hero();
        w.get_mut(hero).unwrap().area = area;
        let foe = w.add(ObjectType::Creature, "foe", "foe", area, [5.0, 0.0, 0.0]);
        let thing = w.add(ObjectType::Placeable, "p", "p", area, [0.0; 3]);
        w.get_mut(foe).unwrap().state.insert("group", 1);
        w.set_dead_for_test(foe, true);
        w.get_mut(hero).unwrap().creature.perceived.push(foe);
        assert_eq!(call(&mut w, c, 164, &[O(hero)]), [I(1)]);
        assert_eq!(call(&mut w, c, 164, &[O(c)]), [I(0)]);
        assert_eq!(call(&mut w, c, 165, &[O(c)]), [I(1)]);
        assert_eq!(call(&mut w, c, 165, &[O(thing)]), [I(0)]);
        assert_eq!(call(&mut w, c, 165, &[O(OBJECT_INVALID)]), [I(0)]);
    }

    #[test]
    fn perception_tactics_and_appearance() {
        let mut w = World::default();
        let c = creature(&mut w);
        // #34: tactics are a follower's: in the pool, no rows yet.
        w.get_mut(c).unwrap().state.insert("follower_state", 2);
        let area = w.get(c).unwrap().area;
        let near = w.add(ObjectType::Creature, "n", "n", area, [10.0, 0.0, 0.0]);
        let far = w.add(ObjectType::Creature, "f", "f", area, [100.0, 0.0, 0.0]);
        w.get_mut(near).unwrap().state.insert("group", 1);
        assert_eq!(call(&mut w, c, 166, &[O(c), O(far)]), [I(0)]);
        // Flat distance: 59 m away and 100 m up is still seen; 61 m is not; one inactive is not.
        let high = w.add(ObjectType::Creature, "h", "h", area, [59.0, 0.0, 100.0]);
        let edge = w.add(ObjectType::Creature, "e", "e", area, [61.0, 0.0, 0.0]);
        assert_eq!(call(&mut w, c, 166, &[O(c), O(edge)]), [I(0)]);
        assert_eq!(call(&mut w, c, 166, &[O(c), O(high)]), [I(1)]);
        w.get_mut(high).unwrap().active = false;
        call(&mut w, c, 446, &[O(c)]);
        assert_eq!(call(&mut w, c, 166, &[O(c), O(high)]), [I(0)]);
        assert_eq!(call(&mut w, c, 166, &[O(c), O(near)]), [I(1)]);
        assert_eq!(call(&mut w, c, 170, &[O(c), O(near)]), [I(1)]);
        assert_eq!(call(&mut w, c, 164, &[O(c)]), [I(1)]);
        // Not hostile once overridden.
        call(&mut w, c, 471, &[O(near), I(0)]);
        assert_eq!(call(&mut w, c, 169, &[O(c), I(1)]), [Value::Array(OBJECTS, vec![])]);
        call(&mut w, c, 446, &[O(c)]);
        assert_eq!(call(&mut w, c, 170, &[O(c), O(near)]), [I(0)]);
        // Tactics.
        call(&mut w, c, 773, &[O(c), I(6), I(0)]);
        call(&mut w, c, 319, &[O(c), I(1), I(1), I(2), I(3), I(4), I(5)]);
        assert_eq!(call(&mut w, c, 772, &[O(c)]), [I(6)]);
        assert_eq!(call(&mut w, c, 774, &[O(c), I(1)]), [I(1)]);
        assert_eq!(call(&mut w, c, 778, &[O(c), I(1)]), [I(5)]);
        assert_eq!(call(&mut w, c, 776, &[O(c), I(2)]), [I(0)]);
        // The weapon set flips; the appearance goes back to the original.
        call(&mut w, c, 273, &[O(c), I(-1)]);
        assert_eq!(call(&mut w, c, 167, &[O(c)]), [I(1)]);
        call(&mut w, c, 178, &[O(c), I(42), I(0)]);
        assert_eq!(call(&mut w, c, 150, &[O(c)]), [I(42)]);
        call(&mut w, c, 178, &[O(c), I(-1), I(0)]);
        assert_eq!(call(&mut w, c, 150, &[O(c)]), [I(0)]);
        call(&mut w, c, 264, &[O(c), I(2)]);
        assert_eq!(call(&mut w, c, 263, &[O(c)]), [I(2)]);
    }

    #[test]
    fn print_integer_is_not_a_state() {
        // STATES' 0 ("no getter") once took PrintInteger (0) for a setter.
        let mut w = World::default();
        let c = creature(&mut w);
        call(&mut w, c, 0, &[I(7), I(0)]);
    }

    #[test]
    fn each_number_answered_once() {
        let modules: [fn(u16) -> Option<u8>; 4] = [
            crate::game::arity,
            crate::creature::arity,
            crate::combat::arity,
            crate::party::arity,
        ];
        for command in 0..=1000u16 {
            let n = modules.iter().filter(|a| a(command).is_some()).count();
            assert!(n <= 1, "{command} answered {n} times");
        }
    }

    /// abi_base's AbilityType alone: abilities 10 to 12 talents (1), 20 and 21 spells (2), 30 an item's (4).
    struct Abilities;

    impl crate::game::Data for Abilities {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            let kind = match row {
                10..=12 => 1,
                20 | 21 => 2,
                30 => 4,
                _ => return None,
            };
            (table == 1 && column == "AbilityType").then_some(kind)
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    #[test]
    fn ability_lists_by_type_and_cooldown() {
        let mut w = World::default();
        let c = creature(&mut w);
        w.get_mut(c).unwrap().abilities.extend([10, 20, 30]);
        let list = |w: &mut World, kind: i32, cooling: i32| {
            let script = Arc::new(Script::assemble(
                "test",
                vec![
                    Op::Const(I(cooling)),
                    Op::Const(I(kind)),
                    Op::Const(O(c)),
                    Op::Action { command: 859, args: 3 },
                    Op::Retn,
                ],
            ));
            let mut machine = Machine::default();
            let mut f = Functions::new(w);
            f.data = Some(&Abilities);
            machine.run(&script, &mut f).unwrap();
            machine.stack().to_vec()
        };
        assert_eq!(list(&mut w, 0, 0), [Value::Array(INTS, vec![I(10), I(20)])]);
        assert_eq!(list(&mut w, 2, 0), [Value::Array(INTS, vec![I(20)])]);
        assert_eq!(list(&mut w, 4, 0), [Value::Array(INTS, vec![])]);
        // SetCooldown on the talent for 5 s: it alone is cooling down, until the 5 s are up.
        call(&mut w, c, 194, &[O(c), I(10), F(5.0), Value::String("".into())]);
        assert_eq!(list(&mut w, 0, 1), [Value::Array(INTS, vec![I(10)])]);
        w.now = 5.0;
        assert_eq!(list(&mut w, 0, 1), [Value::Array(INTS, vec![])]);
    }

    /// #215: GetAbilityList (0x0071D920) gives each type's vector in the order its abilities were given, talents, then
    /// spells, then skills; the cooldown filter's swap-removal from the end (0x0071D580) leaves its own order.
    #[test]
    fn ability_list_keeps_each_types_order() {
        let mut w = World::default();
        let c = creature(&mut w);
        w.get_mut(c).unwrap().abilities.extend([21, 12, 20, 10, 11]);
        let list = |w: &mut World, kind: i32, cooling: i32| {
            let script = Arc::new(Script::assemble(
                "test",
                vec![
                    Op::Const(I(cooling)),
                    Op::Const(I(kind)),
                    Op::Const(O(c)),
                    Op::Action { command: 859, args: 3 },
                    Op::Retn,
                ],
            ));
            let mut machine = Machine::default();
            let mut f = Functions::new(w);
            f.data = Some(&Abilities);
            machine.run(&script, &mut f).unwrap();
            machine.stack().to_vec()
        };
        let ints = |v: &[i32]| [Value::Array(INTS, v.iter().copied().map(I).collect())];
        assert_eq!(list(&mut w, 0, 0), ints(&[12, 10, 11, 21, 20]));
        assert_eq!(list(&mut w, 1, 0), ints(&[12, 10, 11]));
        // RemoveAbility keeps the rest in order; given again, it is last.
        call(&mut w, c, 254, &[O(c), I(12)]);
        call(&mut w, c, 253, &[O(c), I(12), I(0)]);
        assert_eq!(list(&mut w, 1, 0), ints(&[10, 11, 12]));
        // 10 and 21 cooling: from [10, 11, 12, 21, 20] the walk from the end takes 20 off, keeps 21, puts 21 in 12's
        // place, then in 11's, keeps 10.
        for a in [10, 21] {
            call(&mut w, c, 194, &[O(c), I(a), F(5.0), Value::String("".into())]);
        }
        assert_eq!(list(&mut w, 0, 1), ints(&[10, 21]));
        // A cooldown under an item's tag is not the empty tag's the exe asks for.
        call(&mut w, c, 194, &[O(c), I(11), F(5.0), Value::String("potion".into())]);
        assert_eq!(list(&mut w, 1, 1), ints(&[10]));
    }

    /// #215: a tactic's item (`CommandItem`, +0xC8) beside its tag and resref: SetTacticEntry keeps it, the refresh
    /// (0x007ACDF0) copies the item's tag, resref and ability, and drops a gone item's id but not its strings; another
    /// command clears them; SetTacticPresetID's reset (0x007ABEC0) clears the item and keeps the row's objects.
    #[test]
    fn a_tactics_item_is_kept_by_id() {
        let mut w = World::default();
        let c = creature(&mut w);
        w.get_mut(c).unwrap().state.insert("follower_state", 2);
        call(&mut w, c, 773, &[O(c), I(2), I(0)]);
        let potion = item(&mut w, c, true);
        {
            let o = w.get_mut(potion).unwrap();
            o.tag = "gen_im_potion_health".into();
            o.resref = "gen_im_hlth_pot".into();
            o.item.as_mut().unwrap().ability = 200_202;
        }
        // A new row: on, no item.
        assert_eq!(tactics_of(&w, c).unwrap().entries[0], Tactic::default());
        assert_eq!(Tactic::default().command_item, OBJECT_INVALID);
        // The screen picks the potion for row 1 (a Use Item row), and a per-follower target.
        call(
            &mut w,
            c,
            319,
            &[O(c), I(1), I(1), I(1), I(1), I(TACTIC_USE_ITEM), I(-1)],
        );
        {
            let row = w.get_mut(c).unwrap().creature.tactics.get_mut(&1).unwrap();
            row.command_item = potion;
            row.target_object = Some(c);
        }
        assert!(refresh_tactic_items(&mut w, c));
        let row = &tactics_of(&w, c).unwrap().entries[0];
        assert_eq!((row.command_item, row.param), (potion, 200_202));
        assert_eq!(
            (row.item_tag.as_str(), row.item_resref.as_str()),
            ("gen_im_potion_health", "gen_im_hlth_pot")
        );
        assert_eq!(
            call(&mut w, c, 374, &[O(c), I(1)]),
            [Value::String("gen_im_potion_health".into())]
        );
        // SetTacticEntry writes its five alone.
        call(
            &mut w,
            c,
            319,
            &[O(c), I(1), I(0), I(1), I(1), I(TACTIC_USE_ITEM), I(200_202)],
        );
        let row = &tactics_of(&w, c).unwrap().entries[0];
        assert!(!row.enabled);
        assert_eq!((row.command_item, row.target_object), (potion, Some(c)));
        // The potion gone: no id, the strings kept.
        w.destroy(potion);
        refresh_tactic_items(&mut w, c);
        let row = &tactics_of(&w, c).unwrap().entries[0];
        assert_eq!(
            (row.command_item, row.item_tag.as_str()),
            (OBJECT_INVALID, "gen_im_potion_health")
        );
        // Another command: cleared.
        w.get_mut(c).unwrap().creature.tactics.get_mut(&1).unwrap().command = 4;
        refresh_tactic_items(&mut w, c);
        let row = &tactics_of(&w, c).unwrap().entries[0];
        assert!(row.item_tag.is_empty() && row.item_resref.is_empty());
        // The reset: the item and the strings gone, the objects kept, on.
        let mut t = Tactic {
            enabled: false,
            command: TACTIC_USE_ITEM,
            command_item: 7,
            item_tag: "x".into(),
            target_object: Some(3),
            condition_object: Some(4),
            ..Tactic::default()
        };
        t.reset();
        assert_eq!(
            t,
            Tactic {
                target_object: Some(3),
                condition_object: Some(4),
                ..Tactic::default()
            }
        );
        // Outside the pool: no tactics to refresh.
        let other = creature(&mut w);
        assert!(!refresh_tactic_items(&mut w, other));
    }

    /// The tactics tables as the shipped ones have the rows the test uses (137, 139, 140, 141), and abi_base: 50 a
    /// talent of UseType 4 shown in tactics with no AOE_Type, 51 a mode (UseType 2) shown, 52 a talent not shown, 60 an
    /// item's ability for an enemy (TargetType 4) shown.
    struct TacticRows;

    impl crate::game::Data for TacticRows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            let cells: &[(&str, i32)] = match (table, row) {
                // Conditions: 10 under base 1 (AI Status), 20 under base 4 (Clustered, FilterAOE), 30 not for the AI.
                (137, 10) => &[("FollowerAI", 1), ("ConditionBase", 1)],
                (137, 20) => &[("FollowerAI", 1), ("ConditionBase", 4)],
                (137, 30) => &[("FollowerAI", 0), ("ConditionBase", 1)],
                (139, 1) => &[("FollowerAI", 1), ("FilterAOE", 0)],
                (139, 4) => &[("FollowerAI", 1), ("FilterAOE", 1)],
                // Target types: Self 1, Ally 2, Enemy 3.
                (140, 1) => &[("FollowerAI", 1), ("Type", 1)],
                (140, 2) => &[("FollowerAI", 1), ("Type", 2)],
                (140, 3) => &[("FollowerAI", 1), ("Type", 4)],
                // Commands: Attack 2, Use Ability 4, Activate Mode 5, Use Item 7, Use Placeable 8, 19 a UseType 3.
                (141, 2) => &[("FollowerAI", 1), ("ValidForTarget", 68)],
                (141, 4) => &[("FollowerAI", 1), ("ValidForTarget", 262_143), ("UseType", 4)],
                (141, 5) => &[("FollowerAI", 1), ("ValidForTarget", 262_143), ("UseType", 2)],
                (141, 7) => &[
                    ("FollowerAI", 1),
                    ("ValidForTarget", 262_143),
                    ("UseType", 4),
                    ("UseItem", 1),
                ],
                (141, 8) => &[("FollowerAI", 0), ("ValidForTarget", 8)],
                (141, 19) => &[("FollowerAI", 1), ("ValidForTarget", 262_143), ("UseType", 3)],
                (1, 50) => &[("AbilityType", 1), ("UseType", 4), ("ShowIntactics", 1)],
                (1, 51) => &[("AbilityType", 1), ("UseType", 2), ("ShowIntactics", 1)],
                (1, 52) => &[("AbilityType", 1), ("UseType", 4)],
                (1, 60) => &[
                    ("AbilityType", 4),
                    ("UseType", 4),
                    ("ShowIntactics", 1),
                    ("TargetType", 4),
                ],
                _ => return None,
            };
            Some(cells.iter().find(|c| c.0 == column).map_or(0, |c| c.1))
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// #37: SetTacticEntry's validity test (0x007B0040 through 0x007AFE80, DAOLib dev/script_commands/Party.md, read
    /// 2026-10-29): FollowerAI on the four rows, ValidForTarget against the target's Type, the UseType's list; the
    /// abilities' AOE filter never on (the base condition's FollowerAI flag passed for its row) and the ability
    /// parameter not compared; the item list tests the target type's bit.
    #[test]
    fn set_tactic_entry_validity() {
        let mut w = World::default();
        let c = creature(&mut w);
        w.get_mut(c).unwrap().state.insert("follower_state", 2);
        call(&mut w, c, 773, &[O(c), I(1), I(0)]);
        // SetTacticEntry(c, 1, on, target, condition, command, param) with the tables; the row's command after.
        let set = |w: &mut World, target: i32, condition: i32, command: i32, param: i32| {
            w.get_mut(c).unwrap().creature.tactics.remove(&1);
            let args = [O(c), I(1), I(1), I(target), I(condition), I(command), I(param)];
            let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
            ops.push(Op::Action { command: 319, args: 7 });
            ops.push(Op::Retn);
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            let mut f = Functions::new(w);
            f.data = Some(&TacticRows);
            machine.run(&script, &mut f).unwrap();
            assert!(machine.stack().is_empty(), "SetTacticEntry pushes nothing");
            w.get(c).unwrap().creature.tactics.get(&1).map_or(0, |t| t.command)
        };
        // Attack: an Enemy target only (68 & 4); Self (1) and Ally (2) refused.
        assert_eq!(set(&mut w, 3, 10, 2, 0), 2);
        assert_eq!(set(&mut w, 1, 10, 2, 0), 0);
        assert_eq!(set(&mut w, 2, 10, 2, 0), 0);
        // A condition, a command without FollowerAI, an unknown target type, a UseType 3: refused.
        assert_eq!(set(&mut w, 3, 30, 2, 0), 0);
        assert_eq!(set(&mut w, 4, 10, 8, 0), 0);
        assert_eq!(set(&mut w, 9, 10, 2, 0), 0);
        assert_eq!(set(&mut w, 3, 10, 19, 0), 0);
        // Use Ability with no ability, or only one not shown in tactics: refused.
        assert_eq!(set(&mut w, 1, 10, 4, 50), 0);
        w.get_mut(c).unwrap().abilities.insert(52);
        assert_eq!(set(&mut w, 1, 10, 4, 52), 0);
        // One shown: taken, whatever the parameter (not compared) and whatever the base condition's FilterAOE
        // (condition 20's base 4 filters, but the flag 1 is passed: row 1 has no filter).
        w.get_mut(c).unwrap().abilities.insert(50);
        assert_eq!(set(&mut w, 1, 10, 4, 999), 4);
        assert_eq!(set(&mut w, 3, 20, 4, 50), 4);
        // A mode: with no mode refused, with one taken.
        assert_eq!(set(&mut w, 1, 10, 5, 0), 0);
        w.get_mut(c).unwrap().abilities.insert(51);
        assert_eq!(set(&mut w, 1, 10, 5, 0), 5);
        // Use Item: the party's inventory holds an enemy-target item; taken for Enemy, refused for Self.
        assert_eq!(set(&mut w, 3, 10, 7, -1), 0);
        let party = w.party();
        let i = item(&mut w, c, true);
        w.get_mut(c).unwrap().inventory.retain(|&x| x != i);
        w.get_mut(party).unwrap().inventory.push(i);
        w.get_mut(i).unwrap().item.as_mut().unwrap().ability = 60;
        assert_eq!(set(&mut w, 3, 10, 7, -1), 7);
        assert_eq!(set(&mut w, 1, 10, 7, -1), 0);
    }

    fn item(world: &mut World, holder: u32, droppable: bool) -> u32 {
        let area = world.get(holder).unwrap().area;
        let id = world.add(ObjectType::Item, "i", "i", area, [0.0; 3]);
        world.get_mut(id).unwrap().item = Some(crate::items::ItemData {
            base_item: 1,
            material: 0,
            material_progress: 0,
            stack: 1,
            owner: holder,
            droppable,
            stealable: false,
            indestructible: false,
            irremovable: false,
            plot: false,
            unique: false,
            damaged: false,
            made: false,
            heraldry: 0,
            value: 0,
            ability: 0,
            applied: Vec::new(),
            props: Default::default(),
            runes: Vec::new(),
        });
        world.get_mut(holder).unwrap().inventory.push(id);
        id
    }

    #[test]
    fn body_bag_spawned_for_the_dead_with_loot() {
        let mut w = World::default();
        let c = creature(&mut w);
        w.get_mut(c).unwrap().position = [3.0, 4.0, 5.0];
        // Alive, or dead with nothing to loot: no bag (unless forced).
        call(&mut w, c, 672, &[O(c), I(0)]);
        w.set_dead_for_test(c, true);
        call(&mut w, c, 672, &[O(c), I(0)]);
        assert_eq!(call(&mut w, c, 827, &[O(c)]), [O(OBJECT_INVALID)]);
        // Dead with a droppable item: a bag at its place, empty: its items stay on the creature
        // until the bag is opened or the corpse decays.
        let kept = item(&mut w, c, false);
        let loot = item(&mut w, c, true);
        call(&mut w, c, 672, &[O(c), I(0)]);
        let [O(bag)] = call(&mut w, c, 827, &[O(c)])[..] else {
            panic!()
        };
        let b = w.get(bag).unwrap();
        assert_eq!(
            (b.kind, b.resref.as_str(), b.position),
            (ObjectType::Placeable, BODY_BAG, [3.0, 4.0, 5.0])
        );
        assert!(b.inventory.is_empty());
        assert_eq!(w.get(loot).unwrap().item.as_ref().unwrap().owner, c);
        assert_eq!(w.get(c).unwrap().inventory, [kept, loot]);
        // Spawned again, the same bag; forced, a living creature gets one too.
        call(&mut w, c, 672, &[O(c), I(0)]);
        assert_eq!(call(&mut w, c, 827, &[O(c)]), [O(bag)]);
        let living = creature(&mut w);
        call(&mut w, living, 672, &[O(living), I(1)]);
        assert_ne!(call(&mut w, living, 827, &[O(living)]), [O(OBJECT_INVALID)]);
        // A bag destroyed is no longer its creature's.
        w.destroy(bag);
        assert_eq!(call(&mut w, c, 827, &[O(c)]), [O(OBJECT_INVALID)]);
    }

    #[test]
    fn the_threat_tables_cap_and_floor() {
        // UpdateThreatTable as threatsystem.md reads the exe (0x00741D80).
        let mut t = Vec::new();
        for (enemy, threat) in [(1, 5.0), (2, 4.0), (3, 3.0), (4, 2.0), (5, 1.0)] {
            update_threat(&mut t, enemy, threat);
        }
        // At 5, a newcomer below the fifth is not taken; one at least as much is, to 6.
        update_threat(&mut t, 6, 0.5);
        assert_eq!(t.len(), 5);
        update_threat(&mut t, 6, 1.0);
        assert_eq!(t.len(), 6);
        // At 6 a newcomer goes in and the 6th-ranked out, whoever is lowest.
        update_threat(&mut t, 7, 0.1);
        assert_eq!(t.iter().map(|e| e.0).collect::<Vec<_>>(), [1, 2, 3, 4, 5, 7]);
        // An update at 6 erases the 6th-ranked: back to 5.
        update_threat(&mut t, 1, -100.0);
        assert_eq!(t.iter().map(|e| e.0).collect::<Vec<_>>(), [2, 3, 4, 5, 7]);
        // A threat never below 0; a negative change for a newcomer is a 0 entry.
        let mut t = Vec::new();
        update_threat(&mut t, 9, -3.0);
        assert_eq!(t, [(9, 0.0, 0.0)]);
        // At 5 the newcomer is held to the fifth's stored plus proximity (0x00741D80 adds +4 and +8).
        let mut t = vec![
            (1, 90.0, 0.0),
            (2, 80.0, 0.0),
            (3, 70.0, 0.0),
            (4, 60.0, 0.0),
            (5, 1.0, 50.0),
        ];
        update_threat(&mut t, 6, 10.0);
        assert_eq!(t.len(), 5);
        update_threat(&mut t, 6, 51.0);
        assert_eq!(t[4..], [(5, 1.0, 50.0), (6, 51.0, 0.0)]);
        // Ties keep their order, as the exe's insertion sort (0x00741610) keeps them.
        let mut t = Vec::new();
        for enemy in [3, 1, 2] {
            update_threat(&mut t, enemy, 4.0);
        }
        assert_eq!(t.iter().map(|e| e.0).collect::<Vec<_>>(), [3, 1, 2]);
    }

    #[test]
    fn threat_decays_and_nears_each_frame() {
        let mut w = World::default();
        let c = creature(&mut w);
        let far = w.add(ObjectType::Creature, "far", "far", w.module(), [90.0, 0.0, 0.0]);
        let near = w.add(ObjectType::Creature, "near", "near", w.module(), [30.0, 0.0, 5.0]);
        call(&mut w, c, 204, &[O(c), O(far), F(20.0)]);
        call(&mut w, c, 204, &[O(c), O(near), F(10.0)]);
        w.get_mut(c).unwrap().properties.insert((40, BASE), -0.5);
        let run = |w: &mut World, ms: f32| decay_threat(&mut Functions::new(w), ms);
        // Out of combat: nothing.
        run(&mut w, 1000.0);
        assert_eq!(w.get(c).unwrap().creature.threat, [(far, 20.0, 0.0), (near, 10.0, 0.0)]);
        w.get_mut(c).unwrap().state.insert("combat_state", 2);
        run(&mut w, 2000.0);
        // Decayed 1.0; the flat distance 30 gives 50; the near one now leads.
        let t = w.get(c).unwrap().creature.threat.clone();
        assert_eq!(t, [(near, 9.0, 50.0), (far, 19.0, 0.0)]);
        assert_eq!(call(&mut w, c, 200, &[O(c), I(0)]), [O(near)]);
        assert_eq!(call(&mut w, c, 198, &[O(c), O(near)]), [F(59.0)]);
        // A non-combatant is left alone.
        w.get_mut(c).unwrap().state.insert("combatant", 1);
        run(&mut w, 2000.0);
        assert_eq!(w.get(c).unwrap().creature.threat, t);
        w.get_mut(c).unwrap().state.insert("combatant", 0);
        // Never below 0, and an entry at 0 stays.
        run(&mut w, 100000.0);
        let t = &w.get(c).unwrap().creature.threat;
        assert_eq!((t[0].1, t[1].1, t.len()), (0.0, 0.0, 2));
    }

    #[test]
    fn threat_on_a_creature_alone_the_enemy_unchecked() {
        let mut w = World::default();
        let c = creature(&mut w);
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), [0.0; 3]);
        call(&mut w, c, 204, &[O(c), O(OBJECT_INVALID), F(2.0)]);
        assert_eq!(call(&mut w, c, 201, &[O(c)]), [I(1)]);
        assert_eq!(call(&mut w, c, 198, &[O(c), O(OBJECT_INVALID)]), [F(2.0)]);
        call(&mut w, c, 204, &[O(p), O(c), F(2.0)]);
        assert_eq!(call(&mut w, c, 201, &[O(p)]), [I(0)]);
        assert_eq!(call(&mut w, c, 199, &[O(c), I(-1)]), [F(0.0)]);
    }

    #[test]
    fn tactics_counted_from_one_presets_loaded() {
        let mut w = World::default();
        let c = creature(&mut w);
        // #34: tactics are a follower's: in the pool, no rows yet.
        w.get_mut(c).unwrap().state.insert("follower_state", 2);
        let entry = |i: i32| [O(c), I(i), I(1), I(2), I(3), I(4), I(5)];
        // No tactics yet: out of range, not set; the target object 0 out of range.
        call(&mut w, c, 319, &entry(1));
        assert_eq!(call(&mut w, c, 776, &[O(c), I(1)]), [I(0)]);
        assert_eq!(call(&mut w, c, 372, &[O(c), I(1)]), [O(0)]);
        assert_eq!(call(&mut w, c, 373, &[O(c), I(1)]), [O(OBJECT_INVALID)]);
        // Two tactics: 1 and 2 taken, 0 and 3 not.
        call(&mut w, c, 773, &[O(c), I(2), I(1)]);
        for i in 0..=3 {
            call(&mut w, c, 319, &entry(i));
        }
        let conditions: Vec<_> = (0..=3).map(|i| call(&mut w, c, 776, &[O(c), I(i)])).collect();
        assert_eq!(conditions, [[I(0)], [I(3)], [I(3)], [I(0)]]);
        // A row given no object answers its constructor's 0 (0x007AD310), both getters.
        assert_eq!(call(&mut w, c, 372, &[O(c), I(1)]), [O(0)]);
        assert_eq!(call(&mut w, c, 373, &[O(c), I(1)]), [O(0)]);
        // Shrunk, the second is gone; a negative count changes nothing.
        call(&mut w, c, 773, &[O(c), I(1), I(0)]);
        call(&mut w, c, 773, &[O(c), I(-1), I(0)]);
        assert_eq!(call(&mut w, c, 772, &[O(c)]), [I(1)]);
        assert_eq!(call(&mut w, c, 776, &[O(c), I(2)]), [I(0)]);
        // A preset not added: nothing. Added: the tactics reset, enabled.
        call(&mut w, c, 366, &[O(c), I(8)]);
        assert_eq!(call(&mut w, c, 365, &[O(c)]), [I(0)]);
        call(&mut w, c, 367, &[O(c), I(8)]);
        call(&mut w, c, 366, &[O(c), I(8)]);
        assert_eq!(call(&mut w, c, 365, &[O(c)]), [I(8)]);
        // Reset enabled, but IsTacticEnabled wants a target, a condition and a command too (#34).
        assert_eq!(call(&mut w, c, 774, &[O(c), I(1)]), [I(0)]);
        assert_eq!(call(&mut w, c, 776, &[O(c), I(1)]), [I(0)]);
        // A placeable has none.
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), [0.0; 3]);
        call(&mut w, c, 773, &[O(p), I(3), I(0)]);
        assert_eq!(call(&mut w, c, 772, &[O(p)]), [I(0)]);
    }

    #[test]
    fn rank_strength_permanent_death_and_the_cast_record() {
        let mut w = World::default();
        let c = creature(&mut w);
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), [0.0; 3]);
        assert_eq!(call(&mut w, c, 700, &[O(c)]), [I(0)]);
        assert_eq!(call(&mut w, c, 700, &[O(p)]), [I(-1)]);
        assert_eq!(call(&mut w, c, 354, &[O(p)]), [I(0)]);
        // GetWeaponStrengthModifier: -0.1 always, the handler's default; 693 and 703 keep it for
        // an attacker or (703) a target that is no creature, 699 its -1.
        assert_eq!(call(&mut w, c, 701, &[O(c), I(1)]), [F(-0.1)]);
        assert_eq!(call(&mut w, c, 701, &[O(p), I(0)]), [F(-0.1)]);
        assert_eq!(call(&mut w, c, 693, &[O(p), I(1)]), [F(-0.1)]);
        assert_eq!(call(&mut w, c, 703, &[O(c), O(p), I(1)]), [F(-0.1)]);
        assert_eq!(call(&mut w, c, 703, &[O(c), O(c), I(1)]), [F(0.0)]);
        assert_eq!(call(&mut w, c, 699, &[O(p), I(1)]), [I(-1)]);
        // GetCanDiePermanently: not for a placeable, nor a member of the pool out of the party.
        assert_eq!(call(&mut w, c, 184, &[O(c)]), [I(1)]);
        assert_eq!(call(&mut w, c, 184, &[O(p)]), [I(0)]);
        call(&mut w, c, 706, &[O(c), I(2)]);
        assert_eq!(call(&mut w, c, 184, &[O(c)]), [I(0)]);
        // SetAbilityResult: nothing with no command under way; else the record, which the impact
        // gives back in its int 1.
        call(&mut w, c, 715, &[O(c), I(3), I(1)]);
        assert!(w.get(c).unwrap().creature.cast.is_none());
        w.get_mut(c).unwrap().current = Some(crate::commands::CommandData {
            ints: vec![10500],
            ..Default::default()
        });
        call(&mut w, c, 715, &[O(c), I(3), I(1)]);
        let record = w.get(c).unwrap().creature.cast;
        assert_eq!(
            record,
            Some(CastRecord {
                ability: 10500,
                target: OBJECT_INVALID,
                resistance: 3,
                hits: 1,
                projectile_target: 1,
                ..CastRecord::RESET
            })
        );
        crate::ability::cast_impact(&mut w, c, 10500, c, OBJECT_INVALID, [0.0; 3], &[]);
        let (_, q) = w.next_due_to().unwrap();
        assert_eq!(q.event.ints, [10500, 3, 0, 0]);
    }

    /// A save's tactics put back: refused for a creature with no tactics object (outside the pool), else the scripts read
    /// them as saved (rows from 1, the objects and the item, the party AI switch, the preset id).
    #[test]
    fn saved_tactics_are_restored_and_read_by_the_scripts() {
        let mut w = World::default();
        let c = creature(&mut w);
        assert!(!restore_tactics(&mut w, c, TacticsData::default()));
        assert_eq!(tactics_of(&w, c), None);
        w.get_mut(c).unwrap().state.insert("follower_state", 2);
        let t = |command| Tactic {
            enabled: true,
            target_type: 2,
            condition: 3,
            command,
            param: 5,
            target_object: Some(40),
            condition_object: None,
            command_item: OBJECT_INVALID,
            item_tag: "potion".into(),
            item_resref: "gen_im_potion".into(),
        };
        let data = TacticsData {
            enabled: true,
            dirty: false,
            preset_type: 2,
            preset_index: 1,
            entries: vec![t(7), t(8)],
            presets: vec![3, 9],
            custom: vec![vec![t(1)], Vec::new(), Vec::new()],
        };
        assert!(restore_tactics(&mut w, c, data.clone()));
        assert_eq!(tactics_of(&w, c), Some(data.clone()));
        assert_eq!(call(&mut w, c, 772, &[O(c)]), [I(2)]);
        assert_eq!(call(&mut w, c, 365, &[O(c)]), [I(9)], "PresetIdList[PresetIndex]");
        assert_eq!(call(&mut w, c, 777, &[O(c), I(2)]), [I(8)]);
        assert_eq!(call(&mut w, c, 372, &[O(c), I(1)]), [O(40)]);
        assert_eq!(call(&mut w, c, 373, &[O(c), I(1)]), [O(0)]);
        assert_eq!(call(&mut w, c, 374, &[O(c), I(1)]), [Value::String("potion".into())]);
        // A dirty preset answers 0; Enabled off is the party AI off, and GetNumTactics 0 with it.
        let dirty = TacticsData {
            dirty: true,
            enabled: false,
            ..data
        };
        assert!(restore_tactics(&mut w, c, dirty));
        assert_eq!(call(&mut w, c, 365, &[O(c)]), [I(0)]);
        assert_eq!(call(&mut w, c, 772, &[O(c)]), [I(0)]);
        assert!(w.get(c).unwrap().creature.party_ai_off);
    }
}
