//! The plot actions control: the actions offered on screen, by set and state.

use crate::vm::functions::Functions;
use std::collections::HashMap;

/// The plot actions control (ArmyControl, 0x006FD5C2): which set it shows (0 hides it), whether the player can use it
/// (`Enabled`, true until a script says otherwise: the constructor's bool at +0x48 is made 1), each action's state and
/// count as scripts set them, and the list shown (five slots, the bar's buttons).
#[derive(Clone, Debug)]
pub struct PlotActions {
    pub set: i32,
    pub enabled: bool,
    pub states: HashMap<i32, i32>,
    pub counts: HashMap<i32, i32>,
    /// The actions flagged Updated (ArmyInfo +0x8C): a state raised to 1 from 0 or 2 (ForScript_SetPlotActionState
    /// 0x006FD150), or saved so; the bar clears it when the player rolls over the button.
    pub updated: std::collections::HashSet<i32>,
    /// `NewActionSet` (+0x58): SetPlotActionSet made it 1 (0x006FDB40); the bar plays its intro and clears it.
    pub new_set: bool,
    /// The shown list: an action's id in each slot, 0 for an empty slot. Empty while the set is 0.
    pub shown: Vec<i32>,
    /// The engine's actions (ArmyInfo, one per plotactiondefines row) in their order: (id, ActionSet). Loaded from the
    /// data tables once (the order of the rows is inferred: ascending id, #169).
    pub table: Vec<(i32, i32)>,
    /// A saved set whose list is not yet built (the load calls SetPlotActionSet, 0x006FDCF0, needing the table).
    pub stale: bool,
}

impl Default for PlotActions {
    fn default() -> Self {
        PlotActions {
            set: 0,
            enabled: true,
            states: HashMap::new(),
            counts: HashMap::new(),
            updated: Default::default(),
            new_set: false,
            shown: Vec::new(),
            table: Vec::new(),
            stale: false,
        }
    }
}

/// The number of slots the set's list is padded to (ForScript_SetPlotActionSet 0x006FDB40: `5 - size` empty entries).
pub const PLOT_ACTION_SLOTS: usize = 5;

impl PlotActions {
    /// The engine's action list from the table of plotactiondefines (ID and ActionSet).
    pub fn load_table(&mut self, set_of: impl Fn(i32) -> Option<i32>) {
        self.table = (1..=255).filter_map(|id| set_of(id).map(|s| (id, s))).collect();
    }

    /// SetPlotActionSet (ForScript_SetPlotActionSet 0x006FDB40): the set becomes current; 0 empties the list; else
    /// NewActionSet is 1 and the list holds each action whose state is not 0 and whose ActionSet is the set, in the
    /// action list's order, padded to five slots.
    pub fn set_set(&mut self, set: i32) {
        self.set = set;
        self.stale = false;
        self.shown.clear();
        if set == 0 {
            return;
        }
        self.new_set = true;
        for &(id, of) in &self.table {
            if of == set && self.states.get(&id).copied().unwrap_or(0) != 0 {
                self.shown.push(id);
            }
        }
        while self.shown.len() < PLOT_ACTION_SLOTS {
            self.shown.push(0);
        }
    }

    /// SetPlotActionState (ForScript_SetPlotActionState 0x006FD150): the state is stored; from 0 or 2 to 1 the action is
    /// flagged Updated; to 0 it leaves its slot (the slot empties, the rest do not close up); from 0 to anything else it
    /// takes the first empty slot, whatever its set (no test of the set is read there), where the list has any.
    pub fn set_state(&mut self, id: i32, state: i32) {
        let old = self.states.insert(id, state).unwrap_or(0);
        if !self.table.iter().any(|&(i, _)| i == id) {
            return;
        }
        if matches!(old, 0 | 2) && state == 1 {
            self.updated.insert(id);
        }
        if state == 0 {
            if let Some(slot) = self.shown.iter_mut().find(|s| **s == id) {
                *slot = 0;
            }
        } else if old == 0
            && !self.shown.contains(&id)
            && let Some(slot) = self.shown.iter_mut().find(|s| **s == 0)
        {
            *slot = id;
        }
    }
}

impl Functions<'_> {
    /// The plot actions' list loaded from plotactiondefines (table 142) the first time it is needed.
    pub(super) fn plot_action_table(&mut self) {
        if self.world.plot_actions.table.is_empty()
            && let Some(d) = self.data
        {
            self.world
                .plot_actions
                .load_table(|id| d.m2da_int(142, "ActionSet", id, ""));
        }
    }
}
