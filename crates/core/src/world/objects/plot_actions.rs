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
    /// The engine's actions (ArmyInfo, one per plotactiondefines row with an ID and an ActionSet) in the table's row order:
    /// (id, ActionSet). Loaded from the data tables once.
    pub table: Vec<(i32, i32)>,
    /// A saved set whose list is not yet built (the load calls SetPlotActionSet, 0x006FDCF0, needing the table).
    pub stale: bool,
    /// The actions' cooldowns under way, by action id (`ArmyInfo` +0x9C, +0xA0, +0xB0 and +0xC0 to +0xE0).
    pub cooldowns: HashMap<i32, Cooldown>,
}

/// An action's cooldown (`ScriptBackend::ForScript_SETPLOTACTIONCOOLDOWN` 0x006FCF40).
#[derive(Clone, Debug, PartialEq)]
pub struct Cooldown {
    /// The seconds it was set to (+0x9C) and what is left (`CooldownTime`, +0xA0).
    pub total: f32,
    pub remaining: f32,
    /// `CooldownPercent` (+0xB0): the part left, 1 when set.
    pub percent: f32,
    /// The event sent when it ends (+0xC0), who sends it (+0xC4, the script's caller) and who gets it (+0xC8), and the script
    /// the event runs in place of the target's own (+0xCC), empty for none.
    pub event: i32,
    pub caller: u32,
    pub target: u32,
    pub script: String,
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
            cooldowns: HashMap::new(),
        }
    }
}

/// The number of slots the set's list is padded to (ForScript_SetPlotActionSet 0x006FDB40: `5 - size` empty entries).
pub const PLOT_ACTION_SLOTS: usize = 5;

impl PlotActions {
    /// The engine's action list from the rows of plotactiondefines, `(ID, ActionSet)` in the merged table's row order
    /// (`ArmyControl::LoadArmyInfosFromGda` 0x006FDA30, ID 15874): an `ArmyInfo` only for a row whose ID and ActionSet are
    /// both non-zero, so an action with no set is never on the bar.
    pub fn load_table(&mut self, rows: impl IntoIterator<Item = (i32, i32)>) {
        self.table = rows.into_iter().filter(|&(id, set)| id != 0 && set != 0).collect();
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

    /// `ArmyControl::FindArmyInfoById` (0x006FCA50): the action of that id in the list, the last if the table repeats one.
    pub fn find_army_info_by_id(&self, id: i32) -> Option<usize> {
        self.table.iter().rposition(|&(i, _)| i == id)
    }

    /// `ForScript_GetPlotActionState` (0x006FD020): the action's state, 0 for an id the list lacks.
    pub fn get_plot_action_state(&self, id: i32) -> i32 {
        self.find_army_info_by_id(id)
            .map_or(0, |_| self.states.get(&id).copied().unwrap_or(0))
    }

    /// `ForScript_GetPlotActionCount` (0x006FD080): the action's count, 0 for an id the list lacks.
    pub fn get_plot_action_count(&self, id: i32) -> i32 {
        self.find_army_info_by_id(id)
            .map_or(0, |_| self.counts.get(&id).copied().unwrap_or(0))
    }

    /// `ForScript_SetPlotActionCount` (0x006FD050): the action's count; nothing for an id the list lacks.
    pub fn set_plot_action_count(&mut self, id: i32, count: i32) {
        if self.find_army_info_by_id(id).is_some() {
            self.counts.insert(id, count);
        }
    }

    /// Part of `ScriptBackend::ForScript_SETPLOTACTIONCOOLDOWN`: `ForScript_SETPLOTACTIONCOOLDOWN` (0x006FCF40): for an action in the list and a time of 0 or more, the cooldown starts
    /// at that time, 1.0 of it left, with the event to send when it ends. Any other call does nothing.
    pub fn set_plot_action_cooldown(
        &mut self,
        id: i32,
        seconds: f32,
        event: i32,
        caller: u32,
        target: u32,
        script: &str,
    ) {
        if self.find_army_info_by_id(id).is_some() && seconds >= 0.0 {
            self.cooldowns.insert(
                id,
                Cooldown {
                    total: seconds,
                    remaining: seconds,
                    percent: 1.0,
                    event,
                    caller,
                    target,
                    script: script.to_owned(),
                },
            );
        }
    }

    /// `ArmyInfo::ReadFromSave` (0x006FD0B0): one action as its saved struct gives it. The state (0x41CD, 0 where absent) and
    /// the count (0x41CE, 0 where absent) are stored as they are (0x006FD0F0, 0x006FD10C), none of [`Self::set_state`]'s work
    /// done: no Updated flag from the state, no slot of the shown list touched. The Updated flag is set to the saved byte
    /// only where the struct has the field (0x41CF, HasField at 0x006FD10E, the setter at 0x006FD144); `None` leaves it.
    pub fn read_from_save(&mut self, id: i32, state: i32, count: i32, updated: Option<bool>) {
        self.states.insert(id, state);
        self.counts.insert(id, count);
        match updated {
            Some(true) => {
                self.updated.insert(id);
            }
            Some(false) => {
                self.updated.remove(&id);
            }
            None => {}
        }
    }

    /// SetPlotActionState (ForScript_SetPlotActionState 0x006FD150): the state is stored; from 0 or 2 to 1 the action is
    /// flagged Updated; to 0 it leaves its slot (the slot empties, the rest do not close up); from 0 to anything else it
    /// takes the first empty slot, whatever its set (no test of the set is read there), where the list has any.
    pub fn set_state(&mut self, id: i32, state: i32) {
        // `FindArmyInfoById` (0x006FCA50) finds none for an id the list lacks: nothing is stored.
        if self.find_army_info_by_id(id).is_none() {
            return;
        }
        let old = self.states.insert(id, state).unwrap_or(0);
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
            let rows = (0..d.m2da_rows(142, "").unwrap_or(0)).filter_map(|i| {
                let id = d.m2da_row_id(142, i, "")?;
                Some((id, d.m2da_int(142, "ActionSet", id, "")?))
            });
            self.world.plot_actions.load_table(rows);
        }
    }
}

