//! The level-up screen's ability lists (`GameModeController.FindAbilityChains <creature> <type> <mode>`, DAOLib's
//! lib-agent-2 reading, 2026-10-19, `0x00718090` to `0x0062E9C0`; the handler `GameModeCharGen::HandleMessage_FindAbilityChainsMessage` 0x00719450): the abilities of a type (1 talents, 2 spells, 3 skills)
//! as a pre-order walk of the tree `PrereqAbility` makes of abi_base, filtered for a creature, each with the state the screen
//! shows: 1 it has it, 2 it could learn it now (`IsAbilityAvailable`, the one rule: combat.rs), 3 not yet. The points left
//! are the movie's own check.
//!
//! The walk (0x0062DCD0): a node with a record whose GUIType is not 12 (a hidden class ability) is listed; a child is walked
//! when its `ShowInCharGen` has a bit of the mode (1 chargen, 2 level-up, 4 spellbook), a GUIType 12 child only if the
//! creature has it, a GUIType whose `Flags` bit 0 is set only for a humanoid combat model, one whose `Ability` is not 0 only
//! for a creature that has that ability, and one that is an `Orphanage` only if the creature has the ability itself. Row
//! (AbilityGUIInfo +0x68, the attribute the AbilityGUIInfo constructor registers as "Row", set at 0x0062DD74) is the
//! chain's running index, Column (+0x78, "Column", set at 0x0062DD84) the depth not counting the hidden parents. (DAOLib's
//! CHARGEN.md has them the other way, from the names Data.cpp gave.) Siblings go in the order of the list Build
//! fills, the table's, which AddNodeRecursive (0x0062DB40) walks front to back.

use crate::scripting::functions::Functions;

/// abi_base, and guitypes, by their numbers among the m2da tables (DAOLib dev/gda_tables.csv).
const ABI_BASE: i32 = 1;
const APPEARANCE: i32 = 2;
const GUI_TYPES: i32 = 111;

/// One listed ability, as `GetAbilityAttributes` and the screen read it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChainEntry {
    pub id: i32,
    pub use_type: i32,
    pub icon: String,
    pub gui_type: i32,
    pub prereq: i32,
    /// 1 has it, 2 can learn it now, 3 not yet.
    pub state: i32,
    /// AbilityGUIInfo "Row" +0x68: the chain's running index.
    pub row: i32,
    /// AbilityGUIInfo "Column" +0x78: the depth, not counting the hidden parents.
    pub column: i32,
}

struct Row {
    id: i32,
    gui_type: i32,
    prereq: i32,
    show: i32,
}

/// `AbilityChains::Build` (0x0062E050): the records it lists for its three trees, as abilities' ids in abi_base's order:
/// talents (AbilityType 1), spells (2), skills (3). It reads abi_base (table 1) row by row in the table's order
/// (0x0062E120..0x0062E1D6), each row's ID (hash 0x66FBC936), GUIType (0xDE32796D) and UseType (0xACEFC4C2) cells
/// (0x0062E13A, 0x0062E152, 0x0062E16A), and stops at the first row where one of the reads answers false (`XOR BL, BL` at
/// 0x0062E1B4, tested at 0x0062E120), the rows after it in no list. A row read is listed when its ID is above 0
/// (0x0062E178), its UseType is not 0 (0x0062E17F) and it has a GUI record (`GuiAbilityRecords::Find` 0x0062C730 at
/// 0x0062E182, [`crate::game::combat::gui_ability_record_exists`]); the record's AbilityType (+0x68) picks the list, any other
/// than 1, 2 or 3 none (0x0062E19A..0x0062E1A7), and the row goes to its back (0x0062E1CC). Each list is then given to
/// `AddNodeRecursive` (0x0062DB40) from its tree's root with depth 1 (0x0062E1DC..0x0062E20A): the depths are
/// `combat.rs`'s `ability_depth`, the walk of the tree [`ability_chains`].
///
/// Left: the exe builds once (the flag 0x00C340D8, tested at 0x0062E077 and set at 0x0062E213) and keeps the trees in
/// three static roots and the depths in the records; the tables do not change while the game runs, so the lists are read
/// again where they are asked for. A record's depth before the first `AbilityChains::Find` (0x0062E9C0), the
/// constructor's 0, is not modelled.
pub(crate) fn build(d: &dyn crate::world::game::Data) -> [Vec<i32>; 3] {
    let mut lists: [Vec<i32>; 3] = Default::default();
    for index in 0..d.m2da_rows(ABI_BASE, "").unwrap_or(0) {
        let Some(id) = d.m2da_row_id(ABI_BASE, index, "") else {
            break;
        };
        let cell = |column: &str| d.m2da_int(ABI_BASE, column, id, "");
        let (Some(_), Some(use_type)) = (cell("GUIType"), cell("UseType")) else {
            break;
        };
        if id <= 0 || use_type == 0 || !crate::game::combat::gui_ability_record_exists(d, id) {
            continue;
        }
        if let Some(kind) = cell("AbilityType").filter(|k| (1..=3).contains(k)) {
            lists[kind as usize - 1].push(id);
        }
    }
    lists
}

/// `HandleMessage_FindAbilityChainsMessage` of `GameModeGUI` (0x00718090) and `GameModeCharGen` (0x00719450): the message's list, or
/// none when the id is not a creature (`GetCreatureById` 0x005D58C0, called at 0x007180A0 and 0x0071945F, answers null for an id with no object or an object whose type
/// is not 6; the handlers return false at 0x007180A9 and 0x00719466 before `FindAbilityChains`), in which case the lists
/// served so far stay as they are and nothing is made.
pub fn handle_message_find_ability_chains_message(
    f: &mut Functions<'_>,
    creature: u32,
    kind: i32,
    mode: i32,
) -> Option<Vec<ChainEntry>> {
    let is_creature = f
        .world
        .get(creature)
        .is_some_and(|o| o.kind == crate::world::ObjectType::Creature);
    is_creature.then(|| ability_chains(f, creature, kind, mode))
}

/// The ability type whose headers a creature keeps in its skills' list (+0x70C) and not its other one (+0x728): the
/// message's type byte (+6) compared with 3 at 0x006B09AA.
pub const SHOW_HEADER_SKILL_TYPE: u8 = 3;

