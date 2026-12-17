//! The plot actions control: the actions offered on screen, by set and state.

use crate::game::Game;
mod cooldowns;
mod events;
mod save;

pub use cooldowns::{Cooldown, update_module};
pub use events::{handle_message_use_plot_action_message, use_plot_action_event};

/// The plot actions control (ArmyControl, 0x006FD5C2): which set it shows (0 hides it), whether the player can use it
/// (`Enabled`, true until a script says otherwise: the constructor's bool at +0x48 is made 1), its actions and the list
/// shown (five slots, the bar's buttons).
#[derive(Clone, Debug)]
pub struct PlotActions {
    pub set: i32,
    pub enabled: bool,
    /// `NewActionSet` (+0x58): SetPlotActionSet made it 1 (0x006FDB40); the bar plays its intro and clears it.
    pub new_set: bool,
    /// The shown list (+0x68): each slot's action, its row of [`Self::table`], none for the engine's empty one
    /// (`ArmyInfo(0, 0)`). Empty while the set is 0.
    pub shown: Vec<Option<usize>>,
    /// The engine's actions (+0x58, one `ArmyInfo` per plotactiondefines row with an ID and an ActionSet) in the
    /// table's row order. Loaded from the data tables once.
    pub table: Vec<ArmyInfo>,
}

impl Default for PlotActions {
    fn default() -> Self {
        Self {
            set: 0,
            enabled: true,
            new_set: false,
            shown: Vec::new(),
            table: Vec::new(),
        }
    }
}

/// One action (`ArmyInfo`, made by `ArmyInfo::ArmyInfo` 0x006FCBD0 for a row): each row its own, so two rows of one id
/// keep two states, though a script reaches only the last ([`PlotActions::find_army_info_by_id`]).
#[derive(Clone, Debug, PartialEq)]
pub struct ArmyInfo {
    /// Its id (+0x5C) and ActionSet.
    pub id: i32,
    pub set: i32,
    /// Its state, 0 as made.
    pub state: i32,
    /// Its count (`Health`, +0x7C), [`ARMY_INFO_DEFAULT_COUNT`] as made.
    pub count: i32,
    /// Flagged Updated (+0x8C): a state raised to 1 from 0 or 2 (ForScript_SetPlotActionState 0x006FD150), or saved
    /// so; the bar clears it when the player rolls over the button.
    pub updated: bool,
    /// Its cooldown under way (+0x9C, +0xA0, +0xB0 and +0xC0 to +0xE0), none as made.
    pub cooldown: Option<Cooldown>,
}

impl ArmyInfo {
    fn new((id, set): (i32, i32)) -> Self {
        Self {
            id,
            set,
            state: 0,
            count: ARMY_INFO_DEFAULT_COUNT,
            updated: false,
            cooldown: None,
        }
    }
}

/// plotactiondefines' number in the data tables (`LoadArmyInfosFromGda` 0x006FDA30: `PUSH 0x8e` at 0x006FDA69).
#[cfg(test)]
const PLOT_ACTION_DEFINES: i32 = crate::tables::plotactiondefines::ID;

/// An action's count (`Health`, ArmyInfo +0x7C) as `ArmyInfo::ArmyInfo` (0x006FCBD0) makes it, before a script sets
/// one: -1, which the bar's movie shows as no counter.
pub const ARMY_INFO_DEFAULT_COUNT: i32 = -1;

/// The number of slots the set's list is padded to (ForScript_SetPlotActionSet 0x006FDB40: `5 - size` empty entries).
const PLOT_ACTION_SLOTS: usize = 5;

impl PlotActions {
    /// The engine's action list from the rows of plotactiondefines, `(ID, ActionSet)` in the merged table's row order
    /// (`ArmyControl::LoadArmyInfosFromGda` 0x006FDA30, ID 15874): an `ArmyInfo` only for a row whose ID and ActionSet
    /// are both non-zero, so an action with no set is never on the bar.
    pub fn load_table(&mut self, rows: impl IntoIterator<Item = (i32, i32)>) {
        self.table = rows
            .into_iter()
            .filter(|&(id, set)| id != 0 && set != 0)
            .map(ArmyInfo::new)
            .collect();
    }

    /// `ArmyControl::LoadArmyInfosFromGda` (0x006FDA30): plotactiondefines ([`crate::tables::plotactiondefines::ID`],
    /// `FindTable(0x8E)` at 0x006FDA6E) walked by row index (0x006FDA94-0x006FDB22), each row's ID and ActionSet read
    /// (slot +0x48 at 0x006FDAA6 and 0x006FDABC). A row both cells of which are read and non-zero is an action, in row
    /// order ([`Self::load_table`]); any other is passed by. With no table the list stays empty. Each action starts as
    /// `ArmyInfo::ArmyInfo` (0x006FCBD0) makes it: state 0, count [`ARMY_INFO_DEFAULT_COUNT`], not Updated, no
    /// cooldown.
    pub fn load_army_infos_from_gda(&mut self, data: &dyn crate::world::game::Data) {
        use crate::tables::plotactiondefines;
        let rows = plotactiondefines::ids(data)
            .into_iter()
            .flatten()
            .filter_map(|id| Some((id, plotactiondefines::action_set(data, id)?)));
        self.load_table(rows);
    }