/// The event type a click on a plot action sends (`HandleMessage_UsePlotActionMessage` 0x006FC480 sets +0x20 to 0x44).
pub const USE_PLOT_ACTION: i32 = 0x44;

/// The event a click on plot action `id` sends (`ArmyControl::HandleMessage_UsePlotActionMessage` 0x006FC480): made by the
/// controlled creature (its object id, the attribute at creature+4, set at 0x006FC535), int 0 the action's id, the target
/// (+0x28) left invalid from the constructor. The caller delivers it at once to the creature's area (creature+0x254).
pub fn use_plot_action_event(controlled: u32, id: i32) -> crate::vm::events::EventData {
    let mut e = crate::vm::events::EventData::new(USE_PLOT_ACTION);
    e.creator = controlled;
    e.ints = vec![id];
    e
}

impl Functions<'_> {
    /// `CCModule::Update` (0x005FE800) as the mode's update reaches it: `GameMode::Update` (0x00694640) calls it only where
    /// there is a module (0x006946AC) and the mode's slot 20 answers true (0x006946B9; [`crate::GameMode::updates_module`]), so
    /// not in a load, a full-screen screen or the party picker. It updates the module's current area (`CCArea::Update`
    /// 0x0068AF30, which the app runs: the cutoff it hands the scene is camera/cutoff.rs's, `RoomsSeen` and the rooms' fade are
    /// world/rooms.rs's, and its layout update is the engine's own streaming of the area's chunks, which Bevy's assets replace) and then the army's cooldowns.
    pub fn update_module(&mut self, dt: f32) {
        if self.world.module() == crate::OBJECT_INVALID || !self.world.interface.game_mode.updates_module() {
            return;
        }
        self.update_army_cooldowns(dt);
    }

    /// `ArmyControl::UpdateCooldowns` (0x006FC7B0, from `CCModule::Update` 0x005FE82E each frame): with the game not paused (the
    /// client app's byte +0xD8: the pause, `CClientExoApp::SetPaused` 0x005D6740 writes it at 0x005D6769) and a controlled creature, each action in the list with time left
    /// loses `dt` (never below 0) and its percent is what is left of the whole; one that reaches 0 sends its event, at once
    /// (`AIMaster::DeliverNow(caller, target, 10, event)`), made by the controlled creature, int 0 the action's id and string 0
    /// the script where it has one. The cooldown stays at 0 afterwards, so the event is sent once.
    pub fn update_army_cooldowns(&mut self, dt: f32) {
        if self.world.paused() {
            return;
        }
        let controlled = crate::party::controlled(self.world);
        if self.world.get(controlled).is_none() {
            return;
        }
        let order: Vec<i32> = self.world.plot_actions.table.iter().map(|&(id, _)| id).collect();
        for id in order {
            let Some(c) = self.world.plot_actions.cooldowns.get_mut(&id) else {
                continue;
            };
            if c.remaining <= 0.0 {
                continue;
            }
            c.remaining = (c.remaining - dt).max(0.0);
            c.percent = c.remaining / c.total;
            // FLDZ; FCOMP of the new cooldown (not the fraction) at 0x006FC941: the event goes where it is exactly 0.
            if c.remaining != 0.0 {
                continue;
            }
            let mut e = crate::vm::events::EventData::new(c.event);
            e.creator = controlled;
            e.ints = vec![id];
            if !c.script.is_empty() {
                e.strings = vec![c.script.clone()];
            }
            let target = c.target;
            // `AIMaster::DeliverNow(+0xC4, +0xC8, 10, event)` (0x006FCA11): processed before it returns, not queued.
            self.run_event_script(target, e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;

    fn actions() -> PlotActions {
        let mut a = PlotActions::default();
        a.load_table([(1, 1), (2, 1)]);
        a
    }

    /// A cooldown starts full, only for an action the control has and a time that is not negative
    /// (ForScript_SETPLOTACTIONCOOLDOWN 0x006FCF40).
    #[test]
    fn a_cooldown_starts_full_for_a_known_action_only() {
        let mut a = actions();
        a.set_plot_action_cooldown(9, 5.0, 7, 0, 0, "");
        a.set_plot_action_cooldown(1, -1.0, 7, 0, 0, "");
        assert!(a.cooldowns.is_empty());
        a.set_plot_action_cooldown(1, 5.0, 7, 0, 0, "");
        assert_eq!(a.cooldowns[&1].percent, 1.0);
        assert_eq!(a.cooldowns[&1].remaining, 5.0);
    }

    /// The ends of a cooldown are announced once and the clock stands while the game is paused (UpdateCooldowns 0x006FC7B0).
    #[test]
    fn a_cooldown_ends_once_and_stops_while_paused() {
        use crate::world::{ObjectType, World};
        let mut w = World::default();
        let hero = w.add(ObjectType::Creature, "hero", "hero", 0, Vec3::ZERO);
        w.party_state.selection = vec![hero];
        let mut a = actions();
        a.set_plot_action_cooldown(1, 1.0, 7, 0, 0, "");
        w.plot_actions = a;
        w.set_paused(true);
        Functions::new(&mut w).update_army_cooldowns(2.0);
        assert_eq!(w.plot_actions.cooldowns[&1].remaining, 1.0);
        w.set_paused(false);
        Functions::new(&mut w).update_army_cooldowns(0.4);
        assert!((w.plot_actions.cooldowns[&1].percent - 0.6).abs() < 1e-6);
        Functions::new(&mut w).update_army_cooldowns(2.0);
        assert_eq!(w.plot_actions.cooldowns[&1].percent, 0.0);
    }

    /// An action shown in slot 0 with state 1, count 2 and flagged Updated: what a load reads over.
    fn shown_action() -> PlotActions {
        let mut a = actions();
        a.set_set(1);
        a.set_state(1, 1);
        a.set_plot_action_count(1, 2);
        a
    }

    /// `ArmyInfo::ReadFromSave` (0x006FD0B0) with no struct reads nothing (0x006FD0B8 `JZ 0x006fd146`): an action the save has
    /// no struct for keeps its state, count and Updated flag while another is read.
    #[test]
    fn read_from_save_0x006fd0b0_an_action_without_a_struct_is_left() {
        let mut a = shown_action();
        a.read_from_save(2, 3, 4, Some(false));
        assert_eq!((a.get_plot_action_state(1), a.get_plot_action_count(1)), (1, 2));
        assert!(a.updated.contains(&1));
    }

    /// 0x006FD0F0: the saved state is stored as it is, 0 included.
    #[test]
    fn read_from_save_0x006fd0b0_stores_the_saved_state() {
        let mut a = shown_action();
        a.read_from_save(1, 2, 2, None);
        assert_eq!(a.get_plot_action_state(1), 2);
        a.read_from_save(1, 0, 2, None);
        assert_eq!(a.get_plot_action_state(1), 0);
    }

    /// 0x006FD0F0 stores the state with none of SetPlotActionState's work (0x006FD150): a state 1 read over 0 flags nothing
    /// Updated, and 0 read over a shown action leaves its slot as it was.
    #[test]
    fn read_from_save_0x006fd0b0_does_none_of_set_plot_action_states_work() {
        let mut a = actions();
        a.set_set(1);
        a.read_from_save(1, 1, 0, None);
        assert!(!a.updated.contains(&1), "no Updated from the state");
        assert_eq!(a.shown, [0; PLOT_ACTION_SLOTS], "no slot taken");
        let mut b = shown_action();
        b.read_from_save(1, 0, 2, None);
        assert_eq!(b.shown[0], 1, "the slot is not emptied");
    }

    /// 0x006FD10C: the saved count is stored as it is.
    #[test]
    fn read_from_save_0x006fd0b0_stores_the_saved_count() {
        let mut a = shown_action();
        a.read_from_save(1, 1, 7, None);
        assert_eq!(a.get_plot_action_count(1), 7);
        a.read_from_save(1, 1, 0, None);
        assert_eq!(a.get_plot_action_count(1), 0);
    }

    /// 0x006FD10E to 0x006FD144: a saved Updated byte sets the flag to it, 0 clearing it; with no field the flag stays.
    #[test]
    fn read_from_save_0x006fd0b0_updated_is_set_only_where_saved() {
        let mut a = shown_action();
        a.read_from_save(1, 1, 2, None);
        assert!(a.updated.contains(&1), "no field: the flag stays");
        a.read_from_save(1, 1, 2, Some(false));
        assert!(!a.updated.contains(&1), "a saved 0 clears it");
        a.read_from_save(1, 1, 2, Some(true));
        assert!(a.updated.contains(&1), "a saved non-zero sets it");
    }
}
