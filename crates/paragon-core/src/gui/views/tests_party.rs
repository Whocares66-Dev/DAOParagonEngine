use super::super::{
    COMMANDS_TABLE, CommandDisplayStrings, EffectIcon, FAILED_RACE_NAME, command_strings, effect_icons, race_name,
    refresh_command_display_strings,
};
use crate::game::effects::EffectData;
use std::collections::HashMap;

/// `CCCreature::RefreshEffectList` 0x006B9470 lists only what `EffectsHolder::GetAbilityEffects` 0x00A64FA0
/// collects (0x006B94B3): no icon for an ability of 0, an instant, innate or death duration, a type of 4, 6 or 10,
/// or an invalid effect.
#[test]
fn refresh_effect_list_0x006b9470_lists_only_the_collected_ability_effects() {
    let effect = |ability, duration_type, kind| EffectData {
        ability,
        duration_type,
        kind,
        ..Default::default()
    };
    let mut invalid = effect(7, 2, 1012);
    invalid.invalid = true;
    let list = [
        effect(200253, 4, 1012),
        // Twice the same ability: one icon.
        effect(200253, 4, 1013),
        effect(0, 2, 1012),
        effect(8, 1, 1012),
        effect(9, 2, 4),
        effect(10, 5, 1012),
        effect(11, 6, 7),
        invalid,
        effect(12, 2, 1058),
    ];
    let icons = effect_icons(&list, |kind| kind == 1058);
    assert_eq!(
        icons,
        vec![
            EffectIcon {
                ability: 200253,
                hostile: false,
                ..Default::default()
            },
            EffectIcon {
                ability: 12,
                hostile: true,
                ..Default::default()
            }
        ]
    );
}

/// `CCCreature::RefreshEffectList` 0x006B9470, a row each: it empties the list (DestroyAll at 0x006B94CF) before it
/// fills it again, so an ability whose effects are gone keeps no icon; it skips an effect whose ability is already
/// seen (VectorContains at 0x006B9542), one icon per ability however many of its effects are on; it walks the
/// collected effects from index 0 up (0x006B9503-0x006B95ED) and appends (0x006B95E1), so the icons keep the
/// effects' order, an ability where its first effect stands.
#[test]
fn refresh_effect_list_0x006b9470_lists_one_icon_per_ability_in_the_effects_order() {
    let rows = [
        (
            "rebuilt from the effects now on",
            vec![permanent_effect(5), permanent_effect(6)],
            vec![5, 6],
        ),
        ("an ability whose effects are gone", vec![permanent_effect(6)], vec![6]),
        ("no effects", vec![], vec![]),
        (
            "one icon per ability",
            vec![permanent_effect(5), permanent_effect(5), timed_effect(5, 10.0, 0.0)],
            vec![5],
        ),
        (
            "the effects' order",
            vec![
                permanent_effect(9),
                permanent_effect(3),
                permanent_effect(9),
                permanent_effect(7),
            ],
            vec![9, 3, 7],
        ),
    ];
    for (case, effects, abilities) in rows {
        let icons = effect_icons(&effects, |_| false);
        assert_eq!(icons.iter().map(|i| i.ability).collect::<Vec<_>>(), abilities, "{case}");
    }
}

/// RefreshEffectList 0x006B9470 fills an ability's icon from its first effect (SyncFromEffect at 0x006B95D5 on the
/// effect at index i), not from a later one of the same ability: its time left and its hostility are the first's.
#[test]
fn refresh_effect_list_0x006b9470_fills_the_icon_from_the_abilitys_first_effect() {
    let mut first = timed_effect(5, 20.0, 5.0);
    first.kind = 1058;
    let mut later = permanent_effect(5);
    later.kind = 1012;
    let icons = effect_icons(&[first, later], |kind| kind == 1058);
    assert_eq!(icons.len(), 1);
    assert!(icons[0].hostile);
    assert_eq!(icons[0].remaining_percent, 0.25);
    assert_eq!(icons[0].remaining_ms, 5000);
}

/// The seen abilities are those of collected effects alone (VectorContains runs on what GetAbilityEffects
/// 0x00A64FA0 gave): an ability's instant or invalid effect left out does not keep its lasting one from the list.
#[test]
fn refresh_effect_list_0x006b9470_lets_an_uncollected_effect_claim_no_ability() {
    let mut instant = permanent_effect(5);
    instant.duration_type = crate::game::effects::DURATION_INSTANT;
    let mut invalid = permanent_effect(6);
    invalid.invalid = true;
    let mut lasting = timed_effect(5, 20.0, 5.0);
    lasting.kind = 1058;
    let icons = effect_icons(&[instant, invalid, lasting, permanent_effect(6)], |kind| kind == 1058);
    assert_eq!(icons.iter().map(|i| i.ability).collect::<Vec<_>>(), vec![5, 6]);
    assert!(icons[0].hostile);
    assert_eq!(icons[0].remaining_ms, 5000);
}

