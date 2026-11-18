//! `CCCreature`'s records: the fields a creature's class and the objects it owns (its appearance, its stats, its equipment
//! and its model holder) hold, a record a concern, each with the constructor's values as its `Default`.
//!
//! `CCCreature::CCCreature` (0x006B9ED0) stores EBX, 0 from 0x006B9F1C, and EDI, -1 from 0x006BA1DB, into most of them, and
//! then runs `CCCreature::InitMembers` (0x006B4070, CALL at 0x006BA75B), which stores ESI, 0 from 0x006B40BA, into the
//! rest. Each field's doc gives its offset and the store that makes it.

use crate::world::state::record;

/// What its template made a creature (`CCCreature`): its rank, its loot, its combatant type, its packages, its kind and its
/// importance, read by the scripts' getters and the update.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    /// Its rank (+0x4B0, an `Attribute<int>`): 0 as made (0x006B9FE4); the template's Rank and SetCreatureRank write it.
    pub rank: i32,
    /// Its treasure category (+0xBD0): 0 as made (0x006B44DE); the template's TreasureCategory writes it.
    pub treasure_category: i32,
    /// Its combatant type (+0xBD4): 0 as made (0x006B44E4), a combatant; the template's Combatant writes it, and a creature
    /// whose word is not 0 skips the update's combatant block.
    pub combatant: i32,
    /// No permanent death (+0xBD8, an int every reader asks only whether it is 0): 0 as made (0x006B44F6); the
    /// template's and the instance's NoPermDeath write it, and GetCanDiePermanently answers TRUE only while it is 0.
    pub no_permanent_death: bool,
    /// Its package (+0x7E8): 0 as made (0x006B418E); the template's Package writes it.
    pub package: i32,
    /// Its AI package (+0x7EC): 0 as made (0x006B4194); the template's PackageAI writes it.
    pub package_ai: i32,
    /// Its character type (+0x7D4, a byte): 0 as made (0x006B453E, over the 0xFF of 0x006B419A); the template's CharType
    /// writes it, and a player's character (`CCPlayer`) sets 1.
    pub char_type: i32,
    /// Its importance (+0xCF8): 0 as made (0x006BA73D); `CCCreature::ReadFields` (0x006C06F0, the store at 0x006C076A)
    /// and the save's `LoadFromStruct` (0x006BE980, field 0x3F87 at 0x006BEA00) write it, `SaveToStruct` (0x006B2470,
    /// 0x006B24CB) writes it back, and the area's importance filter weighs it.
    pub importance: i32,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            rank: 0,
            treasure_category: 0,
            combatant: 0,
            no_permanent_death: false,
            package: 0,
            package_ai: 0,
            char_type: crate::world::creature::char_type::NO_CHAR_TYPE,
            importance: 0,
        }
    }
}

crate::record! { Profile {
    rank: Int;
    treasure_category: Int;
    combatant: Int;
    no_permanent_death: Flag;
    package: Int;
    package_ai: Int;
    char_type: Int;
    importance: Int;
} }

/// Who a creature is (its appearance's gender, `CAppearance` at +0x7B0, and its stats' race, `CCCreatureStats` at +0x7C4):
/// what its model, its name and its voice are chosen by.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Identity {
    /// Its gender (the appearance's byte +0x50): 0 as made ([`crate::world::creature::appearance::GENDER_CONSTRUCTED`],
    /// 0x0074A497); written only through `CAppearance::SetGender` (0x00747B50), which stores 1 to 3
    /// ([`crate::world::creature::appearance::set_gender`]).
    pub gender: i32,
    /// Its racial type (the stats' `Attribute<int>` +0xB0): 0 as made (0x0071E9F5); the template's Race and SetRacialType
    /// write it.
    pub race: i32,
}

crate::record! { Identity {
    gender: Int;
    race: Int;
} }

