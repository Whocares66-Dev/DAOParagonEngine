//! Party member views, effect icons, and command text.

use std::collections::HashMap;

use crate::game::effects::EffectData;

use super::ItemView;

/// A creature of the party, as the interface sees it.
#[derive(Clone, Debug, Default)]
pub struct Member {
    pub id: u32,
    pub name: String,
    pub tag: String,
    /// The `Portrait` token: the name of its picture, once there is one.
    pub portrait: Option<String>,
    /// `PortraitProperties.PortraitTint`: the backdrop the ring shows behind the picture, its portraits row's, which
    /// the record takes from the table when its renderer is made (0x007F3740); the hero's is the constant 1, the table
    /// skipped for its tag (`JZ` at 0x007F379B), until the appearance page's Background slider writes it
    /// (`SetPortraitBackground` 0x007FF450).
    pub portrait_tint: i32,
    /// Property (the attribute's number) to (current, total); the depletable ones have a current, the others read -1.
    pub attributes: HashMap<i32, (f32, f32)>,
    /// Property to (base, modifier): what `Attributes.N.Base` and `.Modifier` read.
    pub bases: HashMap<i32, (f32, f32)>,
    /// Whether the quickbar's lock keeps it from items with an ability
    /// ([`crate::game::items::can_use::quickbar_locked_out`]).
    pub quickbar_locked_out: bool,
    pub class_has_mana: bool,
    /// `Stats.ClassName`: the class's name in the talk table.
    pub class_name: String,
    /// The race (`Stats.Race`) and the hero's background, the ranks of the record's icons.
    pub race: i32,
    /// `Stats.RaceName`: the race's name as `CCCreatureStats::SetRacialType` (0x00719EB0) sets it when the race is set.
    pub race_name: String,
    /// Its gender, as `GetGender` answers it (`CCCreature::GetGender` 0x006A3650: the appearance record's byte +0x50; 2
    /// female).
    pub gender: i32,
    /// Whether the creature is in combat (`InCombat`), and its auto level-up switch (`Stats.AutoLevelUp`).
    pub in_combat: bool,
    /// `AbilityUpkeepCost` (creature+0x754): minus the reserve of the sustained abilities, which the bar draws.
    pub ability_upkeep_cost: f32,
    /// `SetCanChangeEquipment(FALSE)` (creature +0x5F4, the attribute `CanChangeEquipment` that
    /// `CCCreature::InitMembers` 0x006B4DB4 files under the creature's token, which the save writer stores as
    /// SavegameCreatureCanChangeEquipment): the paperdoll and the inventory lock their slots.
    pub equipment_locked: bool,
    /// The portrait's marks `Paralyzed` and `Poisoned` (the creature's attributes `RefreshPoolMemberState` 0x006BBCB0
    /// sets).
    pub paralyzed: bool,
    pub poisoned: bool,
    /// The `EquipmentLayout` token (creature +0x634, `CCCreature::LoadEquipmentLayout` 0x006A3EB0's `Layout`).
    pub equipment_layout: u32,
    /// The `CanSwitchWeaponSets` token (creature +0x644, `EnableWeaponSets != 0`, 0x006A3F9F).
    pub can_switch_weapon_sets: bool,
    /// The `Stats.AutoLevelUp` token: the party data's auto level-up (+0x30), including forced values.
    pub auto_level: i32,
    /// Whether it can level up from its sheet (`CanLevelUpFromCharacterSheet`).
    pub can_level_up: bool,
    /// The creature's stored level-up flag (+0xB84, `UpdateCanLevelUp` 0x006ACA10), the party bar's `PortraitLevelUp`
    /// mark.
    pub portrait_level_up: bool,
    /// The slot to item map of what it wears in its active weapon set, and which set that is.
    pub equipment: HashMap<i32, ItemView>,
    pub weapon_set: i32,
    /// Its quick bar's lock (LockQuickslotBar).
    pub quickbar_locked: bool,
    /// What the party bar says of the command under way and of the one waiting: its text and its icon (`CurrentAction`,
    /// `CurrentActionIcon`, `PendingAction`, `PendingActionIcon`), blank for none.
    pub action: (String, String),
    pub pending: (String, String),
    /// Its tactics (`Tactics`, the tactics screen's), as the script world keeps them; none outside the party's pool.
    pub tactics: Option<crate::ai::tactics::party_tactics::PartyTactics>,
    /// Its effect bar's icons (`EffectList`), one per ability that has a lasting effect on it.
    pub effects: Vec<EffectIcon>,
    /// Folded skill and talent ability headers (`CCCreature::minimizedSkillHeaders` +0x70C and
    /// `minimizedTalentHeaders` +0x728, registered by `CCCreature::InitMembers` 0x006B4070).
    pub minimized_headers: crate::world::creature::minimized_headers::MinimizedHeaders,
}