/// A timed effect of `duration` seconds with `left` seconds of them to go.
fn timed_effect(ability: i32, duration: f32, left: f32) -> EffectData {
    EffectData {
        ability,
        duration_type: crate::game::effects::DURATION_TEMPORARY,
        duration_ms: (duration * 1000.0).round() as i32,
        elapsed_ms: ((duration - left) * 1000.0).round() as i32,
        ..Default::default()
    }
}

/// A permanent effect (a sustained ability's): no duration and no end.
fn permanent_effect(ability: i32) -> EffectData {
    EffectData {
        ability,
        duration_type: 3,
        ..Default::default()
    }
}

/// SyncFromEffect 0x006A4360, a row each: the entry's AbilityID is the effect's ability (effect+0x44, 0x006A4377);
/// RemainingPercent is (duration - elapsed) / duration (0x006A438A-0x006A43A4), 0 for a duration of 0 (FLDZ at
/// 0x006A4386), for a permanent effect and for a timed one of no length alike, never a division by 0; RemainingTime
/// is duration - elapsed in milliseconds (0x006A43B0-0x006A43C0): a permanent effect's elapsed time never grows
/// (AgeEffect 0x007A0B10 adds it to duration type 2 alone), so its icon reads 0, and an effect past its end reads
/// nothing left, never a negative amount, as AgeEffect ends it once duration - elapsed <= 0.
#[test]
fn sync_from_effect_0x006a4360_reads_the_ability_and_what_is_left() {
    let rows = [
        // (case, effect, ability, remaining_percent, remaining_ms)
        (
            "20 seconds, 15 gone: a quarter left",
            timed_effect(100, 20.0, 5.0),
            100,
            0.25,
            5000,
        ),
        (
            "just applied: all of it left",
            timed_effect(100, 20.0, 20.0),
            100,
            1.0,
            20000,
        ),
        ("permanent", permanent_effect(704), 704, 0.0, 0),
        ("timed of no length", timed_effect(100, 0.0, 0.0), 100, 0.0, 0),
        ("past the end", timed_effect(100, 20.0, 0.0), 100, 0.0, 0),
    ];
    for (case, effect, ability, percent, ms) in rows {
        let icons = effect_icons(&[effect], |_| false);
        assert_eq!(icons[0].ability, ability, "{case}");
        assert_eq!(icons[0].remaining_percent, percent, "{case}");
        assert_eq!(icons[0].remaining_ms, ms, "{case}");
    }
}

/// SyncFromEffect 0x006A4360: IsConsideredHostile is `CGameEffect::ConsidersHostile` 0x00A653B0, the effects
/// table's BConsiderHostile at the effect's type: the icon asks it of the effect's own type.
#[test]
fn sync_from_effect_0x006a4360_asks_hostility_of_the_effects_type() {
    let mut hostile = timed_effect(100, 20.0, 5.0);
    hostile.kind = 1058;
    let mut friendly = timed_effect(101, 20.0, 5.0);
    friendly.kind = 1012;
    let icons = effect_icons(&[hostile, friendly], |kind| kind == 1058);
    assert!(icons[0].hostile);
    assert!(!icons[1].hostile);
}

/// `CCCreatureStats::SetRacialType` (0x00719EB0): the race's `Name` string id gives `RaceName` its text (empty
/// where the talk table has none); a race with no row or cell gives the text "Failed race name lookup!".
#[test]
fn set_racial_type_0x00719eb0_names_the_race_or_says_the_lookup_failed() {
    /// Fixture: a string id the races table names.
    const STRREF: f64 = 238_343.0;
    /// Fixture: its text.
    const DWARF: &str = "Dwarf";
    let talk = |id: u32| (f64::from(id) == STRREF).then(|| DWARF.to_owned());
    assert_eq!(race_name(Some(STRREF), talk), DWARF);
    assert_eq!(race_name(Some(0.0), talk), "");
    assert_eq!(race_name(None, talk), FAILED_RACE_NAME);
}