/// How a creature hides (`CCCreature`): its stealth mode and whether the Survival skill can track it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Concealment {
    /// Its stealth mode (+0x7F0, an int stored as given by `SetStealthEnabled` 0x006A2400): 0 as made (0x006B4545).
    pub stealth_mode: i32,
    /// Its trackable word (+0xB94, an int stored as given by SetCreatureCanBeTracked): 1 as made (0x006BA5B0); the
    /// template's and the instance's Trackable write it.
    pub trackable: i32,
}

impl Concealment {
    /// Whether it is stealthed: its stealth mode is not 0.
    pub fn stealthed(&self) -> bool {
        self.stealth_mode != 0
    }
}

impl Default for Concealment {
    fn default() -> Self {
        Self {
            stealth_mode: 0,
            trackable: 1,
        }
    }
}

crate::record! { Concealment {
    stealth_mode: Int;
    trackable: Int;
} }

/// How a creature's movement controller meets other bodies (`CCCreature`): its ghost word, its controller interaction count
/// and the controller's interaction flag as last applied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Controller {
    /// Its ghost word (+0xC90, an int stored as given by `SetGhost` 0x006BBFC0): 0 as made (0x006BA6CA); a ghost is met by
    /// no other creature's sweep.
    pub ghost: i32,
    /// Its controller interaction count (+0x778): 1 as made (0x006BA3A4); `SetControllerInteractionCount` (0x0069EBB0)
    /// writes its low byte, and 0 or less is EXCLUDE.
    pub interaction_count: i32,
    /// The physics controller's interaction flag as last applied (`CCCreature::ApplyControllerInteraction` 0x0069EB60):
    /// INCLUDE or EXCLUDE, none before the first call, when the controller's creation applies what the state is then
    /// ([`crate::ai::movement::controller_included`]).
    pub included: Option<bool>,
}

impl Controller {
    /// Whether it is a ghost: its ghost word is not 0.
    pub fn is_ghost(&self) -> bool {
        self.ghost != 0
    }
}

impl Default for Controller {
    fn default() -> Self {
        Self {
            ghost: 0,
            interaction_count: 1,
            included: None,
        }
    }
}

crate::record! { Controller {
    ghost: Int;
    interaction_count: Int;
    included: MaybeFlag;
} }

/// Whether a creature stands as a statue (`CCCreature`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Statue {
    /// The statue byte (+0xC94): off as made (0x006BA6D0); written only through `CCCreature::SetIsStatue` (0x0069F4A0,
    /// [`crate::world::creature::setters::set_is_statue`]).
    pub is_statue: bool,
}

crate::record! { Statue {
    is_statue: Flag;
} }

/// Whether the player can take control of a creature (`CCCreature`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Control {
    /// The controllable byte (+0x7F9): on as made (0x006BA402); `ForScript_SetControllable` (0x006A5F46) writes it.
    pub controllable: bool,
}

impl Default for Control {
    fn default() -> Self {
        Self { controllable: true }
    }
}

crate::record! { Control {
    controllable: Flag;
} }

/// A creature's link to what it summoned (`CCCreature`), which the pool member's refresh sets from its summon effect.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SummonLink {
    /// `IsSummonedCreature` (+0x604, an `Attribute<bool>`): off as made (0x006BA1CE).
    pub is_summoned: bool,
    /// `SummonedCreatureID` (+0x614, an `Attribute<unsigned int>`): -1 as made (0x006BA1E5), none.
    pub summoned_creature: Option<u32>,
}

crate::record! { SummonLink {
    is_summoned: Flag;
    summoned_creature: Object;
} }

/// Whether the area map shows a creature as an ally (`CCCreature`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AllyMarker {
    /// `ShowAsAllyOnMap` (+0xCB4, an `Attribute<bool>`): off as made (0x006BA6F2); ShowAsAllyOnMap writes it.
    pub show_as_ally_on_map: bool,
}

crate::record! { AllyMarker {
    show_as_ally_on_map: Flag;
} }