/// One of a creature's effect icons (`EffectDisplayEntry`, filled by `SyncFromEffect` 0x006A4360): `AbilityID` and
/// `IsConsideredHostile`, which the effect bar reads (the movie's own `GetValue`s), and the entry's `RemainingPercent`
/// and `RemainingTime`: `(duration - elapsed) / duration` (0 for a duration of 0, a permanent effect, and so for a
/// sustained ability's icon) and the milliseconds left (`SyncFromEffect` 0x006A4360, which `GameModeExplore::Update`
/// 0x00712F90 runs on the controlled creature every frame through `CCCreature::UpdateAbilityEffectStatus` 0x006BCF50).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EffectIcon {
    pub ability: i32,
    pub hostile: bool,
    pub remaining_percent: f32,
    pub remaining_ms: i32,
}

/// What `CCCreature::RefreshEffectList` (0x006B9470) lists for a creature: the effects
/// `EffectsHolder::GetAbilityEffects` (0x00A64FA0) collects, one icon per ability, in the holder's order. A matcher
/// rejects an effect when its test equals the matcher's flag (`CGameEffect::MatchesAll` 0x00A64770): an ability of 0, a
/// duration type of INSTANT (1), a type of 4 (visual), 6 or 10; and `EffectsHolder::CollectEffects` (0x00A64D80) adds a
/// duration type of 5 (innate) or 6 (death) and an invalid effect. An icon's hostility is the effects table's
/// `BConsiderHostile` at the effect's type (`CGameEffect::ConsidersHostile` 0x00A653B0, table 0x88).
pub fn refresh_effect_icons<'a>(
    icons: &mut Vec<EffectIcon>,
    effects: impl IntoIterator<Item = &'a EffectData>,
    mut hostile_type: impl FnMut(i32) -> bool,
) {
    icons.clear();
    for e in effects {
        let shown = e.ability != 0
            && !matches!(e.duration_type, 1 | 5 | 6)
            && !matches!(e.kind, 4 | 6 | 10)
            && !e.invalid
            && icons.iter().all(|i| i.ability != e.ability);
        if shown {
            // A temporary effect's time left: its duration less its elapsed time.
            let left = e.remaining_ms();
            let duration = e.duration_ms;
            icons.push(EffectIcon {
                ability: e.ability,
                hostile: hostile_type(e.kind),
                remaining_percent: match left {
                    Some(left) if duration > 0 => left as f32 / duration as f32,
                    _ => 0.0,
                },
                remaining_ms: left.unwrap_or(0),
            });
        }
    }
}