type Cell = (Option<f64>, Option<&'static str>);

/// A worksheet fixture: (table, row, column) to the cell's number or text.
#[derive(Default)]
struct Sheet(HashMap<(i32, i32, &'static str), Cell>);

impl Sheet {
    fn number(mut self, table: i32, row: i32, column: &'static str, n: f64) -> Self {
        self.0.insert((table, row, column), (Some(n), None));
        self
    }
    fn text(mut self, table: i32, row: i32, column: &'static str, t: &'static str) -> Self {
        self.0.insert((table, row, column), (None, Some(t)));
        self
    }
    fn find(&self, table: i32, row: i32, column: &str) -> Option<Cell> {
        self.0
            .iter()
            .find(|((t, r, k), _)| (*t, *r, *k) == (table, row, column))
            .map(|(_, v)| *v)
    }
    fn strings(&self, c: &crate::game::commands::CommandData, item_icon: Option<&str>) -> (String, String) {
        command_strings(
            c,
            &|t, r, k| self.find(t, r, k).and_then(|v| v.0),
            &|t, r, k| self.find(t, r, k).and_then(|v| v.1.map(str::to_owned)),
            &|n| Some(format!("string {n}")),
            &mut |_| item_icon.map(str::to_owned),
        )
    }
}

fn command(kind: i32, ints: Vec<i32>, objects: Vec<u32>) -> crate::game::commands::CommandData {
    crate::game::commands::CommandData {
        kind,
        ints,
        objects,
        ..Default::default()
    }
}

/// The commands fixture: table 0x5E's rows 4 (another type), 5 (a type with no DisplayInGUI cell) and
/// `USE_ABILITY`, and abi_base's (table 1) rows 30 to 33, with `DisplayInGUI` on the first and last of them `shown`
/// or not; rows 8 to 10 are other types with DisplayInGUI and a StrRef of 0, a Label alone, and nothing.
fn commands_sheet(shown: bool) -> Sheet {
    let shown = if shown { 1.0 } else { 0.0 };
    let use_ability = crate::game::commands::USE_ABILITY;
    Sheet::default()
        .number(COMMANDS_TABLE, 4, "DisplayInGUI", shown)
        .number(COMMANDS_TABLE, 4, "StrRef", 7.0)
        .text(COMMANDS_TABLE, 4, "Icon", "row_icon")
        .text(COMMANDS_TABLE, 5, "Label", "Rowless")
        .text(COMMANDS_TABLE, 5, "Icon", "rowless_icon")
        .number(COMMANDS_TABLE, use_ability, "DisplayInGUI", shown)
        .number(COMMANDS_TABLE, use_ability, "StrRef", 7.0)
        .text(COMMANDS_TABLE, use_ability, "Icon", "row_icon")
        .text(COMMANDS_TABLE, use_ability, "Label", "UseAbility")
        .number(COMMANDS_TABLE, 8, "DisplayInGUI", 1.0)
        .number(COMMANDS_TABLE, 8, "StrRef", 0.0)
        .text(COMMANDS_TABLE, 8, "Label", "Zero")
        .number(COMMANDS_TABLE, 9, "DisplayInGUI", 1.0)
        .text(COMMANDS_TABLE, 9, "Label", "Missing")
        .number(COMMANDS_TABLE, 10, "DisplayInGUI", 1.0)
        .number(1, 30, "NameStrRef", 9.0)
        .text(1, 30, "Icon", "ability_icon")
        .number(1, 31, "NameStrRef", 11.0)
        .text(1, 31, "Icon", "other_icon")
        .number(1, 32, "NameStrRef", 0.0)
        .text(1, 32, "Label", "Zero")
        .text(1, 33, "Label", "Missing")
}

/// `Command::GetDisplayName` 0x00744A80 and `GetIconName` 0x00743B20, a row each (the name and the icon expected
/// where given):
///
/// - with DisplayInGUI unset on the type's row of table 0x5E (the JZ at 0x00744AED and 0x00743B87), or the type
///   with no row, both are empty, whatever the type, though the row or the ability has a string, a Label or an
///   Icon, for another command and for an ability's use, item or none (0x00744AD0, 0x00743B5A);
/// - an ability's use is named by the talk table's text of NameStrRef on the abi_base (table 1) row its int 0
///   names, not by its commands.gda row's StrRef (0x00744B0E to 0x00744B38); a NameStrRef of 0 or none (zeroed at
///   0x00744B03) shows "?(", the ability row's Label, ")", never the commands.gda row's StrRef or Label (0x00744B42
///   to 0x00744BBC);
/// - an ability's use shows the item's icon (`CCItem::GetIconName` 0x00743990) of the item its object 1 names in
///   place of the ability's Icon (0x00743BAE to 0x00743BD7); with no such item found, or no object 1 (`GetObject`
///   gives -1), the Icon of abi_base (table 1) at the row its int 0 names (0x00743BEB to 0x00743C19);
/// - another type with DisplayInGUI shows its own row's Icon of table 0x5E, never an item's nor abi_base's
///   (0x00743C03 to 0x00743C19), and is named by the talk table's text of its own row's StrRef, whatever its ints
///   name (0x00744BFE to 0x00744C23 and 0x00744B38); a StrRef of 0 or none (zeroed at 0x00744C14) shows "?(", its
///   row's Label, ")", with no Label "?()" (0x00744C29 to 0x00744CC5).
#[test]
fn get_display_name_0x00744a80_and_get_icon_name_0x00743b20_by_the_commands_row() {
    use crate::game::commands::USE_ABILITY;
    struct Row {
        case: &'static str,
        shown: bool,
        kind: i32,
        ints: Vec<i32>,
        objects: Vec<u32>,
        item_icon: Option<&'static str>,
        name: Option<&'static str>,
        icon: Option<&'static str>,
    }
    let row = |case, shown, kind, ints: &[i32], objects: &[u32], item_icon, name, icon| Row {
        case,
        shown,
        kind,
        ints: ints.to_vec(),
        objects: objects.to_vec(),
        item_icon,
        name,
        icon,
    };
    let item = Some("item_icon");
    let rows = [
        row("another type, hidden", false, 4, &[], &[], None, Some(""), Some("")),
        row(
            "a type with no row, hidden",
            false,
            5,
            &[],
            &[],
            None,
            Some(""),
            Some(""),
        ),
        row(
            "use, hidden, no item",
            false,
            USE_ABILITY,
            &[30],
            &[0],
            None,
            Some(""),
            Some(""),
        ),
        row(
            "use, hidden, an item",
            false,
            USE_ABILITY,
            &[30],
            &[0, 77],
            item,
            Some(""),
            Some(""),
        ),
        row(
            "use, hidden, a label",
            false,
            USE_ABILITY,
            &[33],
            &[],
            None,
            Some(""),
            Some(""),
        ),
        row(
            "use, the ability's string",
            true,
            USE_ABILITY,
            &[30],
            &[0],
            None,
            Some("string 9"),
            Some("ability_icon"),
        ),
        row(
            "use, the first int names it",
            true,
            USE_ABILITY,
            &[30, 31],
            &[],
            None,
            Some("string 9"),
            None,
        ),
        row(
            "use, the second ability's string",
            true,
            USE_ABILITY,
            &[31],
            &[],
            None,
            Some("string 11"),
            None,
        ),
        row(
            "use, the item's icon",
            true,
            USE_ABILITY,
            &[30],
            &[0, 77],
            item,
            Some("string 9"),
            Some("item_icon"),
        ),
        row(
            "use, no item found",
            true,
            USE_ABILITY,
            &[30, 31],
            &[0, 77],
            None,
            None,
            Some("ability_icon"),
        ),
        row(
            "use, no object 1",
            true,
            USE_ABILITY,
            &[31],
            &[0],
            item,
            None,
            Some("other_icon"),
        ),
        row(
            "use, no objects",
            true,
            USE_ABILITY,
            &[30],
            &[],
            item,
            None,
            Some("ability_icon"),
        ),
        row(
            "use, a string of 0",
            true,
            USE_ABILITY,
            &[32],
            &[],
            None,
            Some("?(Zero)"),
            None,
        ),
        row(
            "use, no string",
            true,
            USE_ABILITY,
            &[33],
            &[],
            None,
            Some("?(Missing)"),
            None,
        ),
        row(
            "another type, its row",
            true,
            4,
            &[30],
            &[0, 77],
            item,
            Some("string 7"),
            Some("row_icon"),
        ),
        row(
            "another type, a StrRef of 0",
            true,
            8,
            &[],
            &[],
            None,
            Some("?(Zero)"),
            None,
        ),
        row(
            "another type, a Label alone",
            true,
            9,
            &[],
            &[],
            None,
            Some("?(Missing)"),
            None,
        ),
        row("another type, no cell", true, 10, &[], &[], None, Some("?()"), None),
    ];
    for r in rows {
        let (name, icon) = commands_sheet(r.shown).strings(&command(r.kind, r.ints, r.objects), r.item_icon);
        if let Some(expected) = r.name {
            assert_eq!(name, expected, "{} (name)", r.case);
        }
        if let Some(expected) = r.icon {
            assert_eq!(icon, expected, "{} (icon)", r.case);
        }
    }
}

/// 0x00743BAE to 0x00743BD7: an ability's use asks for the item its object 1 names (`GetObject(1)`, `GetItemById`)
/// and, that item found, shows the item's icon (`CCItem::GetIconName` 0x00743990) in place of the ability's Icon.
#[test]
fn get_icon_name_0x00743b20_shows_the_item_named_by_object_1() {
    let sheet = commands_sheet(true);
    let mut asked = Vec::new();
    let (_, icon) = command_strings(
        &command(crate::game::commands::USE_ABILITY, vec![30], vec![55, 77]),
        &|t, r, k| sheet.find(t, r, k).and_then(|v| v.0),
        &|t, r, k| sheet.find(t, r, k).and_then(|v| v.1.map(str::to_owned)),
        &|_| None,
        &mut |item| {
            asked.push(item);
            (item == 77).then(|| "item_icon".to_owned())
        },
    );
    assert_eq!(icon, "item_icon");
    assert_eq!(asked, vec![77]);
}

/// A command's (name, icon) fixture: its type in each, as `GetDisplayName` and `GetIconName` would give.
fn kind_strings(c: &crate::game::commands::CommandData) -> (String, String) {
    (format!("name {}", c.kind), format!("icon {}", c.kind))
}

fn queue(kinds: &[i32]) -> std::collections::VecDeque<crate::game::commands::CommandData> {
    kinds.iter().map(|&k| command(k, vec![], vec![])).collect()
}

/// RefreshCommandDisplayStrings 0x006AE550: the command under way gives CurrentAction its display name (0x006AE58A)
/// and CurrentActionIcon its icon name (0x006AE5C0).
#[test]
fn refresh_command_display_strings_0x006ae550_shows_the_command_under_way() {
    let current = command(3, vec![], vec![]);
    let shown = refresh_command_display_strings(Some(&current), &queue(&[]), &mut kind_strings);
    assert_eq!(shown.action, ("name 3".into(), "icon 3".into()));
}

/// 0x006AE5CF: with no command under way, CurrentAction and its icon are blank.
#[test]
fn refresh_command_display_strings_0x006ae550_blanks_the_action_with_none_under_way() {
    let shown = refresh_command_display_strings(None, &queue(&[]), &mut kind_strings);
    assert_eq!(shown.action, (String::new(), String::new()));
}

/// 0x006AE632 to 0x006AE6B9: the front of the queue gives PendingAction and its icon; a later command is not shown.
#[test]
fn refresh_command_display_strings_0x006ae550_shows_the_queues_front_as_pending() {
    let current = command(3, vec![], vec![]);
    let shown = refresh_command_display_strings(Some(&current), &queue(&[5, 6]), &mut kind_strings);
    assert_eq!(shown.pending, ("name 5".into(), "icon 5".into()));
}

/// 0x006AE703: with an empty queue, PendingAction and its icon are blank.
#[test]
fn refresh_command_display_strings_0x006ae550_blanks_the_pending_with_an_empty_queue() {
    let current = command(3, vec![], vec![]);
    let shown = refresh_command_display_strings(Some(&current), &queue(&[]), &mut kind_strings);
    assert_eq!(shown.pending, (String::new(), String::new()));
}

/// The two halves are independent: a waiting command with none under way shows a blank action and the waiting one
/// pending.
#[test]
fn refresh_command_display_strings_0x006ae550_writes_action_and_pending_independently() {
    let shown = refresh_command_display_strings(None, &queue(&[5]), &mut kind_strings);
    assert_eq!(
        shown,
        CommandDisplayStrings {
            action: (String::new(), String::new()),
            pending: ("name 5".into(), "icon 5".into()),
        }
    );
}

/// The strings come through `command_strings` (GetDisplayName 0x00744A80, GetIconName 0x00743B20): a pending
/// command whose row lacks DisplayInGUI shows blank, as one under way with it shows its row.
#[test]
fn refresh_command_display_strings_0x006ae550_takes_each_commands_display_name_and_icon() {
    let sheet = Sheet::default()
        .number(COMMANDS_TABLE, 1, "DisplayInGUI", 1.0)
        .number(COMMANDS_TABLE, 1, "StrRef", 5.0)
        .text(COMMANDS_TABLE, 1, "Icon", "ic_attack")
        .number(COMMANDS_TABLE, 2, "DisplayInGUI", 0.0);
    let current = command(1, vec![], vec![]);
    let shown = refresh_command_display_strings(Some(&current), &queue(&[2]), &mut |c| sheet.strings(c, None));
    assert_eq!(shown.action, ("string 5".into(), "ic_attack".into()));
    assert_eq!(shown.pending, (String::new(), String::new()));
}
