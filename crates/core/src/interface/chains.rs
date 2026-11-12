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

use crate::vm::functions::Functions;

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

/// The creature's list of a type for a mode, in the engine's order.
pub fn ability_chains(f: &mut Functions<'_>, creature: u32, kind: i32, mode: i32) -> Vec<ChainEntry> {
    if !(1..=3).contains(&kind) {
        return Vec::new();
    }
    let Some(d) = f.data else { return Vec::new() };
    let count = d.m2da_rows(ABI_BASE, "").unwrap_or(0);
    let int = |c: &str, id: i32| d.m2da_int(ABI_BASE, c, id, "").unwrap_or(0);
    let rows: Vec<Row> = (0..count)
        .filter_map(|i| d.m2da_row_id(ABI_BASE, i, ""))
        .filter(|&id| id > 0 && int("UseType", id) != 0 && int("AbilityType", id) == kind)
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
    #[allow(clippy::too_many_arguments)]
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
        let use_type = int("UseType", r.id);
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