/// What `CCCreature::RefreshCommandDisplayStrings` (0x006AE550) gives a command: its name and icon by
/// `Command::GetDisplayName` (0x00744A80) and `GetIconName` (0x00743B20). `number` and `text` read a worksheet's cell
/// (table, row, column), `string` is the talk table and `item_icon` an item's icon (`CCItem::GetIconName` 0x00743990).
pub fn command_strings(
    c: &crate::game::commands::CommandData,
    number: &dyn Fn(i32, i32, &str) -> Option<f64>,
    text: &dyn Fn(i32, i32, &str) -> Option<String>,
    string: &dyn Fn(u32) -> Option<String>,
    item_icon: &mut dyn FnMut(u32) -> Option<String>,
) -> (String, String) {
    let text = |table, row, column: &str| text(table, row, column).unwrap_or_default();
    // A name: the row's string, else "?(" and its Label, ")" (0x00744B7C).
    let named = |table, row, column: &str| match number(table, row, column).map(|n| n as u32) {
        Some(n) if n != 0 => string(n).unwrap_or_default(),
        _ => format!("?({})", text(table, row, "Label")),
    };
    if number(COMMANDS_TABLE, c.kind, "DisplayInGUI") != Some(1.0) {
        return Default::default();
    }
    if c.kind == crate::game::commands::USE_ABILITY {
        let ability = c.ints.first().copied().unwrap_or(0);
        let icon = match c.objects.get(1).and_then(|&item| item_icon(item)) {
            Some(icon) => icon,
            None => text(1, ability, "Icon"),
        };
        return (named(1, ability, "NameStrRef"), icon);
    }
    (
        named(COMMANDS_TABLE, c.kind, "StrRef"),
        text(COMMANDS_TABLE, c.kind, "Icon"),
    )
}

/// The strings a creature's party bar entry shows for its commands (`CurrentAction` +0x654, `CurrentActionIcon` +0x688,
/// `PendingAction` +0x6B0, `PendingActionIcon` +0x6E4), each a (name, icon).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommandDisplayStrings {
    pub action: (String, String),
    pub pending: (String, String),
}

/// `CCCreature::RefreshCommandDisplayStrings` (0x006AE550): the command under way (`GetCurrentCommand` 0x0073C5F0)
/// gives the current action's name and icon, and the front of the queue (+0x2CC, `std::list::front` 0x00697BF0) the
/// pending one's. Where there is no command, the name and icon are blank (0x006AE5CF, 0x006AE703). `strings` gives a
/// command's `GetDisplayName` and `GetIconName` ([`command_strings`]).
pub fn refresh_command_display_strings(
    current: Option<&crate::game::commands::CommandData>,
    queue: &std::collections::VecDeque<crate::game::commands::CommandData>,
    strings: &mut dyn FnMut(&crate::game::commands::CommandData) -> (String, String),
) -> CommandDisplayStrings {
    CommandDisplayStrings {
        action: current.map_or_default(&mut *strings),  // 0x006AE581
        pending: queue.front().map_or_default(strings), // 0x006AE632
    }
}

/// The races' table (m2da_base 5), which `CCCreatureStats::SetRacialType` (0x00719EB0) looks the race's name up in
/// (`GdaStore::FindTable(5)`).
pub const RACES_TABLE: i32 = 5;

/// What `CCCreatureStats::SetRacialType` (0x00719EB0, CALL from `CCCreature::SetRacialType` at 0x006A7D74) gives the
/// stats' `RaceName`: the race's row's `Name` (column hash 0xB22D0123) as the string id of the LocString, shown as its
/// text; where the row or cell is missing, the LocString is given the text "Failed race name lookup!".
pub fn race_name(name: Option<f64>, string: impl Fn(u32) -> Option<String>) -> String {
    match name {
        Some(strref) => string(strref as u32).unwrap_or_default(),
        None => FAILED_RACE_NAME.to_owned(),
    }
}

/// The text `SetRacialType` (0x00719EB0) gives `RaceName` when the races table has no name for the race (the wstring it
/// builds before `LocString::AssignText`).
pub const FAILED_RACE_NAME: &str = "Failed race name lookup!";

/// commands.gda, the table (0x5E) `Command::GetDisplayName` 0x00744A80 reads a command's DisplayInGUI, StrRef and Icon
/// from (`CRules::GetBool(0x5e, type, 0x749a882a)` at 0x00744AD0).
pub const COMMANDS_TABLE: i32 = 0x5E;