    /// SetPlotActionSet (ForScript_SetPlotActionSet 0x006FDB40): the set becomes current; 0 empties the list; else
    /// NewActionSet is 1 and the list holds each action whose state is not 0 and whose ActionSet is the set, in the
    /// action list's order, padded to five slots.
    pub fn set_set(&mut self, set: i32) {
        self.set = set;
        self.shown.clear();
        if set == 0 {
            return;
        }
        self.new_set = true;
        self.shown = (0..self.table.len())
            .filter(|&r| self.table[r].set == set && self.table[r].state != 0)
            .map(Some)
            .collect();
        self.shown.resize(self.shown.len().max(PLOT_ACTION_SLOTS), None);
    }

    /// `ArmyControl::FindArmyInfoById` (0x006FCA50): the row of the action of that id in the list, the last if the table
    /// repeats one (the loop keeps the last match).
    fn find_army_info_by_id(&self, id: i32) -> Option<usize> {
        self.table.iter().rposition(|a| a.id == id)
    }

    /// The action a script's id reaches ([`Self::find_army_info_by_id`]).
    pub fn info(&self, id: i32) -> Option<&ArmyInfo> {
        self.find_army_info_by_id(id).map(|r| &self.table[r])
    }

    fn info_mut(&mut self, id: i32) -> Option<&mut ArmyInfo> {
        self.find_army_info_by_id(id).map(|r| &mut self.table[r])
    }

    /// The action shown in `slot`, none for an empty slot or one past the list.
    pub fn shown_info(&self, slot: usize) -> Option<&ArmyInfo> {
        self.shown.get(slot).copied().flatten().map(|r| &self.table[r])
    }

    /// `ForScript_GetPlotActionState` (0x006FD020): the action's state, 0 for an id the list lacks.
    pub fn get_plot_action_state(&self, id: i32) -> i32 {
        self.info(id).map_or(0, |a| a.state)
    }

    /// `ForScript_GetPlotActionCount` (0x006FD080): the action's count, [`ARMY_INFO_DEFAULT_COUNT`] where none was set
    /// (the constructor's), 0 for an id the list lacks.
    pub fn get_plot_action_count(&self, id: i32) -> i32 {
        self.info(id).map_or(0, |a| a.count)
    }

    /// `ForScript_SetPlotActionCount` (0x006FD050): the action's count; nothing for an id the list lacks.
    pub fn set_plot_action_count(&mut self, id: i32, count: i32) {
        if let Some(a) = self.info_mut(id) {
            a.count = count;
        }
    }

    /// SetPlotActionState (ForScript_SetPlotActionState 0x006FD150): the state is stored; from 0 or 2 to 1 the action
    /// is flagged Updated; to 0 it leaves its slot (the slot empties, the rest do not close up); from 0 to anything
    /// else it takes the first empty slot, whatever its set (no test of the set is read there), where the list has any.
    pub fn set_state(&mut self, id: i32, state: i32) {
        // `FindArmyInfoById` (0x006FCA50) finds none for an id the list lacks: nothing is stored.
        let Some(row) = self.find_army_info_by_id(id) else {
            return;
        };
        let a = &mut self.table[row];
        let old = std::mem::replace(&mut a.state, state);
        if matches!(old, 0 | 2) && state == 1 {
            a.updated = true;
        }
        if state == 0 {
            if let Some(slot) = self.shown.iter_mut().find(|s| **s == Some(row)) {
                *slot = None;
            }
        } else if old == 0
            && !self.shown.contains(&Some(row))
            && let Some(slot) = self.shown.iter_mut().find(|s| s.is_none())
        {
            *slot = Some(row);
        }
    }
}

#[cfg(test)]
impl PlotActions {
    /// The cooldown of the action a script's id reaches.
    pub(crate) fn cooldown_of(&self, id: i32) -> &Cooldown {
        self.info(id).and_then(|a| a.cooldown.as_ref()).expect("a cooldown")
    }

    /// The shown list's ids, 0 for an empty slot.
    pub(crate) fn shown_ids(&self) -> Vec<i32> {
        (0..self.shown.len())
            .map(|s| self.shown_info(s).map_or(0, |a| a.id))
            .collect()
    }

    /// The actions' (id, ActionSet), in the list's order.
    pub(crate) fn rows(&self) -> Vec<(i32, i32)> {
        self.table.iter().map(|a| (a.id, a.set)).collect()
    }
}

/// The plot actions' list loaded from plotactiondefines ([`PlotActions::load_army_infos_from_gda`]) the first time
/// it is needed.
pub(crate) fn plot_action_table(game: &mut Game<'_>) {
    if game.tables.has_install() && game.world.plots().actions.table.is_empty() {
        game.world.plots_mut().actions.load_army_infos_from_gda(game.tables);
    }
}

#[cfg(test)]
mod cooldown_tests;
#[cfg(test)]
mod event_tests;
#[cfg(test)]
mod save_tests;
#[cfg(test)]
mod state_tests;
#[cfg(test)]
mod table_tests;
#[cfg(test)]
mod test_support;
