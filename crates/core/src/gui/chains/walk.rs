use super::ChainEntry;
use super::table::{ABI_BASE, GUI_TYPES, listed_abilities};
use crate::game::combat::{ability_available, gui_ability_record_use_type};
use crate::scripting::commands::Functions;
use crate::world::{World, game::Data};

/// The appearance table and the GUI type of a hidden class ability.
pub(super) const APPEARANCE: i32 = 2;
const HIDDEN: i32 = 12;

struct Row {
    id: i32,
    gui_type: i32,
    prereq: i32,
    show: i32,
}

/// The creature's list of a type for a mode, in the engine's order.
pub fn ability_chains(f: &mut Functions<'_>, creature: u32, kind: i32, mode: i32) -> Vec<ChainEntry> {
    if !(1..=3).contains(&kind) {
        return Vec::new();
    }
    let Some(tables) = f.game.tables else {
        return Vec::new();
    };
    let rows: Vec<Row> = listed_abilities(tables)
        .filter(|&(_, listed_kind, _)| listed_kind == kind)
        .map(|(id, _, gui_type)| Row {
            id,
            gui_type,
            prereq: tables.m2da_int(ABI_BASE, "PrereqAbility", id, "").unwrap_or(0),
            show: tables.m2da_int(ABI_BASE, "ShowInCharGen", id, "").unwrap_or(7),
        })
        .collect();

    let mut walk = Walk {
        rows: &rows,
        tables,
        creature,
        mode,
        humanoid: None,
        entries: Vec::new(),
        row: 0,
    };
    walk.visit_children(f.game.world, 0, 0);
    walk.entries
}

struct Walk<'a> {
    rows: &'a [Row],
    tables: &'a dyn Data,
    creature: u32,
    mode: i32,
    humanoid: Option<bool>,
    entries: Vec<ChainEntry>,
    row: i32,
}

impl Walk<'_> {
    /// Walks in table order. The running row advances between walked siblings, even when either is hidden.
    fn visit_children(&mut self, world: &mut World, parent: i32, column: i32) {
        let mut first = true;
        for child in self.rows.iter().filter(|r| r.prereq == parent) {
            if !self.allowed(world, child) {
                continue;
            }
            self.row += i32::from(!first);
            first = false;
            let visible = child.gui_type != HIDDEN;
            if visible {
                let entry = self.entry(world, child, column);
                self.entries.push(entry);
            }
            self.visit_children(world, child.id, column + i32::from(visible));
        }
    }

    fn allowed(&mut self, world: &World, r: &Row) -> bool {
        if r.show & self.mode == 0 {
            return false;
        }
        let held = world.abilities(self.creature);
        let has = |id| held.is_some_and(|abilities| abilities.holds(id));
        if r.gui_type == HIDDEN && !has(r.id) {
            return false;
        }
        let gui = |column| self.tables.m2da_int(GUI_TYPES, column, r.gui_type, "").unwrap_or(0);
        if gui("Flags") & 1 != 0
            && !*self.humanoid.get_or_insert_with(|| {
                let appearance = world.model_state(self.creature).map_or(0, |m| m.appearance);
                self.tables
                    .m2da_string(APPEARANCE, "CombatModelTree", appearance, "")
                    .is_some_and(|tree| tree.contains("combat_humanoid"))
            })
        {
            return false;
        }
        let needs = gui("Ability");
        if needs != 0 && !has(needs) {
            return false;
        }
        gui("Orphanage") == 0 || has(r.id)
    }

    fn entry(&self, world: &mut World, r: &Row, column: i32) -> ChainEntry {
        ChainEntry {
            id: r.id,
            use_type: gui_ability_record_use_type(self.tables, r.id).unwrap_or(0),
            icon: self.tables.m2da_string(ABI_BASE, "Icon", r.id, "").unwrap_or_default(),
            gui_type: r.gui_type,
            prereq: r.prereq,
            state: if world.abilities(self.creature).is_some_and(|held| held.holds(r.id)) {
                1
            } else if ability_available(world, self.tables, self.creature, r.id) {
                2
            } else {
                3
            },
            row: self.row,
            column,
        }
    }
}
