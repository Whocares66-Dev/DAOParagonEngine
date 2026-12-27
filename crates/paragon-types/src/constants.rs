//! Canonical Dragon Age: Origins engine IDs shared between `paragon-core`, `paragon-wasm`, and `paragon-mod-sdk`.
//!
//! Keeping these IDs in `paragon-types` guarantees a single source of truth across the host engine and all
//! sandboxed WASM mods so command, property, ability, and effect numbers can never drift.

/// `commands.gda` / `script.ldf` `COMMAND_TYPE_*` values.
pub mod command {
    pub const ATTACK: i32 = 1;
    pub const JUMP_TO_OBJECT: i32 = 9;
    pub const JUMP_TO_LOCATION: i32 = 10;
    pub const WAIT: i32 = 13;
    pub const PLAY_ANIMATION: i32 = 14;
    pub const START_CONVERSATION: i32 = 18;
    pub const MOVE_TO_LOCATION: i32 = 20;
    pub const MOVE_TO_OBJECT: i32 = 21;
    pub const MOVE_TO_POINTS: i32 = 22;
    pub const USE_ABILITY: i32 = 25;
    pub const EQUIP_ITEM: i32 = 29;
    pub const UNEQUIP_ITEM: i32 = 30;
    pub const USE_OBJECT: i32 = 31;
    pub const EXECUTE_EFFECT: i32 = 32;
    pub const DRIVE: i32 = 33;
    pub const INTERACT: i32 = 37;
    pub const DEATHBLOW: i32 = 38;
    pub const SHEATHING: i32 = 39;
    pub const SWITCH_WEAPON_SETS: i32 = 40;
    pub const TURN: i32 = 41;
    pub const FLY: i32 = 42;

    /// Returns `true` if `kind` is a pure locomotion command (`MoveToLocation`, `MoveToObject`, `MoveToPoints`, `Drive`).
    pub const fn is_movement(kind: i32) -> bool {
        matches!(kind, MOVE_TO_LOCATION | MOVE_TO_OBJECT | MOVE_TO_POINTS | DRIVE)
    }
}

/// `properties.gda` row IDs and UI mapping categories.
pub mod property {
    pub const STRENGTH: i32 = 1;
    pub const DEXTERITY: i32 = 2;
    pub const WILLPOWER: i32 = 3;
    pub const MAGIC: i32 = 4;
    pub const CUNNING: i32 = 5;
    pub const CONSTITUTION: i32 = 6;
    pub const HEALTH: i32 = 7;
    pub const MANA_STAMINA: i32 = 8;
    pub const ATTACK: i32 = 9;
    pub const DEFENSE: i32 = 10;
    pub const ARMOR: i32 = 11;
    pub const SPELLPOWER: i32 = 13;
    pub const LEVEL: i32 = 15;
    pub const MELEE_CRIT_CHANCE: i32 = 21;
    pub const RANGED_CRIT_CHANCE: i32 = 23;
    pub const MENTAL_RESISTANCE: i32 = 24;
    pub const RANGED_AIM_SPEED: i32 = 24;
    pub const PHYSICAL_RESISTANCE: i32 = 25;
    pub const CURRENT_CLASS: i32 = 27;
    pub const ATTACK_SPEED_MODIFIER: i32 = 31;
    pub const OFFHAND_DAMAGE: i32 = 49;
    pub const MAINHAND_DAMAGE: i32 = 50;
    pub const ARMOR_PENETRATION: i32 = 53;

    /// `properties.gda` `UIMapping` display categories on the character sheet.
    pub mod ui_mapping {
        pub const RAW_RESISTANCE: i32 = 1;
        pub const PERCENT_RESISTANCE: i32 = 3;
    }
}

/// `abi_base.gda` `abilitytype` categories and common skill rank ability chains.
pub mod ability {
    pub const SPELL: i32 = 2;
    pub const TALENT: i32 = 3;
    pub const ITEM: i32 = 4;
    pub const SKILL: i32 = 5;

    /// Combat Tactics ranks 1..=4 (`abi_base.gda`).
    pub const COMBAT_TACTICS_RANKS: [i32; 4] = [100_110, 100_111, 100_112, 100_113];
    /// Survival ranks 1..=4 (`abi_base.gda`).
    pub const SURVIVAL_RANKS: [i32; 4] = [100_051, 100_052, 100_053, 100_054];
}

/// `m2da_base.gda` table IDs commonly queried via `host-ecs::m2da_*`.
pub mod table {
    pub const ABILITIES: i32 = 1;
    pub const APPEARANCE: i32 = 2;
    pub const RULES_CLASSES: i32 = 3;
    pub const ITEMS: i32 = 6;
    pub const PROPERTIES: i32 = 98;
    pub const ITEMSTATDEFINES: i32 = 109;
    pub const ITEMSTATS: i32 = 110;
    pub const SPELL_CONJURE_SPEEDS: i32 = 135;
    pub const EFFECTS: i32 = 136;
}

/// `cla_data.gda` base class IDs.
pub mod class {
    pub const WARRIOR: i32 = 1;
    pub const WIZARD: i32 = 2;
    pub const ROGUE: i32 = 3;
}

/// `script.ldf` `EFFECT_TYPE_*` and `EFFECT_DURATION_TYPE_*` constants commonly inspected by gameplay mods.
pub mod effect {
    pub const DURATION_INSTANT: i32 = 1;
    pub const DURATION_TEMPORARY: i32 = 2;
    pub const DURATION_PERMANENT: i32 = 3;

    pub const DEATH: i32 = 7;
    pub const PARALYZE: i32 = 8;
    pub const MOVEMENT_RATE: i32 = 9;
    pub const MOVEMENT_RATE_DEBUFF: i32 = 11;
    pub const ROOT: i32 = 1003;
    pub const MODIFY_PROPERTY: i32 = 1012;
    pub const DAMAGE: i32 = 1013;
    pub const KNOCKDOWN: i32 = 1014;
    pub const UPKEEP: i32 = 1016;
    pub const DAZE: i32 = 1020;
    pub const STEALTH: i32 = 1021;
    pub const STUN: i32 = 1027;
    pub const SLEEP: i32 = 1033;
}