/// `CCCreature::HandleMessage_ShowAbilityHeaderMessage` (0x006B0980): the header (the message's `short` at +4) shown
/// expanded again, every cell equal to it taken out (`MinimizedAbilityHeaderList::Remove` 0x006AFF00: `std::remove`
/// 0x006AF310 over the whole vector, then `erase` 0x006AF840 of the tail) of the creature's skills' collapsed list
/// (+0x70C) when the message's type (+6) is 3, else of its other one (+0x728). The headers kept stay in their order,
/// and a header that is not in the list changes nothing. The handler is the creature's own
/// (`RegisterHandler_ShowAbilityHeaderMessage` 0x006B0E90), so an id that is not a creature is left as it is.
///
/// Left: the handler's `true` (0x006B0A1F) is the message registry's "handled", which nothing reads when the rule is
/// called directly; the exe copies the header into a `SmartData::Attribute<short>` on its stack (built at 0x006B09B8
/// or 0x006B09EA by 0x00498680, destroyed at 0x006B0A1A by 0x00498550) to pass it to `Remove`, where the Rust passes
/// the `i16`.
pub fn handle_message_show_ability_header_message(f: &mut Functions<'_>, creature: u32, kind: u8, header: i16) {
    let Some(c) = f
        .world
        .get_mut(creature)
        .filter(|o| o.kind == crate::world::ObjectType::Creature)
        .map(|o| &mut o.creature)
    else {
        return;
    };
    let list = if kind == SHOW_HEADER_SKILL_TYPE {
        &mut c.minimized_skill_headers
    } else {
        &mut c.minimized_talent_headers
    };
    list.retain(|&h| h != header);
}

/// `CCCreature::HandleMessage_HideAbilityHeaderMessage` (0x006B75B0): the header (the message's `short` at +4) shown
/// collapsed, added at the end (`std::vector<AbilityHeader>::push_back` 0x006B1140) of the creature's skills' collapsed list
/// (+0x70C) when the message's type (+6) is 3 (`CMP byte ptr [EAX + 0x6], 0x3` at 0x006B75DA), else of its other one
/// (+0x728), unless it is in that list already (`MinimizedAbilityHeaderList::IndexOf` 0x006AE450 is not -1). The handler is
/// the creature's own, so an id that is not a creature is left as it is.
///
/// Left: the handler's `true` (0x006B7675) is the message registry's "handled"; the exe copies the header into a
/// `SmartData::Attribute<short>` on its stack (0x00498680, destroyed at 0x006B7670 by 0x00498550) to pass it, where the Rust
/// passes the `i16`.
pub fn handle_message_hide_ability_header_message(f: &mut Functions<'_>, creature: u32, kind: u8, header: i16) {
    let Some(c) = f
        .world
        .get_mut(creature)
        .filter(|o| o.kind == crate::world::ObjectType::Creature)
        .map(|o| &mut o.creature)
    else {
        return;
    };
    let list = if kind == SHOW_HEADER_SKILL_TYPE {
        &mut c.minimized_skill_headers
    } else {
        &mut c.minimized_talent_headers
    };
    if !list.contains(&header) {
        list.push(header);
    }
}