/// A creature's gear as the rules ask of it (its equipment's active set, `Equipment` at +0xBE0, and `CCCreature`'s own):
/// which weapon set is out, whether the player may change it, and what an item's usability script answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gear {
    /// Its active weapon set (the equipment's `Attribute` +0x10): 0 as made (`Equipment::Equipment` 0x00798C60, its value
    /// stored at 0x00798CE3); `SwitchWeaponSet` and a save write it.
    pub active_weapon_set: i32,
    /// `CanChangeEquipment` (+0x5F4, an `Attribute<bool>`): on as made (0x006BA1B9); SetCanChangeEquipment and the pool
    /// member's refresh write it.
    pub can_change_equipment: bool,
    /// Its item condition result (+0xC70): 0 as made (0x006BA67D); an item's usability test clears it and its script's
    /// SetCanUseItem writes it.
    pub item_condition_result: i32,
}

impl Default for Gear {
    fn default() -> Self {
        Self {
            active_weapon_set: 0,
            can_change_equipment: true,
            item_condition_result: 0,
        }
    }
}

crate::record! { Gear {
    active_weapon_set: Int;
    can_change_equipment: Flag;
    item_condition_result: Int;
} }

/// What a creature leaves when it dies (`CCCreature`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Corpse {
    /// Its body bag (+0x790): -1 as made (0x006BA3B4), none; its death's body bag and a save write it.
    pub body_bag: Option<u32>,
}

crate::record! { Corpse {
    body_bag: Object;
} }

/// What a creature's voice plays (`CCCreature`): its sound set, its appearance's default one, and whether its sound set's
/// table's probabilities are passed over.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Voice {
    /// Its sound set's name (+0x96C, a wide string): empty as made; the template's SoundSet and SetSoundSet write it.
    pub sound_set: String,
    /// The default sound set its appearance gives (+0x988, a wide string): empty as made.
    pub default_sound_set: String,
    /// Whether its sound set's table's probabilities are passed over (+0x969): off as made (0x006BA493).
    pub ignores_probabilities: bool,
}

crate::record! { Voice {
    sound_set: Text;
    default_sound_set: Text;
    ignores_probabilities: Flag;
} }

/// Whether a creature is hostile to the party (`CCCreature`): the cached answer the cursor's kinds read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hostility {
    /// `IsHostile` (+0x4E8, an `Attribute<bool>`): off as made (0x006BA02E); `OnGroupChanged` (0x006B8250) and the group
    /// hostility refresh write it.
    pub is_hostile: bool,
}

crate::record! { Hostility {
    is_hostile: Flag;
} }

/// The level of detail a creature's model draws (its model holder's, `AnimBase`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelLevels {
    /// The level the band it was last handed draws (`AnimBase` +0x150): -1 as made (`AnimBase::AnimBase` 0x00A60B50, at
    /// 0x00A60C7C), none; `AnimBase::LodLevelFromBand` (0x00A5D5D0) writes it ([`crate::rendering::lod_band::set_band`]).
    pub level: Option<i32>,
}

crate::record! { ModelLevels {
    level: MaybeInt;
} }

impl crate::game::combat::CreatureData {
    /// The creature's records, each by its name and as its fields' view ([`record::view`]): what the remote control prints.
    pub fn records(&self) -> Vec<(&'static str, record::Value)> {
        use record::{Value::Record as R, view};
        vec![
            ("profile", R(view(&self.profile))),
            ("identity", R(view(&self.identity))),
            ("concealment", R(view(&self.concealment))),
            ("controller", R(view(&self.controller))),
            ("statue", R(view(&self.statue))),
            ("control", R(view(&self.control))),
            ("summon_link", R(view(&self.summon_link))),
            ("ally_marker", R(view(&self.ally_marker))),
            ("gear", R(view(&self.gear))),
            ("corpse", R(view(&self.corpse))),
            ("voice", R(view(&self.voice))),
            ("hostility", R(view(&self.hostility))),
            ("model_levels", R(view(&self.model_levels))),
            ("lifecycle", R(view(&self.lifecycle))),
        ]
    }