/// The creature's list of a type for a mode, in the engine's order.
pub fn ability_chains(f: &mut Functions<'_>, creature: u32, kind: i32, mode: i32) -> Vec<ChainEntry> {
    if !(1..=3).contains(&kind) {
        return Vec::new();
    }
    let Some(d) = f.data else { return Vec::new() };
    let int = |c: &str, id: i32| d.m2da_int(ABI_BASE, c, id, "").unwrap_or(0);
    // The tree of the type (`AbilityChains::Find` 0x0062E9C0 picks the root after `Build`, 0x0062E9D1..0x0062EA08).
    let [talents, spells, skills] = build(d);
    let listed = match kind {
        1 => talents,
        2 => spells,
        _ => skills,
    };
    let rows: Vec<Row> = listed
        .into_iter()
        .map(|id| Row {
            id,
            gui_type: int("GUIType", id),
            prereq: int("PrereqAbility", id),
            show: d.m2da_int(ABI_BASE, "ShowInCharGen", id, "").unwrap_or(7),
        })
        .collect();
    let (abilities, appearance) = f
        .world
        .get(creature)
        .map_or((Default::default(), 0), |o| (o.abilities.clone(), o.appearance));
    let has = |id: i32| abilities.contains(&id);
    let humanoid = d
        .m2da_string(APPEARANCE, "CombatModelTree", appearance, "")
        .is_some_and(|t| t.contains("combat_humanoid"));
    let gui = |g: i32, c: &str| d.m2da_int(GUI_TYPES, c, g, "").unwrap_or(0);
    let mut out: Vec<ChainEntry> = Vec::new();
    let mut counter = 0;
    let mut closed = false;
    // The walk: roots are the rows with no prerequisite.
    struct Walk<'a> {
        rows: &'a [Row],
    }
    fn visit(
        w: &Walk<'_>,
        node: Option<&Row>,
        depth: i32,
        out: &mut Vec<(usize, i32, i32)>,
        counter: &mut i32,
        closed: &mut bool,
        allowed: &dyn Fn(&Row) -> bool,
    ) {
        let emitted = node.is_some_and(|n| n.gui_type != 12);
        if let Some(n) = node.filter(|n| n.gui_type != 12) {
            let at = w.rows.iter().position(|r| r.id == n.id).unwrap_or(0);
            // Row, the counter (0x0062DD74), and Column, the depth (0x0062DD84).
            out.push((at, *counter, depth));
        }
        *closed = false;
        let parent = node.map_or(0, |n| n.id);
        for child in w.rows.iter().filter(|r| r.prereq == parent) {
            if !allowed(child) {
                continue;
            }
            if *closed {
                *counter += 1;
                *closed = false;
            }
            visit(
                w,
                Some(child),
                depth + i32::from(emitted),
                out,
                counter,
                closed,
                allowed,
            );
            *closed = true;
        }
    }
    let allowed = |r: &Row| {
        if r.show & mode == 0 {
            return false;
        }
        if r.gui_type == 12 && !has(r.id) {
            return false;
        }
        if gui(r.gui_type, "Flags") & 1 != 0 && !humanoid {
            return false;
        }
        let needs = gui(r.gui_type, "Ability");
        if needs != 0 && !has(needs) {
            return false;
        }
        !(gui(r.gui_type, "Orphanage") != 0 && !has(r.id))
    };
    let mut walked: Vec<(usize, i32, i32)> = Vec::new();
    visit(
        &Walk { rows: &rows },
        None,
        0,
        &mut walked,
        &mut counter,
        &mut closed,
        &allowed,
    );
    for (at, row, column) in walked {
        let r = &rows[at];
        // The record's UseType (+0x78, `GetAbilityAttributes` 0x00714570), which `Find` holds to 1 to 4; Build listed only
        // rows with a record.
        let use_type = crate::game::combat::gui_ability_record_use_type(d, r.id).unwrap_or(0);
        let icon = d.m2da_string(ABI_BASE, "Icon", r.id, "").unwrap_or_default();
        out.push(ChainEntry {
            id: r.id,
            use_type,
            icon,
            gui_type: r.gui_type,
            prereq: r.prereq,
            state: 0,
            column,
            row,
        });
    }
    for e in &mut out {
        e.state = if has(e.id) {
            1
        } else if f.ability_available(creature, e.id) {
            2
        } else {
            3
        };
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::world::{ObjectType, World};

    /// Fixture: an abi_base read in the order given, for `AbilityChains::Build` (0x0062E050). A row is (ID, AbilityType,
    /// UseType, GUIType, PrereqAbility); a `None` cell is one the table's read (slot +0x38) answers false for. guitypes has a row for [`TRAINED`], with
    /// CombatTraining, and none for [`NO_RECORD`], so a row of that GUIType has no record (`GuiAbilityRecords::Find`
    /// 0x0062C730).
    struct Abi(&'static [(i32, i32, Option<i32>, Option<i32>, i32)]);

    /// Fixture: a GUIType with a guitypes row.
    const TRAINED: i32 = 20;
    /// Fixture: a GUIType with no guitypes row.
    const NO_RECORD: i32 = 7;
    /// Fixture: the types of the three trees.
    const TALENTS: i32 = 1;
    const SPELLS: i32 = 2;
    const SKILLS: i32 = 3;
    /// Fixture: the level-up screen's mode, a bit of every row's ShowInCharGen here.
    const LEVEL_UP: i32 = 2;

    impl crate::world::game::Data for Abi {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            if table == GUI_TYPES {
                return (row == TRAINED).then_some(i32::from(column == "CombatTraining"));
            }
            if table != ABI_BASE {
                return None;
            }
            let &(_, kind, use_type, gui, prereq) = self.0.iter().find(|r| r.0 == row)?;
            match column {
                "AbilityType" => Some(kind),
                "UseType" => use_type,
                "GUIType" => gui,
                "PrereqAbility" => Some(prereq),
                "ShowInCharGen" => Some(7),
                _ => Some(0),
            }
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
            (table == ABI_BASE).then_some(self.0.len() as i32)
        }
        fn m2da_row_id(&self, table: i32, index: i32, _: &str) -> Option<i32> {
            (table == ABI_BASE)
                .then(|| self.0.get(usize::try_from(index).ok()?).map(|r| r.0))
                .flatten()
        }
    }

    /// The ids of a type's tree as the screen lists them (`AbilityChains::Find` 0x0062E9C0 walks the tree `Build` made),
    /// for a creature every row is shown to.
    fn tree(d: &Abi, kind: i32) -> Vec<i32> {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        let mut f = Functions::new(&mut w);
        f.data = Some(d);
        ability_chains(&mut f, hero, kind, LEVEL_UP)
            .into_iter()
            .map(|e| e.id)
            .collect()
    }

    /// The combat-training rank a talent needs, its tree depth (+0x1F8) as IsAbilityAvailable tests it (0x0071C055), for a
    /// creature with every prerequisite.
    fn rank_needed(d: &Abi, ability: i32) -> Option<i32> {
        (0..=4).find(|&rank| {
            let has = |id: i32| match id {
                100_100..=100_103 => id - 100_099 == rank,
                _ => true,
            };
            crate::game::combat::ability_open(d, 100.0, has, |_| 0.0, ability)
        })
    }

    /// 0x0062E170..0x0062E1CC: a row with an ID above 0, a UseType not 0 and a record goes in the list its AbilityType
    /// picks, 1 the talents', 2 the spells', 3 the skills'.
    #[test]
    fn build_0x0062e050_lists_a_row_by_its_ability_type() {
        let d = Abi(&[
            (5, 1, Some(1), Some(TRAINED), 0),
            (20, 2, Some(1), Some(TRAINED), 0),
            (30, 3, Some(1), Some(TRAINED), 0),
        ]);
        assert_eq!(tree(&d, TALENTS), [5]);
        assert_eq!(tree(&d, SPELLS), [20]);
        assert_eq!(tree(&d, SKILLS), [30]);
    }

    /// `GetAbilityAttributes` (0x00714570) reads an entry's UseType from its record's +0x78, which `GuiAbilityRecords::Find`
    /// (0x0062C730) sets to 1 when the row's is outside 1 to 4 (0x0062CC25..0x0062CC35). A row's 3 stays 3; its 7 and -2
    /// become 1.
    #[test]
    fn ability_chains_entry_use_type_is_the_records() {
        let d = Abi(&[
            (5, 1, Some(3), Some(TRAINED), 0),
            (6, 1, Some(7), Some(TRAINED), 0),
            (7, 1, Some(-2), Some(TRAINED), 0),
        ]);
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        let mut f = Functions::new(&mut w);
        f.data = Some(&d);
        let listed: Vec<(i32, i32)> = ability_chains(&mut f, hero, TALENTS, LEVEL_UP)
            .into_iter()
            .map(|e| (e.id, e.use_type))
            .collect();
        assert_eq!(listed, [(5, 3), (6, 1), (7, 1)]);
    }

    /// `JLE` at 0x0062E178: an ID of 0 or below is in no list.
    #[test]
    fn build_0x0062e050_lists_no_id_below_one() {
        let d = Abi(&[
            (0, 1, Some(1), Some(TRAINED), 0),
            (-3, 1, Some(1), Some(TRAINED), 0),
            (5, 1, Some(1), Some(TRAINED), 0),
        ]);
        assert_eq!(tree(&d, TALENTS), [5]);
    }

    /// 0x0062E17A..0x0062E17F: a UseType of 0 is in no list, and the row under it is not reached.
    #[test]
    fn build_0x0062e050_lists_no_use_type_zero() {
        let d = Abi(&[
            (8, 1, Some(0), Some(TRAINED), 0),
            (9, 1, Some(1), Some(TRAINED), 8),
            (5, 1, Some(1), Some(TRAINED), 0),
        ]);
        assert_eq!(tree(&d, TALENTS), [5]);
    }

    /// 0x0062E182..0x0062E190: a row `Find` has no record for is in no list: the screen does not show it or the row under
    /// it, and that row keeps the depth 0.
    #[test]
    fn build_0x0062e050_lists_no_row_without_a_record() {
        let d = Abi(&[
            (8, 1, Some(1), Some(NO_RECORD), 0),
            (9, 1, Some(1), Some(TRAINED), 8),
            (5, 1, Some(1), Some(TRAINED), 0),
        ]);
        assert_eq!(tree(&d, TALENTS), [5]);
        assert_eq!(rank_needed(&d, 9), Some(0));
    }

    /// `JNZ` at 0x0062E1A7: an AbilityType other than 1, 2 or 3 is in no list.
    #[test]
    fn build_0x0062e050_lists_no_other_ability_type() {
        let d = Abi(&[
            (40, 4, Some(1), Some(TRAINED), 0),
            (41, 0, Some(1), Some(TRAINED), 0),
            (5, 1, Some(1), Some(TRAINED), 0),
        ]);
        for kind in [TALENTS, SPELLS, SKILLS] {
            let listed = tree(&d, kind);
            assert!(!listed.contains(&40) && !listed.contains(&41), "type {kind}");
        }
        assert_eq!(tree(&d, TALENTS), [5]);
    }

    /// 0x0062E120..0x0062E1D6 and the push to the back at 0x0062E1CC: a list keeps the table's order, not the ids', so
    /// the roots come as the table has them.
    #[test]
    fn build_0x0062e050_keeps_the_tables_order() {
        let d = Abi(&[
            (5, 1, Some(1), Some(TRAINED), 0),
            (3, 1, Some(1), Some(TRAINED), 0),
            (9, 1, Some(1), Some(TRAINED), 0),
            (2, 1, Some(1), Some(TRAINED), 0),
        ]);
        assert_eq!(tree(&d, TALENTS), [5, 3, 9, 2]);
    }

    /// 0x0062E13E, 0x0062E156, 0x0062E16E to `XOR BL, BL` at 0x0062E1B4, the loop left at 0x0062E120: the scan stops at
    /// the first row whose UseType or GUIType read answers false. The rows before it are listed; it and the rows after it are
    /// not, though they qualify.
    #[test]
    fn build_0x0062e050_stops_at_the_first_row_that_does_not_read() {
        let d = Abi(&[
            (5, 1, Some(1), Some(TRAINED), 0),
            (6, 1, None, Some(TRAINED), 0),
            (7, 1, Some(1), Some(TRAINED), 0),
            (8, 1, Some(1), Some(TRAINED), 5),
            (20, 2, Some(1), Some(TRAINED), 0),
        ]);
        assert_eq!(tree(&d, TALENTS), [5]);
        assert_eq!(tree(&d, SPELLS), [0i32; 0]);
        assert_eq!(rank_needed(&d, 8), Some(0), "a row after the stop has no depth");
        let d = Abi(&[
            (5, 1, Some(1), Some(TRAINED), 0),
            (6, 1, Some(1), None, 0),
            (7, 1, Some(1), Some(TRAINED), 0),
        ]);
        assert_eq!(tree(&d, TALENTS), [5], "an unread GUIType");
    }

    /// `MOV BL, 0x1` at 0x0062E176: a row the tests leave out does not stop the scan, the rows after it are listed.
    #[test]
    fn build_0x0062e050_reads_on_past_a_row_it_leaves_out() {
        let d = Abi(&[
            (4, 1, Some(0), Some(TRAINED), 0),
            (-3, 1, Some(1), Some(TRAINED), 0),
            (9, 1, Some(1), Some(NO_RECORD), 0),
            (8, 4, Some(1), Some(TRAINED), 0),
            (5, 1, Some(1), Some(TRAINED), 0),
            (6, 1, Some(1), Some(TRAINED), 5),
        ]);
        assert_eq!(tree(&d, TALENTS), [5, 6]);
    }

    /// `PUSH 0x1` at 0x0062E1DC, 0x0062E1ED, 0x0062E1FE, each list to its own root (0x0062E1E3, 0x0062E1F4, 0x0062E205):
    /// a listed row with no PrereqAbility has depth 1 and the row under it 2; a talent under a spell or a skill is not
    /// reached, so the screen does not list it and it keeps the depth 0.
    #[test]
    fn build_0x0062e050_starts_each_tree_at_depth_one_from_its_own_root() {
        let d = Abi(&[
            (5, 1, Some(1), Some(TRAINED), 0),
            (6, 1, Some(1), Some(TRAINED), 5),
            (20, 2, Some(1), Some(TRAINED), 0),
            (21, 1, Some(1), Some(TRAINED), 20),
            (30, 3, Some(1), Some(TRAINED), 0),
            (31, 1, Some(1), Some(TRAINED), 30),
        ]);
        assert_eq!(rank_needed(&d, 5), Some(1));
        assert_eq!(rank_needed(&d, 6), Some(2));
        assert_eq!(rank_needed(&d, 21), Some(0));
        assert_eq!(rank_needed(&d, 31), Some(0));
        assert_eq!(tree(&d, TALENTS), [5, 6]);
        assert_eq!(tree(&d, SPELLS), [20]);
        assert_eq!(tree(&d, SKILLS), [30]);
    }

    /// Fixture for `AbilityChains::Walk` (0x0062DCD0): talents read in the order given, each as (ID, PrereqAbility, GUIType,
    /// ShowInCharGen), and guitypes rows as (GUIType, Flags, Ability, Orphanage). A GUIType with no row given has a guitypes
    /// row of zeros, so every talent has a record. `tree` is the appearance's CombatModelTree.
    struct Chains {
        rows: Vec<(i32, i32, i32, i32)>,
        guis: Vec<(i32, i32, i32, i32)>,
        tree: &'static str,
    }

    /// Fixture: the GUIType of a hidden class ability (`CMP EAX, 0xc` at 0x0062DD0B and 0x0062DE9A).
    const HIDDEN: i32 = 12;
    /// Fixture: a plain GUIType with no filter.
    const PLAIN: i32 = 1;
    /// Fixture: every mode's bit in ShowInCharGen.
    const ALL_MODES: i32 = 7;

    impl Chains {
        fn plain(rows: &[(i32, i32)]) -> Self {
            Chains {
                rows: rows
                    .iter()
                    .map(|&(id, prereq)| (id, prereq, PLAIN, ALL_MODES))
                    .collect(),
                guis: Vec::new(),
                tree: "",
            }
        }
    }

    impl crate::world::game::Data for Chains {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            if table == GUI_TYPES {
                let (_, flags, ability, orphanage) =
                    self.guis.iter().copied().find(|g| g.0 == row).unwrap_or((row, 0, 0, 0));
                return Some(match column {
                    "Flags" => flags,
                    "Ability" => ability,
                    "Orphanage" => orphanage,
                    _ => 0,
                });
            }
            if table != ABI_BASE {
                return None;
            }
            let (_, prereq, gui, show) = self.rows.iter().copied().find(|r| r.0 == row)?;
            Some(match column {
                "AbilityType" | "UseType" => 1,
                "GUIType" => gui,
                "PrereqAbility" => prereq,
                "ShowInCharGen" => show,
                _ => 0,
            })
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, table: i32, column: &str, _: i32, _: &str) -> Option<String> {
            (table == APPEARANCE && column == "CombatModelTree").then(|| self.tree.to_string())
        }
        fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
            (table == ABI_BASE).then_some(self.rows.len() as i32)
        }
        fn m2da_row_id(&self, table: i32, index: i32, _: &str) -> Option<i32> {
            (table == ABI_BASE)
                .then(|| self.rows.get(usize::try_from(index).ok()?).map(|r| r.0))
                .flatten()
        }
    }

    /// The talents' list for the level-up mode, for the hero holding `owned` and nothing else: (id, Row, Column, state).
    fn walked(d: &Chains, owned: &[i32]) -> Vec<(i32, i32, i32, i32)> {
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        let o = w.get_mut(hero).unwrap();
        o.abilities = Default::default();
        for &a in owned {
            o.abilities.add_ability(a);
        }
        let mut f = Functions::new(&mut w);
        f.data = Some(d);
        ability_chains(&mut f, hero, TALENTS, LEVEL_UP)
            .into_iter()
            .map(|e| (e.id, e.row, e.column, e.state))
            .collect()
    }

    fn ids(d: &Chains, owned: &[i32]) -> Vec<i32> {
        walked(d, owned).into_iter().map(|e| e.0).collect()
    }

    /// 0x0062DCF9..0x0062DD0E: a node whose record's GUIType is 12 is not listed, but its children are walked.
    #[test]
    fn walk_0x0062dcd0_lists_no_hidden_node_but_walks_its_children() {
        let mut d = Chains::plain(&[(10, 0), (11, 10)]);
        d.rows[0].2 = HIDDEN;
        assert_eq!(ids(&d, &[10]), [11]);
    }

    /// The recursion at 0x0062E008 inside the loop over the children: a node comes before its children, the siblings in
    /// the tree's order.
    #[test]
    fn walk_0x0062dcd0_lists_in_pre_order() {
        let d = Chains::plain(&[(10, 0), (11, 10), (12, 11), (13, 10), (14, 0)]);
        assert_eq!(ids(&d, &[]), [10, 11, 12, 13, 14]);
    }

    /// 0x0062DD9A..0x0062DDC2: 1 for an ability the creature has (`HasAbility`), else 2 where `IsAbilityAvailable` says it
    /// could learn it, else 3.
    #[test]
    fn walk_0x0062dcd0_files_the_state_has_can_learn_or_not_yet() {
        let d = Chains::plain(&[(10, 0), (11, 10), (20, 0), (21, 20)]);
        let states: Vec<(i32, i32)> = walked(&d, &[10]).into_iter().map(|e| (e.0, e.3)).collect();
        assert_eq!(states, [(10, 1), (11, 2), (20, 2), (21, 3)]);
    }

    /// `TEST ECX, EAX` at 0x0062DE85: a child is walked only when its ShowInCharGen has a bit of the mode.
    #[test]
    fn walk_0x0062dcd0_walks_a_child_only_shown_in_the_mode() {
        let mut d = Chains::plain(&[(10, 0), (11, 0), (12, 0)]);
        d.rows[0].3 = 1;
        d.rows[1].3 = LEVEL_UP | 1;
        d.rows[2].3 = 4;
        assert_eq!(ids(&d, &[]), [11]);
    }

    /// 0x0062DE9A..0x0062DEB5: a GUIType 12 child is walked only if the creature has it; one it lacks is skipped with
    /// everything under it.
    #[test]
    fn walk_0x0062dcd0_walks_a_hidden_child_only_if_the_creature_has_it() {
        let mut d = Chains::plain(&[(10, 0), (11, 10)]);
        d.rows[0].2 = HIDDEN;
        assert_eq!(ids(&d, &[]), [0i32; 0]);
        assert_eq!(ids(&d, &[10]), [11]);
    }

    /// 0x0062DEEC..0x0062DF01: a child whose GUIType's Flags has bit 0 is walked only for a humanoid
    /// (`ForScript_IsHumanoid` 0x006A25A0: the CombatModelTree names "combat_humanoid"); another bit asks nothing.
    #[test]
    fn walk_0x0062dcd0_walks_a_flagged_child_only_for_a_humanoid() {
        let mut d = Chains::plain(&[(10, 0), (11, 0)]);
        d.rows[0].2 = 5;
        d.rows[1].2 = 6;
        d.guis = vec![(5, 1, 0, 0), (6, 2, 0, 0)];
        d.tree = "monster_tree";
        assert_eq!(ids(&d, &[]), [11]);
        d.tree = "combat_humanoid_tree";
        assert_eq!(ids(&d, &[]), [10, 11]);
    }

    /// 0x0062DF3C..0x0062DF52: a child whose GUIType's Ability is not 0 is walked only if the creature has that ability.
    #[test]
    fn walk_0x0062dcd0_walks_a_child_whose_gui_type_needs_an_ability_only_with_it() {
        let mut d = Chains::plain(&[(10, 0), (11, 0)]);
        d.rows[0].2 = 5;
        d.guis = vec![(5, 0, 99, 0)];
        assert_eq!(ids(&d, &[]), [11]);
        assert_eq!(ids(&d, &[99]), [10, 11]);
    }

    /// 0x0062DF92..0x0062DFAF: a child whose GUIType is an Orphanage is walked only if the creature has the child itself.
    #[test]
    fn walk_0x0062dcd0_walks_an_orphanage_child_only_if_the_creature_has_it() {
        let mut d = Chains::plain(&[(10, 0), (11, 0)]);
        d.rows[0].2 = 5;
        d.guis = vec![(5, 0, 0, 1)];
        assert_eq!(ids(&d, &[]), [11]);
        assert_eq!(ids(&d, &[10]), [10, 11]);
    }

    /// The skip to 0x0062E01A: a child left out is left out with its subtree, the walk goes on to the next sibling, and as
    /// no subtree closed, that sibling is still its parent's first and keeps the parent's Row.
    #[test]
    fn walk_0x0062dcd0_skips_a_filtered_childs_subtree_and_goes_on() {
        let mut d = Chains::plain(&[(10, 0), (11, 10), (12, 11), (13, 10)]);
        d.rows[1].3 = 4;
        let at: Vec<(i32, i32)> = walked(&d, &[]).into_iter().map(|e| (e.0, e.1)).collect();
        assert_eq!(at, [(10, 0), (13, 0)]);
    }

    /// 0x0062DD74 and the flag 0x00C34198 (cleared at 0x0062DE36, set at 0x0062E00D, counted at 0x0062DFCC): Row is the
    /// counter, which goes up before each walked child after the first of its parent; a first child keeps its parent's.
    #[test]
    fn walk_0x0062dcd0_files_the_running_counter_as_row() {
        let d = Chains::plain(&[(10, 0), (11, 10), (12, 11), (13, 11), (14, 10), (15, 0)]);
        let at: Vec<(i32, i32)> = walked(&d, &[]).into_iter().map(|e| (e.0, e.1)).collect();
        assert_eq!(at, [(10, 0), (11, 0), (12, 0), (13, 1), (14, 2), (15, 3)]);
    }

    /// 0x0062DD84 and 0x0062DFB1..0x0062DFBC: Column is the depth, from 0 at the root's children (Find 0x0062E9C0 passes
    /// 0), one more under a listed parent and the same under a hidden one.
    #[test]
    fn walk_0x0062dcd0_files_the_depth_as_column_not_counting_hidden_parents() {
        let mut d = Chains::plain(&[(10, 0), (11, 10), (12, 11), (20, 0), (21, 20)]);
        d.rows[0].2 = HIDDEN;
        let at: Vec<(i32, i32)> = walked(&d, &[10]).into_iter().map(|e| (e.0, e.2)).collect();
        assert_eq!(at, [(11, 0), (12, 1), (20, 0), (21, 1)]);
    }

    /// A world with a creature whose skills' list (+0x70C) and other list (+0x728) hold the headers given.
    fn creature(skills: &[i16], talents: &[i16]) -> (World, u32) {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", 0, Vec3::ZERO);
        let o = w.get_mut(c).unwrap();
        o.creature.minimized_skill_headers = skills.to_vec();
        o.creature.minimized_talent_headers = talents.to_vec();
        (w, c)
    }

    fn lists(w: &World, c: u32) -> (Vec<i16>, Vec<i16>) {
        let o = w.get(c).unwrap();
        (
            o.creature.minimized_skill_headers.clone(),
            o.creature.minimized_talent_headers.clone(),
        )
    }

    fn show(w: &mut World, c: u32, kind: u8, header: i16) {
        let mut f = Functions::new(w);
        handle_message_show_ability_header_message(&mut f, c, kind, header);
    }

    /// 0x006B09AA: type 3 takes the header out of the skills' list (+0x70C, 0x006B09C2); the other list keeps its own.
    #[test]
    fn show_ability_header_0x006b0980_type_3_expands_in_the_skills_list_only() {
        let (mut w, c) = creature(&[5, 6], &[5, 6]);
        show(&mut w, c, SHOW_HEADER_SKILL_TYPE, 5);
        assert_eq!(lists(&w, c), (vec![6], vec![5, 6]));
    }

    /// 0x006B09AE: any type but 3 takes it out of the other list (+0x728, 0x006B09F4); the skills' list keeps its own.
    #[test]
    fn show_ability_header_0x006b0980_any_other_type_expands_in_the_other_list_only() {
        for kind in [1u8, 2, 0, 4, 255] {
            let (mut w, c) = creature(&[5, 6], &[5, 6]);
            show(&mut w, c, kind, 5);
            assert_eq!(lists(&w, c), (vec![5, 6], vec![6]), "type {kind}");
        }
    }

    /// `MinimizedAbilityHeaderList::Remove` 0x006AFF00: `std::remove` (0x006AF310) then `erase` of the tail (0x006AF840)
    /// takes out every cell equal to the header, not the first alone.
    #[test]
    fn show_ability_header_0x006b0980_takes_out_every_equal_header() {
        let (mut w, c) = creature(&[7, 5, 7, 7], &[7, 7]);
        show(&mut w, c, SHOW_HEADER_SKILL_TYPE, 7);
        show(&mut w, c, 1, 7);
        assert_eq!(lists(&w, c), (vec![5], vec![]));
    }

    /// `std::remove` keeps the order of the headers it keeps.
    #[test]
    fn show_ability_header_0x006b0980_keeps_the_others_in_their_order() {
        let (mut w, c) = creature(&[9, 3, 8, 3, 1, 4], &[]);
        show(&mut w, c, SHOW_HEADER_SKILL_TYPE, 3);
        assert_eq!(lists(&w, c).0, vec![9, 8, 1, 4]);
    }

    /// A header not in the selected list (though it is in the other one), and an empty list: nothing changes.
    #[test]
    fn show_ability_header_0x006b0980_a_header_not_listed_changes_nothing() {
        let (mut w, c) = creature(&[1, 2], &[3, 4]);
        show(&mut w, c, SHOW_HEADER_SKILL_TYPE, 3);
        show(&mut w, c, 1, 1);
        assert_eq!(lists(&w, c), (vec![1, 2], vec![3, 4]));
        let (mut w, c) = creature(&[], &[]);
        show(&mut w, c, SHOW_HEADER_SKILL_TYPE, 1);
        show(&mut w, c, 1, 1);
        assert_eq!(lists(&w, c), (vec![], vec![]));
    }

    /// The header is the message's `short` (+4) compared whole: one with the same low byte is another header.
    #[test]
    fn show_ability_header_0x006b0980_compares_the_whole_short() {
        let (mut w, c) = creature(&[0x105, 5, -1], &[]);
        show(&mut w, c, SHOW_HEADER_SKILL_TYPE, 5);
        assert_eq!(lists(&w, c).0, vec![0x105, -1]);
    }

    /// The handler is the creature's own (0x006B0E90): an object that is not a creature, or no object, is left alone.
    #[test]
    fn show_ability_header_0x006b0980_reaches_only_a_creature() {
        let mut w = World::default();
        let p = w.add(ObjectType::Placeable, "p", "p", 0, Vec3::ZERO);
        w.get_mut(p).unwrap().creature.minimized_skill_headers = vec![5];
        show(&mut w, p, SHOW_HEADER_SKILL_TYPE, 5);
        show(&mut w, p + 1000, SHOW_HEADER_SKILL_TYPE, 5);
        assert_eq!(lists(&w, p).0, vec![5]);
    }

    fn hide(w: &mut World, c: u32, kind: u8, header: i16) {
        let mut f = Functions::new(w);
        handle_message_hide_ability_header_message(&mut f, c, kind, header);
    }

    /// 0x006B75DA: type 3 adds a header not yet there to the end of the skills' list (+0x70C); the other list keeps its own.
    #[test]
    fn hide_ability_header_type_3_collapses_in_the_skills_list_only() {
        let (mut w, c) = creature(&[1], &[2]);
        hide(&mut w, c, SHOW_HEADER_SKILL_TYPE, 5);
        assert_eq!(lists(&w, c), (vec![1, 5], vec![2]));
    }

    /// Any type but 3 adds it to the end of the other list (+0x728, 0x006B7632); the skills' list keeps its own.
    #[test]
    fn hide_ability_header_any_other_type_collapses_in_the_other_list_only() {
        for kind in [1u8, 2, 0, 4, 255] {
            let (mut w, c) = creature(&[1], &[2]);
            hide(&mut w, c, kind, 5);
            assert_eq!(lists(&w, c), (vec![1], vec![2, 5]), "type {kind}");
        }
    }

    /// `MinimizedAbilityHeaderList::IndexOf` (0x006AE450) not -1: a header already in the list is not added again.
    #[test]
    fn hide_ability_header_already_listed_changes_nothing() {
        let (mut w, c) = creature(&[4, 5, 6], &[7, 8]);
        hide(&mut w, c, SHOW_HEADER_SKILL_TYPE, 5);
        hide(&mut w, c, 1, 8);
        assert_eq!(lists(&w, c), (vec![4, 5, 6], vec![7, 8]));
    }

    /// Whether it is there is asked of the list the type selects only: a header in the other list is still added.
    #[test]
    fn hide_ability_header_looks_only_in_the_selected_list() {
        let (mut w, c) = creature(&[], &[5]);
        hide(&mut w, c, SHOW_HEADER_SKILL_TYPE, 5);
        assert_eq!(lists(&w, c), (vec![5], vec![5]));
        let (mut w, c) = creature(&[6], &[]);
        hide(&mut w, c, 1, 6);
        assert_eq!(lists(&w, c), (vec![6], vec![6]));
    }

    /// `push_back` (0x006B1140): headers stay in the order they were hidden in; one with the same low byte is another header.
    #[test]
    fn hide_ability_header_keeps_the_order_hidden_in() {
        let (mut w, c) = creature(&[], &[]);
        for h in [9, 3, 0x105, 5, 3, -1] {
            hide(&mut w, c, SHOW_HEADER_SKILL_TYPE, h);
        }
        assert_eq!(lists(&w, c).0, vec![9, 3, 0x105, 5, -1]);
    }

    /// Hidden, shown (0x006B0980) and hidden again: the show takes it out, and the hide puts it back at the end.
    #[test]
    fn hide_ability_header_after_show_collapses_again() {
        let (mut w, c) = creature(&[1, 2], &[]);
        hide(&mut w, c, SHOW_HEADER_SKILL_TYPE, 5);
        show(&mut w, c, SHOW_HEADER_SKILL_TYPE, 5);
        assert_eq!(lists(&w, c).0, vec![1, 2]);
        show(&mut w, c, SHOW_HEADER_SKILL_TYPE, 1);
        hide(&mut w, c, SHOW_HEADER_SKILL_TYPE, 1);
        assert_eq!(lists(&w, c).0, vec![2, 1]);
    }

    /// The handler is the creature's own: an object that is not a creature, or no object, is left alone.
    #[test]
    fn hide_ability_header_reaches_only_a_creature() {
        let mut w = World::default();
        let p = w.add(ObjectType::Placeable, "p", "p", 0, Vec3::ZERO);
        hide(&mut w, p, SHOW_HEADER_SKILL_TYPE, 5);
        hide(&mut w, p + 1000, SHOW_HEADER_SKILL_TYPE, 5);
        assert_eq!(lists(&w, p), (vec![], vec![]));
    }
}

/// The level-up screen's ability lists: `AbilityChains::Walk` (0x0062DCD0) and what it files in each `AbilityGUIInfo`.
#[cfg(test)]
mod ability_chains_tests {
    use crate::test_support::world;
    use crate::{
        gui::chains::{ability_chains, handle_message_find_ability_chains_message},
        scripting::functions::Functions,
        world::game::Data,
    };

    /// abi_base rows 10 to 13, talents the creature can learn: 11 and 13 hang from 10, 12 from 11.
    struct Tree;

    const ROWS: [(i32, i32); 4] = [(10, 0), (11, 10), (12, 11), (13, 10)];

    impl Data for Tree {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            if table != 1 {
                return Some(0);
            }
            let (_, prereq) = ROWS.iter().copied().find(|r| r.0 == row)?;
            Some(match column {
                "UseType" | "AbilityType" => 1,
                "PrereqAbility" => prereq,
                "ShowInCharGen" => 7,
                _ => 0,
            })
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
            (table == 1).then_some(ROWS.len() as i32)
        }
        fn m2da_row_id(&self, table: i32, index: i32, _: &str) -> Option<i32> {
            (table == 1).then(|| ROWS[index as usize].0)
        }
    }

    /// `AbilityChains::Walk` 0x0062DD74 files the running counter in the attribute the AbilityGUIInfo constructor names "Row" (+0x68)
    /// and 0x0062DD84 the depth in "Column" (+0x78): a branch that follows another one starts a new row, and the depth is how far
    /// down its own chain the ability is.
    #[test]
    fn walk_0x0062dcd0_files_the_counter_as_row_and_the_depth_as_column() {
        let (mut w, _) = world();
        let hero = w.hero();
        let mut f = Functions::new(&mut w);
        f.data = Some(&Tree);
        let at: Vec<(i32, i32, i32)> = ability_chains(&mut f, hero, 1, 2)
            .into_iter()
            .map(|e| (e.id, e.row, e.column))
            .collect();
        assert_eq!(at, [(10, 0, 0), (11, 0, 1), (12, 0, 2), (13, 1, 1)]);
    }

    /// Fixture: the talents' type, the type of every row of [`Tree`].
    const TALENTS: i32 = 1;
    /// Fixture: the spells' type, which no row of [`Tree`] has.
    const SPELLS: i32 = 2;
    /// Fixture: the level-up screen's mode, a bit of every row's ShowInCharGen (7) in [`Tree`].
    const LEVEL_UP: i32 = 2;
    /// Fixture: a mode with no bit of [`Tree`]'s ShowInCharGen (7), so no child is walked.
    const UNSHOWN_MODE: i32 = 8;
    /// Fixture: an id no object has.
    const NO_SUCH_OBJECT: u32 = 0x7FFF_FFF0;

    /// `GameModeGUI::HandleMessage_FindAbilityChainsMessage` 0x00718090: `GetCreatureById` (0x005D58C0, at 0x007180A0) answers
    /// null for an id no object has, and the handler returns false at 0x007180A9 without calling `FindAbilityChains`, so no list
    /// is made.
    #[test]
    fn find_ability_chains_0x00718090_makes_no_list_for_an_id_with_no_object() {
        let (mut w, _) = world();
        let mut f = Functions::new(&mut w);
        f.data = Some(&Tree);
        assert_eq!(
            handle_message_find_ability_chains_message(&mut f, NO_SUCH_OBJECT, TALENTS, LEVEL_UP),
            None
        );
    }

    /// 0x00718090: `GetCreatureById` (0x005D58C0) answers null for an object whose type is not a creature (6), so the handler
    /// returns false at 0x007180A9 and makes no list, even where tables would give one.
    #[test]
    fn find_ability_chains_0x00718090_makes_no_list_for_an_object_that_is_no_creature() {
        let (mut w, _) = world();
        let module = w.module();
        let mut f = Functions::new(&mut w);
        f.data = Some(&Tree);
        assert_eq!(
            handle_message_find_ability_chains_message(&mut f, module, TALENTS, LEVEL_UP),
            None
        );
    }

    /// 0x00718090 for a creature: the message's +8 (the type) and +0xC (the mode) go to `FindAbilityChains` (0x00719A90 ->
    /// 0x0062E9C0) at 0x007180B6-0x007180BD, so the handler's list is the creature's list for that type and mode, and it
    /// answers true (0x007180CD) with it.
    #[test]
    fn find_ability_chains_0x00718090_gives_a_creatures_list_for_the_type_and_mode() {
        let (mut w, _) = world();
        let hero = w.hero();
        let mut f = Functions::new(&mut w);
        f.data = Some(&Tree);
        let talents = handle_message_find_ability_chains_message(&mut f, hero, TALENTS, LEVEL_UP);
        assert_eq!(
            talents.as_ref().map(|l| l.iter().map(|e| e.id).collect::<Vec<_>>()),
            Some(vec![10, 11, 12, 13])
        );
        assert_eq!(talents, Some(ability_chains(&mut f, hero, TALENTS, LEVEL_UP)));
    }

    /// 0x007180B6 / 0x007180B9: the type is the message's +8 and the mode its +0xC, not the other way: a type no row has
    /// gives a creature an empty list (and still true), and a mode no row is shown in walks no child.
    #[test]
    fn find_ability_chains_0x00718090_passes_the_type_and_the_mode_in_their_places() {
        let (mut w, _) = world();
        let hero = w.hero();
        let mut f = Functions::new(&mut w);
        f.data = Some(&Tree);
        assert_eq!(
            handle_message_find_ability_chains_message(&mut f, hero, SPELLS, LEVEL_UP),
            Some(Vec::new()),
            "a type no row has"
        );
        let unshown = handle_message_find_ability_chains_message(&mut f, hero, TALENTS, UNSHOWN_MODE);
        assert_eq!(unshown, Some(ability_chains(&mut f, hero, TALENTS, UNSHOWN_MODE)));
        assert_ne!(
            unshown,
            Some(ability_chains(&mut f, hero, TALENTS, LEVEL_UP)),
            "a mode none of the children is shown in"
        );
    }

    /// Fixture: character generation's mode, a bit of every row's ShowInCharGen (7) in [`Tree`].
    const CHARGEN: i32 = 1;

    /// `GameModeCharGen::HandleMessage_FindAbilityChainsMessage` 0x00719450: `GetCreatureById` (0x005D58C0, at 0x0071945F)
    /// answers null for an id no object has, and the handler returns false at 0x00719466 without calling
    /// `FindAbilityChains`, so no list is made.
    #[test]
    fn chargen_find_ability_chains_0x00719450_makes_no_list_for_an_id_with_no_object() {
        let (mut w, _) = world();
        let mut f = Functions::new(&mut w);
        f.data = Some(&Tree);
        assert_eq!(
            handle_message_find_ability_chains_message(&mut f, NO_SUCH_OBJECT, TALENTS, CHARGEN),
            None
        );
    }

    /// 0x00719450: `GetCreatureById` (0x005D58C0) answers null for an object that is not a creature (type 6), so the handler
    /// returns false at 0x00719466 and makes no list, even where tables would give one.
    #[test]
    fn chargen_find_ability_chains_0x00719450_makes_no_list_for_an_object_that_is_no_creature() {
        let (mut w, _) = world();
        let module = w.module();
        let mut f = Functions::new(&mut w);
        f.data = Some(&Tree);
        assert_eq!(
            handle_message_find_ability_chains_message(&mut f, module, TALENTS, CHARGEN),
            None
        );
    }

    /// 0x00719450 for a creature: the handler answers true (0x0071947E) with the list `FindAbilityChains` (0x00719A90 ->
    /// 0x0062E9C0) makes of the creature's stats, the talents' tree in its order.
    #[test]
    fn chargen_find_ability_chains_0x00719450_gives_a_creatures_list() {
        let (mut w, _) = world();
        let hero = w.hero();
        let mut f = Functions::new(&mut w);
        f.data = Some(&Tree);
        let talents = handle_message_find_ability_chains_message(&mut f, hero, TALENTS, CHARGEN);
        assert_eq!(
            talents.as_ref().map(|l| l.iter().map(|e| e.id).collect::<Vec<_>>()),
            Some(vec![10, 11, 12, 13])
        );
        assert_eq!(talents, Some(ability_chains(&mut f, hero, TALENTS, CHARGEN)));
    }

    /// 0x00719468 / 0x0071946B: the type is the message's +8 and the mode its +0xC: a type no row has gives a creature an
    /// empty list (and still true), and a mode no row is shown in gives that mode's list, not the chargen one.
    #[test]
    fn chargen_find_ability_chains_0x00719450_passes_the_type_and_the_mode_in_their_places() {
        let (mut w, _) = world();
        let hero = w.hero();
        let mut f = Functions::new(&mut w);
        f.data = Some(&Tree);
        assert_eq!(
            handle_message_find_ability_chains_message(&mut f, hero, SPELLS, CHARGEN),
            Some(Vec::new()),
            "a type no row has"
        );
        let unshown = handle_message_find_ability_chains_message(&mut f, hero, TALENTS, UNSHOWN_MODE);
        assert_eq!(unshown, Some(ability_chains(&mut f, hero, TALENTS, UNSHOWN_MODE)));
        assert_ne!(
            unshown,
            Some(ability_chains(&mut f, hero, TALENTS, CHARGEN)),
            "a mode none of the children is shown in"
        );
    }
}