    /// One field of the creature's records stored by its path (`profile.rank`), as [`record::set`] stores one; false for
    /// a path no record of the creature has.
    pub fn set_field(&mut self, path: &str, value: record::Value) -> bool {
        use record::set;
        let (name, rest) = path.split_once('.').unwrap_or((path, ""));
        match name {
            "profile" => set(&mut self.profile, rest, value),
            "identity" => set(&mut self.identity, rest, value),
            "concealment" => set(&mut self.concealment, rest, value),
            "controller" => set(&mut self.controller, rest, value),
            "statue" => set(&mut self.statue, rest, value),
            "control" => set(&mut self.control, rest, value),
            "summon_link" => set(&mut self.summon_link, rest, value),
            "ally_marker" => set(&mut self.ally_marker, rest, value),
            "gear" => set(&mut self.gear, rest, value),
            "corpse" => set(&mut self.corpse, rest, value),
            "voice" => set(&mut self.voice, rest, value),
            "hostility" => set(&mut self.hostility, rest, value),
            "model_levels" => set(&mut self.model_levels, rest, value),
            "lifecycle" => set(&mut self.lifecycle, rest, value),
            _ => false,
        }
    }

    /// The value of a field of the creature's records by its path, as [`Self::set_field`] names it.
    pub fn field(&self, path: &str) -> Option<record::Value> {
        use record::get;
        let (name, rest) = path.split_once('.').unwrap_or((path, ""));
        match name {
            "profile" => get(&self.profile, rest),
            "identity" => get(&self.identity, rest),
            "concealment" => get(&self.concealment, rest),
            "controller" => get(&self.controller, rest),
            "statue" => get(&self.statue, rest),
            "control" => get(&self.control, rest),
            "summon_link" => get(&self.summon_link, rest),
            "ally_marker" => get(&self.ally_marker, rest),
            "gear" => get(&self.gear, rest),
            "corpse" => get(&self.corpse, rest),
            "voice" => get(&self.voice, rest),
            "hostility" => get(&self.hostility, rest),
            "model_levels" => get(&self.model_levels, rest),
            "lifecycle" => get(&self.lifecycle, rest),
            _ => None,
        }
    }

    /// The record and field that own a key by name, where a record of the creature declares it: a field's name in any
    /// of its records, or a record's name (see `Object::insert_state`).
    pub fn owns(key: &str) -> Option<(&'static str, &'static str)> {
        use record::Record;
        fn find<R: Record>(record: &'static str, key: &str) -> Option<(&'static str, &'static str)> {
            let field = key
                .strip_prefix(record)
                .and_then(|k| k.strip_prefix('.'))
                .unwrap_or(key);
            if key == record {
                return Some((record, ""));
            }
            R::FIELDS.iter().find(|f| f.name == field).map(|f| (record, f.name))
        }
        find::<Profile>("profile", key)
            .or_else(|| find::<Identity>("identity", key))
            .or_else(|| find::<Concealment>("concealment", key))
            .or_else(|| find::<Controller>("controller", key))
            .or_else(|| find::<Statue>("statue", key))
            .or_else(|| find::<Control>("control", key))
            .or_else(|| find::<SummonLink>("summon_link", key))
            .or_else(|| find::<AllyMarker>("ally_marker", key))
            .or_else(|| find::<Gear>("gear", key))
            .or_else(|| find::<Corpse>("corpse", key))
            .or_else(|| find::<Voice>("voice", key))
            .or_else(|| find::<Hostility>("hostility", key))
            .or_else(|| find::<crate::world::state::object::Lifecycle>("lifecycle", key))
            .or_else(|| find::<ModelLevels>("model_levels", key))
    }
}
