//! The plot actions control: the actions offered on screen, by set and state.

use crate::scripting::commands::Functions;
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
            cooldowns: HashMap::new(),
        }
    }
}

/// plotactiondefines' number in the data tables (`LoadArmyInfosFromGda` 0x006FDA30: `PUSH 0x8e` at 0x006FDA69).
pub const PLOT_ACTION_DEFINES: i32 = 0x8E;

/// An action's count (`Health`, ArmyInfo +0x7C) as `ArmyInfo::ArmyInfo` (0x006FCBD0) makes it, before a script sets one:
/// -1, which the bar's movie shows as no counter.
pub const ARMY_INFO_DEFAULT_COUNT: i32 = -1;

/// The number of slots the set's list is padded to (ForScript_SetPlotActionSet 0x006FDB40: `5 - size` empty entries).
pub const PLOT_ACTION_SLOTS: usize = 5;

impl PlotActions {
    /// The engine's action list from the rows of plotactiondefines, `(ID, ActionSet)` in the merged table's row order
    /// (`ArmyControl::LoadArmyInfosFromGda` 0x006FDA30, ID 15874): an `ArmyInfo` only for a row whose ID and ActionSet are
    /// both non-zero, so an action with no set is never on the bar.
    pub fn load_table(&mut self, rows: impl IntoIterator<Item = (i32, i32)>) {
        self.table = rows.into_iter().filter(|&(id, set)| id != 0 && set != 0).collect();
    }

    /// `ArmyControl::LoadArmyInfosFromGda` (0x006FDA30): plotactiondefines ([`PLOT_ACTION_DEFINES`], `FindTable(0x8E)` at
    /// 0x006FDA6E) walked by row index (0x006FDA94-0x006FDB22), each row's ID and ActionSet read (slot +0x48 at 0x006FDAA6
    /// and 0x006FDABC). A row both cells of which are read and non-zero is an action, in row order ([`Self::load_table`]);
    /// any other is passed by. With no table the list stays empty. Each action starts as `ArmyInfo::ArmyInfo` (0x006FCBD0)
    /// makes it: state 0, count [`ARMY_INFO_DEFAULT_COUNT`], not Updated, no cooldown.
    pub fn load_army_infos_from_gda(&mut self, data: &dyn crate::world::game::Data) {
        let rows = (0..data.m2da_rows(PLOT_ACTION_DEFINES, "").unwrap_or(0)).filter_map(|i| {
            let id = data.m2da_row_id(PLOT_ACTION_DEFINES, i, "")?;
            Some((id, data.m2da_int(PLOT_ACTION_DEFINES, "ActionSet", id, "")?))
        });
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

    /// `ForScript_GetPlotActionCount` (0x006FD080): the action's count, [`ARMY_INFO_DEFAULT_COUNT`] where none was set
    /// (the constructor's), 0 for an id the list lacks.
    pub fn get_plot_action_count(&self, id: i32) -> i32 {
        self.find_army_info_by_id(id)
            .map_or(0, |_| self.counts.get(&id).copied().unwrap_or(ARMY_INFO_DEFAULT_COUNT))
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

    /// The actions as `ArmyControl::WriteToSave` (0x006FCAE0) writes them to the list 0x41CB: every action of the list, in
    /// its order (the loop over +0x58 from 0x006FCB2F), each as `ArmyInfo::WriteToSave` (0x006FC680) lays it down,
    /// `[id, state, count, updated]` (0x41CC to 0x41CF): an action no script has touched too, with the constructor's state
    /// 0, count [`ARMY_INFO_DEFAULT_COUNT`] and no Updated (`ArmyInfo::ArmyInfo` 0x006FCBD0).
    pub fn saved_army_infos(&self) -> Vec<[i32; 4]> {
        self.table
            .iter()
            .map(|&(id, _)| {
                [
                    id,
                    self.states.get(&id).copied().unwrap_or(0),
                    self.counts.get(&id).copied().unwrap_or(ARMY_INFO_DEFAULT_COUNT),
                    i32::from(self.updated.contains(&id)),
                ]
            })
            .collect()
    }

    /// `ArmyControl::ReadFromSave` (0x006FDCF0): the control as the save's struct gives it, over the action list
    /// [`Self::load_army_infos_from_gda`] made. Each saved action `[id, state, count, updated]` (the list 0x41CB, its id
    /// 0x41CC) is read into the action of that id ([`Self::read_from_save`], CALL 0x006FDD94) where the list has one
    /// ([`Self::find_army_info_by_id`], 0x006FCA50 through its thunk at 0x006FDD84, null skipped at 0x006FDD8B); one the list lacks is passed by. Then
    /// Enabled is the saved byte (0x41C9, `SETNZ` at 0x006FDDC0 into +0x94 at 0x006FDDD6), and SetPlotActionSet is
    /// called with the saved set (0x41CA, CALL 0x006FDDE7, [`Self::set_set`]), which builds the shown list from the
    /// states just read. Both words were written as 16 bits (`SetUInt16` in `WriteToSave` 0x006FCAE0) and are read as a
    /// byte (`GetUInt8`, the set's `movzx eax, al` at 0x006FDDE1): a set above 255 comes back as its low byte, which no
    /// shipped set is.
    pub fn army_control_read_from_save(&mut self, actions: &[[i32; 4]], enabled: bool, set: i32) {
        for &[id, state, count, updated] in actions {
            if self.find_army_info_by_id(id).is_some() {
                self.read_from_save(id, state, count, Some(updated != 0));
            }
        }
        self.enabled = enabled;
        self.set_set(i32::from(set as u8));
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
    /// The plot actions' list loaded from plotactiondefines ([`PlotActions::load_army_infos_from_gda`]) the first time it is
    /// needed.
    pub(crate) fn plot_action_table(&mut self) {
        if self.game.world.plots().actions.table.is_empty()
            && let Some(d) = self.game.tables
        {
            self.game.world.plots_mut().actions.load_army_infos_from_gda(d);
        }
    }
}

/// The event type a click on a plot action sends (`HandleMessage_UsePlotActionMessage` 0x006FC480 sets +0x20 to 0x44).
pub const USE_PLOT_ACTION: i32 = 0x44;

/// The event a click on plot action `id` sends (`ArmyControl::HandleMessage_UsePlotActionMessage` 0x006FC480): made by the
/// controlled creature (its object id, the attribute at creature+4, set at 0x006FC535), int 0 the action's id, the target
/// (+0x28) left invalid from the constructor. The caller delivers it at once to the creature's area (creature+0x254).
pub fn use_plot_action_event(controlled: u32, id: i32) -> crate::scripting::events::EventData {
    let mut e = crate::scripting::events::EventData::new(USE_PLOT_ACTION);
    e.creator = controlled;
    e.data.set_ints(vec![id]);
    e
}

/// `ArmyControl::HandleMessage_UsePlotActionMessage` 0x006FC480: a click on the bar's slot `slot`. With a controlled
/// creature (`GetControlledCreature`, 0x006FC4B5) and a slot of the shown list (ArmyControl +0x68; a slot past its end
/// reads the null default, 0x006FC4DD, which the null test at 0x006FC4ED sends nothing for), the receiver it is
/// delivered to at once (the creature's area, creature+0x254, 0x006FC4F7) and the event ([`use_plot_action_event`]).
/// An empty slot of the five is not null: `SetPlotActionSet` (0x006FDB40) pads the list with the default action
/// (`ArmyInfo(0, 0)`), and `SetPlotActionState` (0x006FD150) writes it back on a removal, so a click on one sends the
/// event with the action id 0.
pub fn handle_message_use_plot_action_message(
    world: &crate::world::World,
    slot: usize,
) -> Option<(u32, crate::scripting::events::EventData)> {
    let controlled = crate::game::party::selection::controlled(world.party_state());
    let area = world.place(controlled)?.area;
    let id = world.plots().actions.shown.get(slot).copied()?;
    Some((area, use_plot_action_event(controlled, id)))
}

impl Functions<'_> {
    /// `CCModule::Update` (0x005FE800) as the mode's update reaches it: `GameMode::Update` (0x00694640) calls it only where
    /// there is a module (0x006946AC) and the mode's slot 20 answers true (0x006946B9; [`crate::gui::GameMode::updates_module`]), so
    /// not in a load, a full-screen screen or the party picker. It updates the module's current area (`CCArea::Update`
    /// 0x0068AF30, which the app runs: the cutoff it hands the scene is camera/cutoff.rs's, `RoomsSeen` and the rooms' fade are
    /// world/rooms.rs's, and its layout update is the engine's own streaming of the area's chunks, which Bevy's assets replace) and then the army's cooldowns.
    pub fn update_module(&mut self, dt: f32) {
        if self.game.world.module() == crate::scripting::value::OBJECT_INVALID
            || !self.game.world.game_mode_controller().mode().updates_module()
        {
            return;
        }
        self.update_army_cooldowns(dt);
    }

    /// `ArmyControl::UpdateCooldowns` (0x006FC7B0, from `CCModule::Update` 0x005FE82E each frame): with the game not paused (the
    /// client app's byte +0xD8: the pause, `CClientExoApp::SetPaused` 0x005D6740 writes it at 0x005D6769) and a controlled creature, each action in
    /// the shown list (ArmyControl +0x68, the list `SetPlotActionSet` 0x006FDB40 builds, read at 0x006FC7F2; not the whole
    /// table at +0x58, so an action not shown keeps its time) with time left (0 < it, 0x006FC850)
    /// loses `dt` (never below 0) and its percent is what is left of the whole; one that reaches 0 sends its event, at once
    /// (`AIMaster::DeliverNow(caller, target, 10, event)`), made by the controlled creature (+0x24, 0x006FC97C), int 0 the
    /// action's id (its +0x5C, `SetInteger(0, ..)` 0x006FC9D7) and the script, where it has one, the event's own script
    /// (+0x2C, 0x006FC9EC: where the wstring's length +0xE0 is not 0), run in place of the target's. The cooldown stays at 0
    /// afterwards, so the event is sent once.
    pub fn update_army_cooldowns(&mut self, dt: f32) {
        if self.game.world.paused() {
            return;
        }
        let controlled = crate::game::party::selection::controlled(self.game.world.party_state());
        if self.game.world.get(controlled).is_none() {
            return;
        }
        // The list is read again at each step (0x006FCA1B): a script the event runs may change it.
        let mut i = 0;
        while let Some(&id) = self.game.world.plots().actions.shown.get(i) {
            i += 1;
            let Some(c) = self.game.world.plots_mut().actions.cooldowns.get_mut(&id) else {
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
            let mut e = crate::scripting::events::EventData::new(c.event);
            e.creator = controlled;
            e.data.set_ints(vec![id]);
            let script = c.script.clone();
            let target = c.target;
            // `AIMaster::DeliverNow(+0xC4, +0xC8, 10, event)` (0x006FCA11): processed before it returns, not queued.
            self.run_event_script_with(target, e, Some(&script));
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

    /// Actions 1 to 4 of set 1 and 5, 6 of set 2, with the states given (stored as a load stores them, no slot touched).
    fn with_states(states: &[(i32, i32)]) -> PlotActions {
        let mut a = PlotActions::default();
        a.load_table([(1, 1), (5, 2), (2, 1), (3, 1), (6, 2), (4, 1)]);
        for &(id, state) in states {
            a.read_from_save(id, state, 0, None);
        }
        a
    }

    /// 0x006FDB59: the set given is the current one, 0 too.
    #[test]
    fn set_plot_action_set_0x006fdb40_stores_the_set() {
        let mut a = with_states(&[]);
        a.set_set(7);
        assert_eq!(a.set, 7);
        a.set_set(0);
        assert_eq!(a.set, 0);
    }

    /// 0x006FDB73-0x006FDB7E: set 0 empties the list and leaves NewActionSet as it was.
    #[test]
    fn set_plot_action_set_0x006fdb40_set_0_empties_the_list() {
        let mut a = with_states(&[(1, 1)]);
        a.set_set(1);
        assert!(!a.shown.is_empty());
        a.set_set(0);
        assert!(a.shown.is_empty());
        assert!(a.new_set, "left at 1");
        a.new_set = false;
        a.set_set(0);
        assert!(!a.new_set, "left at 0");
    }

    /// 0x006FDB91-0x006FDB93: any other set makes NewActionSet 1, a set with no actions too.
    #[test]
    fn set_plot_action_set_0x006fdb40_another_set_is_new() {
        let mut a = with_states(&[]);
        a.set_set(9);
        assert!(a.new_set);
    }

    /// 0x006FDBA9: the old list is cleared first; a slot shown before that does not qualify now is gone.
    #[test]
    fn set_plot_action_set_0x006fdb40_clears_the_old_list() {
        let mut a = with_states(&[(1, 1), (5, 1)]);
        a.set_set(1);
        a.set_state(5, 0);
        a.set_state(6, 1);
        assert_eq!(a.shown, [1, 6, 0, 0, 0], "set 2's action taken into an empty slot");
        a.set_set(1);
        assert_eq!(a.shown, [1, 0, 0, 0, 0]);
    }

    /// 0x006FDBF3 and 0x006FDC18: an action of the set whose state is not 0 is listed, any state.
    #[test]
    fn set_plot_action_set_0x006fdb40_lists_the_sets_actions_with_a_state() {
        let mut a = with_states(&[(1, 1), (2, 2), (3, -1)]);
        a.set_set(1);
        assert_eq!(a.shown, [1, 2, 3, 0, 0]);
    }

    /// Left out: another set's action whatever its state, and the set's own with state 0.
    #[test]
    fn set_plot_action_set_0x006fdb40_leaves_out_other_sets_and_state_0() {
        let mut a = with_states(&[(1, 0), (2, 1), (5, 1), (6, 3)]);
        a.set_set(1);
        assert_eq!(a.shown, [2, 0, 0, 0, 0]);
        a.set_set(2);
        assert_eq!(a.shown, [5, 6, 0, 0, 0]);
    }

    /// 0x006FDBB0-0x006FDC53: in the action table's order, not by id or by state.
    #[test]
    fn set_plot_action_set_0x006fdb40_keeps_the_tables_order() {
        let mut a = PlotActions::default();
        a.load_table([(4, 1), (2, 1), (3, 1)]);
        for id in [3, 2, 4] {
            a.read_from_save(id, 1, 0, None);
        }
        a.set_set(1);
        assert_eq!(a.shown, [4, 2, 3, 0, 0]);
    }

    /// 0x006FDC70-0x006FDCD0: a short list is padded with empty slots to five, an empty one too.
    #[test]
    fn set_plot_action_set_0x006fdb40_pads_to_five() {
        let mut a = with_states(&[(1, 1)]);
        a.set_set(1);
        assert_eq!(a.shown.len(), PLOT_ACTION_SLOTS);
        assert_eq!(a.shown, [1, 0, 0, 0, 0]);
        a.set_set(3);
        assert_eq!(a.shown, [0; PLOT_ACTION_SLOTS]);
    }

    /// 0x006FDC6B-0x006FDC6E: five or more are neither padded nor cut.
    #[test]
    fn set_plot_action_set_0x006fdb40_five_or_more_are_kept_whole() {
        let mut a = PlotActions::default();
        a.load_table((1..=7).map(|id| (id, 1)));
        for id in 1..=7 {
            a.read_from_save(id, 1, 0, None);
        }
        a.set_set(1);
        assert_eq!(a.shown, [1, 2, 3, 4, 5, 6, 7]);
        let mut b = PlotActions::default();
        b.load_table((1..=5).map(|id| (id, 1)));
        for id in 1..=5 {
            b.read_from_save(id, 1, 0, None);
        }
        b.set_set(1);
        assert_eq!(b.shown, [1, 2, 3, 4, 5]);
    }

    /// The script command (`SETPLOTACTIONSET` 0x006658E0) loads the table first, so a set chosen before any other
    /// plot-action command lists the table's actions.
    #[test]
    fn set_plot_action_set_0x006fdb40_the_script_command_lists_the_loaded_table() {
        use crate::scripting::machine::{Op, Script};
        use crate::scripting::value::Value::Int as I;
        let (mut w, _, _) = army();
        w.plots_mut().actions = PlotActions::default();
        w.plots_mut().actions.read_from_save(4, 1, 0, None);
        let defines = Defines(vec![(Some(4), Some(2)), (Some(8), Some(2))]);
        let ops = vec![
            Op::Const(I(2)),
            Op::Action {
                command: crate::scripting::commands::names::SET_PLOT_ACTION_SET,
                args: 1,
            },
            Op::Retn,
        ];
        let script = std::sync::Arc::new(Script::assemble("set", ops));
        let mut machine = crate::scripting::machine::Machine::default();
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&defines);
        machine.run(&script, &mut f).unwrap();
        assert_eq!(w.plots().actions.shown, [4, 0, 0, 0, 0]);
        assert!(w.plots().actions.new_set);
    }

    /// `SETPLOTACTIONSET` (0x006658E0): one integer popped (0x006658EB) and nothing pushed (0x0066591B), the stack below kept;
    /// a non-integer on top fails the call (0xFFFFFD81 at 0x006658F4) and the set is left as it was.
    #[test]
    fn set_plot_action_set_0x006658e0_pops_one_int_and_pushes_nothing() {
        use crate::scripting::machine::{Op, Script};
        use crate::scripting::value::Value::Int as I;
        let run = |w: &mut crate::world::World, top: crate::scripting::value::Value| {
            let ops = vec![
                Op::Const(I(9)),
                Op::Const(top),
                Op::Action {
                    command: crate::scripting::commands::names::SET_PLOT_ACTION_SET,
                    args: 1,
                },
                Op::Retn,
            ];
            let script = std::sync::Arc::new(Script::assemble("set", ops));
            let mut machine = crate::scripting::machine::Machine::default();
            let defines = Defines(vec![(Some(4), Some(2))]);
            let mut f = crate::scripting::delivery::functions(w);
            f.game.tables = Some(&defines);
            let ok = machine.run(&script, &mut f).is_ok();
            (ok, machine.stack().to_vec())
        };
        let (mut w, _, _) = army();
        w.plots_mut().actions = PlotActions::default();
        let (ok, stack) = run(&mut w, I(2));
        assert!(ok);
        assert_eq!(stack, [I(9)]);
        assert_eq!(w.plots().actions.set, 2);
        let (ok, _) = run(&mut w, crate::scripting::value::Value::Float(3.0));
        assert!(!ok);
        assert_eq!(w.plots().actions.set, 2);
    }

    /// `SETPLOTACTIONSENABLED` (0x00665930) run over `w` with 9 under `top`: whether the call succeeded and the stack after.
    fn run_set_plot_actions_enabled(
        w: &mut crate::world::World,
        top: crate::scripting::value::Value,
    ) -> (bool, Vec<crate::scripting::value::Value>) {
        use crate::scripting::machine::{Op, Script};
        let ops = vec![
            Op::Const(crate::scripting::value::Value::Int(9)),
            Op::Const(top),
            Op::Action {
                command: crate::scripting::commands::names::SET_PLOT_ACTIONS_ENABLED,
                args: 1,
            },
            Op::Retn,
        ];
        let script = std::sync::Arc::new(Script::assemble("enabled", ops));
        let mut machine = crate::scripting::machine::Machine::default();
        let mut f = crate::scripting::delivery::functions(w);
        let ok = machine.run(&script, &mut f).is_ok();
        (ok, machine.stack().to_vec())
    }

    /// 0x00665966 `SETNZ DL`, stored as the byte at 0x006FC462: any non-zero int is Enabled.
    #[test]
    fn set_plot_actions_enabled_0x00665930_any_non_zero_enables() {
        for v in [1, -1, 7] {
            let (mut w, _, _) = army();
            w.plots_mut().actions.enabled = false;
            let (ok, _) = run_set_plot_actions_enabled(&mut w, crate::scripting::value::Value::Int(v));
            assert!(ok);
            assert!(w.plots().actions.enabled, "{v}");
        }
    }

    /// 0 disables the control; a later non-zero call enables it again.
    #[test]
    fn set_plot_actions_enabled_0x00665930_zero_disables_and_back() {
        let (mut w, _, _) = army();
        assert!(w.plots().actions.enabled, "on until a script says otherwise");
        run_set_plot_actions_enabled(&mut w, crate::scripting::value::Value::Int(0));
        assert!(!w.plots().actions.enabled);
        run_set_plot_actions_enabled(&mut w, crate::scripting::value::Value::Int(1));
        assert!(w.plots().actions.enabled);
    }

    /// One integer popped (0x0066593B) and nothing pushed (`RET 0x8` at 0x00665972 with 0): the value below is kept.
    #[test]
    fn set_plot_actions_enabled_0x00665930_pops_one_int_and_pushes_nothing() {
        let (mut w, _, _) = army();
        let (ok, stack) = run_set_plot_actions_enabled(&mut w, crate::scripting::value::Value::Int(0));
        assert!(ok);
        assert_eq!(stack, [crate::scripting::value::Value::Int(9)]);
    }

    /// A non-integer on top fails the call (0xFFFFFD81 at 0x00665944) before anything is stored.
    #[test]
    fn set_plot_actions_enabled_0x00665930_non_int_fails_and_keeps_enabled() {
        let (mut w, _, _) = army();
        let (ok, _) = run_set_plot_actions_enabled(&mut w, crate::scripting::value::Value::Float(0.0));
        assert!(!ok);
        assert!(w.plots().actions.enabled);
    }

    /// ForScript_SetPlotActionsEnabled (0x006FC450) writes the one byte: the set, the list, states, counts, NewActionSet
    /// and the action table are as they were, disabled or not.
    #[test]
    fn set_plot_actions_enabled_0x00665930_touches_only_enabled() {
        let (mut w, _, _) = army();
        w.plots_mut().actions.set_plot_action_count(1, 3);
        let before = w.plots().actions.clone();
        run_set_plot_actions_enabled(&mut w, crate::scripting::value::Value::Int(0));
        let a = &w.plots().actions;
        assert_eq!(a.set, before.set);
        assert_eq!(a.shown, before.shown);
        assert_eq!(a.states, before.states);
        assert_eq!(a.counts, before.counts);
        assert_eq!(a.new_set, before.new_set);
        assert_eq!(a.table, before.table);
    }

    /// The attribute's notification (slot +0x24 at 0x006FC46B): the next reader sees the flag just set, so the army bar's
    /// `ArmyControl.Enabled`, of a view made from the control after the call, answers 0 and then 1.
    #[test]
    fn set_plot_actions_enabled_0x006fc450_its_readers_see_the_flag_at_once() {
        use crate::gui::panels::army::{ArmyView, get};
        let enabled = |w: &crate::world::World| {
            let view = ArmyView {
                enabled: w.plots().actions.enabled,
                ..ArmyView::default()
            };
            get(Some(&view), "ArmyControl.Enabled").flatten()
        };
        let (mut w, _, _) = army();
        run_set_plot_actions_enabled(&mut w, crate::scripting::value::Value::Int(0));
        assert_eq!(enabled(&w).as_deref(), Some("0"));
        run_set_plot_actions_enabled(&mut w, crate::scripting::value::Value::Int(2));
        assert_eq!(enabled(&w).as_deref(), Some("1"));
    }

    /// `SETPLOTACTIONSTATE` (0x00665980) run over `w` with `pushed` on the stack, the last pushed on top: whether the call
    /// succeeded and the stack after.
    fn run_set_plot_action_state(
        w: &mut crate::world::World,
        pushed: &[crate::scripting::value::Value],
    ) -> (bool, Vec<crate::scripting::value::Value>) {
        use crate::scripting::machine::{Op, Script};
        let mut ops: Vec<Op> = pushed.iter().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: crate::scripting::commands::names::SET_PLOT_ACTION_STATE,
            args: 2,
        });
        ops.push(Op::Retn);
        let script = std::sync::Arc::new(Script::assemble("state", ops));
        let mut machine = crate::scripting::machine::Machine::default();
        let mut f = crate::scripting::delivery::functions(w);
        let ok = machine.run(&script, &mut f).is_ok();
        (ok, machine.stack().to_vec())
    }

    /// The first int popped (0x0066598E) is the action, the second (0x006659AC) its state, handed on as (id, state)
    /// (0x006659D1-0x006659D3): the state is the action's after.
    #[test]
    fn set_plot_action_state_0x00665980_pops_the_id_then_the_state() {
        use crate::scripting::value::Value::Int as I;
        let (mut w, _, _) = army();
        let (ok, _) = run_set_plot_action_state(&mut w, &[I(7), I(2)]);
        assert!(ok);
        assert_eq!(w.plots().actions.get_plot_action_state(2), 7);
        assert_eq!(w.plots().actions.get_plot_action_state(7), 0);
    }

    /// An id the list lacks is stored nowhere (`FindArmyInfoById` null in 0x006FD150).
    #[test]
    fn set_plot_action_state_0x00665980_an_unknown_action_is_left_alone() {
        use crate::scripting::value::Value::Int as I;
        let (mut w, _, _) = army();
        let before = w.plots().actions.clone();
        let (ok, _) = run_set_plot_action_state(&mut w, &[I(1), I(9)]);
        assert!(ok);
        assert_eq!(w.plots().actions.get_plot_action_state(9), 0);
        assert_eq!(w.plots().actions.states, before.states);
        assert_eq!(w.plots().actions.shown, before.shown);
    }

    /// Nothing pushed (`XOR EAX, EAX` at 0x006659D8): only the two ints are taken, the value below kept.
    #[test]
    fn set_plot_action_state_0x00665980_pushes_nothing() {
        use crate::scripting::value::Value::Int as I;
        let (mut w, _, _) = army();
        let (ok, stack) = run_set_plot_action_state(&mut w, &[I(9), I(1), I(2)]);
        assert!(ok);
        assert_eq!(stack, [I(9)]);
    }

    /// A non-int first (on top) fails the call (0xFFFFFD81 at 0x00665997) and sets nothing.
    #[test]
    fn set_plot_action_state_0x00665980_a_non_int_id_fails() {
        use crate::scripting::value::Value::Int as I;
        let (mut w, _, _) = army();
        let (ok, _) = run_set_plot_action_state(&mut w, &[I(1), crate::scripting::value::Value::Float(2.0)]);
        assert!(!ok);
        assert_eq!(w.plots().actions.get_plot_action_state(2), 0);
    }

    /// A non-int state fails the call (the `JZ` at 0x006659B3) and the action's state is left.
    #[test]
    fn set_plot_action_state_0x00665980_a_non_int_state_fails() {
        use crate::scripting::value::Value::Int as I;
        let (mut w, _, _) = army();
        let (ok, _) = run_set_plot_action_state(&mut w, &[crate::scripting::value::Value::Float(1.0), I(2)]);
        assert!(!ok);
        assert_eq!(w.plots().actions.get_plot_action_state(2), 0);
        assert_eq!(w.plots().actions.shown, [1, 0, 0, 0, 0]);
    }

    /// Through ForScript_SetPlotActionState (0x006FD150): 0 to 1 takes the first empty slot and flags Updated; back to 0
    /// empties the slot.
    #[test]
    fn set_plot_action_state_0x00665980_raises_and_hides_on_the_shown_list() {
        use crate::scripting::value::Value::Int as I;
        let (mut w, _, _) = army();
        run_set_plot_action_state(&mut w, &[I(1), I(2)]);
        assert_eq!(w.plots().actions.shown, [1, 2, 0, 0, 0]);
        assert!(w.plots().actions.updated.contains(&2));
        run_set_plot_action_state(&mut w, &[I(0), I(2)]);
        assert_eq!(w.plots().actions.shown, [1, 0, 0, 0, 0]);
    }

    /// `SETPLOTACTIONCOUNT` (0x00665A50) run over `w` with `pushed` on the stack, the last pushed on top: whether the call
    /// succeeded and the stack after.
    fn run_set_plot_action_count(
        w: &mut crate::world::World,
        pushed: &[crate::scripting::value::Value],
    ) -> (bool, Vec<crate::scripting::value::Value>) {
        use crate::scripting::machine::{Op, Script};
        let mut ops: Vec<Op> = pushed.iter().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: crate::scripting::commands::names::SET_PLOT_ACTION_COUNT,
            args: 2,
        });
        ops.push(Op::Retn);
        let script = std::sync::Arc::new(Script::assemble("count", ops));
        let mut machine = crate::scripting::machine::Machine::default();
        let mut f = crate::scripting::delivery::functions(w);
        let ok = machine.run(&script, &mut f).is_ok();
        (ok, machine.stack().to_vec())
    }

    /// The first int popped (0x00665A5E) is the action, the second (0x00665A7C) its count, handed on as (id, count)
    /// (0x00665AA1-0x00665AA3): the count is the action's after, 0 and negatives too.
    #[test]
    fn set_plot_action_count_0x00665a50_pops_the_id_then_the_count() {
        use crate::scripting::value::Value::Int as I;
        for count in [4, 0, -2] {
            let (mut w, _, _) = army();
            let (ok, _) = run_set_plot_action_count(&mut w, &[I(count), I(2)]);
            assert!(ok);
            assert_eq!(w.plots().actions.get_plot_action_count(2), count, "{count}");
        }
        let (mut w, _, _) = army();
        run_set_plot_action_count(&mut w, &[I(1), I(2)]);
        assert_eq!(
            w.plots().actions.get_plot_action_count(1),
            ARMY_INFO_DEFAULT_COUNT,
            "not the id 1"
        );
    }

    /// An id the list lacks stores nothing (`FindArmyInfoById` null in 0x006FD050): its count still answers 0.
    #[test]
    fn set_plot_action_count_0x00665a50_an_unknown_action_is_left_alone() {
        use crate::scripting::value::Value::Int as I;
        let (mut w, _, _) = army();
        let (ok, _) = run_set_plot_action_count(&mut w, &[I(5), I(9)]);
        assert!(ok);
        assert!(!w.plots().actions.counts.contains_key(&9));
        assert_eq!(w.plots().actions.get_plot_action_count(9), 0);
    }

    /// Nothing pushed (`XOR EAX, EAX` at 0x00665AA8): only the two ints are taken, the value below kept.
    #[test]
    fn set_plot_action_count_0x00665a50_pushes_nothing() {
        use crate::scripting::value::Value::Int as I;
        let (mut w, _, _) = army();
        let (ok, stack) = run_set_plot_action_count(&mut w, &[I(9), I(3), I(2)]);
        assert!(ok);
        assert_eq!(stack, [I(9)]);
    }

    /// A non-int id (on top) fails the call (0xFFFFFD81 at 0x00665A67) and stores no count.
    #[test]
    fn set_plot_action_count_0x00665a50_a_non_int_id_fails() {
        use crate::scripting::value::Value::Int as I;
        let (mut w, _, _) = army();
        let (ok, _) = run_set_plot_action_count(&mut w, &[I(3), crate::scripting::value::Value::Float(2.0)]);
        assert!(!ok);
        assert_eq!(w.plots().actions.get_plot_action_count(2), ARMY_INFO_DEFAULT_COUNT);
    }

    /// A non-int count fails the call (the `JZ` at 0x00665A83) and the action's count is left.
    #[test]
    fn set_plot_action_count_0x00665a50_a_non_int_count_fails() {
        use crate::scripting::value::Value::Int as I;
        let (mut w, _, _) = army();
        let (ok, _) = run_set_plot_action_count(&mut w, &[crate::scripting::value::Value::Float(3.0), I(2)]);
        assert!(!ok);
        assert_eq!(w.plots().actions.get_plot_action_count(2), ARMY_INFO_DEFAULT_COUNT);
    }

    /// 0x006FD050 writes the count alone: the states, Updated, the shown list and the set are as they were.
    #[test]
    fn set_plot_action_count_0x00665a50_touches_only_the_count() {
        use crate::scripting::value::Value::Int as I;
        let (mut w, _, _) = army();
        let before = w.plots().actions.clone();
        run_set_plot_action_count(&mut w, &[I(6), I(1)]);
        let a = &w.plots().actions;
        assert_eq!(a.get_plot_action_count(1), 6);
        assert_eq!(a.states, before.states);
        assert_eq!(a.updated, before.updated);
        assert_eq!(a.shown, before.shown);
        assert_eq!(a.set, before.set);
    }

    /// 0x006FD06D: an action of the list takes the count as given, any int (no test between the lookup and the store),
    /// and GetPlotActionCount answers it in place of the constructor's -1.
    #[test]
    fn set_plot_action_count_0x006fd050_stores_any_count_as_given() {
        for count in [3, 0, -1, -7, i32::MAX, i32::MIN] {
            let (mut w, _, _) = army();
            assert_eq!(w.plots().actions.get_plot_action_count(2), ARMY_INFO_DEFAULT_COUNT);
            w.plots_mut().actions.set_plot_action_count(2, count);
            assert_eq!(w.plots().actions.get_plot_action_count(2), count, "{count}");
        }
    }

    /// 0x006FD05C: `FindArmyInfoById` null jumps to the return, nothing stored; the id still answers 0.
    #[test]
    fn set_plot_action_count_0x006fd050_an_id_the_list_lacks_stores_nothing() {
        let (mut w, _, _) = army();
        let before = w.plots().actions.counts.clone();
        w.plots_mut().actions.set_plot_action_count(9, 4);
        w.plots_mut().actions.set_plot_action_count(0, 4);
        assert_eq!(w.plots().actions.counts, before);
        assert_eq!(w.plots().actions.get_plot_action_count(9), 0);
        assert_eq!(w.plots().actions.get_plot_action_count(0), 0);
    }

    /// Only the found action's +0x7C is written: the other actions' counts, the states, Updated, the shown list, the
    /// set and the cooldowns are as they were.
    #[test]
    fn set_plot_action_count_0x006fd050_writes_only_that_actions_count() {
        let (mut w, _, _) = army();
        w.plots_mut().actions.set_plot_action_count(3, 8);
        let before = w.plots().actions.clone();
        w.plots_mut().actions.set_plot_action_count(1, 5);
        let a = &w.plots().actions;
        assert_eq!(a.get_plot_action_count(1), 5);
        assert_eq!(a.get_plot_action_count(3), 8);
        assert_eq!(a.get_plot_action_count(2), ARMY_INFO_DEFAULT_COUNT);
        assert_eq!(a.states, before.states);
        assert_eq!(a.updated, before.updated);
        assert_eq!(a.shown, before.shown);
        assert_eq!(a.set, before.set);
        assert_eq!(a.new_set, before.new_set);
        assert_eq!(a.cooldowns, before.cooldowns);
    }

    /// Each call overwrites the count: the last one set is read back.
    #[test]
    fn set_plot_action_count_0x006fd050_the_last_count_set_wins() {
        let (mut w, _, _) = army();
        w.plots_mut().actions.set_plot_action_count(1, 4);
        w.plots_mut().actions.set_plot_action_count(1, -1);
        w.plots_mut().actions.set_plot_action_count(1, 2);
        assert_eq!(w.plots().actions.get_plot_action_count(1), 2);
    }

    /// The count follows the action whatever its state: one of state 0, off the shown list, is found by
    /// `FindArmyInfoById` (0x006FCA50 reads the id alone) and takes the count.
    #[test]
    fn set_plot_action_count_0x006fd050_an_action_of_state_0_takes_it() {
        let (mut w, _, _) = army();
        assert_eq!(w.plots().actions.get_plot_action_state(2), 0);
        w.plots_mut().actions.set_plot_action_count(2, 6);
        assert_eq!(w.plots().actions.get_plot_action_count(2), 6);
    }

    /// 0x006FD094: an action of the list answers its +0x7C as stored, any int.
    #[test]
    fn get_plot_action_count_0x006fd080_answers_the_stored_count() {
        for count in [4, 0, -5, i32::MAX, i32::MIN] {
            let (mut w, _, _) = army();
            w.plots_mut().actions.set_plot_action_count(1, count);
            assert_eq!(w.plots().actions.get_plot_action_count(1), count, "{count}");
        }
    }

    /// An action of the list no script gave a count answers the constructor's (0x006FCBD0) +0x7C.
    #[test]
    fn get_plot_action_count_0x006fd080_an_unset_action_answers_the_default() {
        let (w, _, _) = army();
        for id in [1, 2, 3] {
            assert_eq!(
                w.plots().actions.get_plot_action_count(id),
                ARMY_INFO_DEFAULT_COUNT,
                "{id}"
            );
        }
    }

    /// 0x006FD08F: `FindArmyInfoById` null returns the 0 of 0x006FD086, not the default -1, a count kept for the id or not.
    #[test]
    fn get_plot_action_count_0x006fd080_an_id_the_list_lacks_answers_0() {
        let (mut w, _, _) = army();
        assert_eq!(w.plots().actions.get_plot_action_count(9), 0);
        assert_eq!(w.plots().actions.get_plot_action_count(0), 0);
        w.plots_mut().actions.counts.insert(9, 4);
        assert_eq!(w.plots().actions.get_plot_action_count(9), 0);
    }

    /// A count a save gave (`ArmyInfo::ReadFromSave` 0x006FD0B0 into +0x7C) is answered.
    #[test]
    fn get_plot_action_count_0x006fd080_answers_a_saved_count() {
        let (mut w, _, _) = army();
        w.plots_mut()
            .actions
            .army_control_read_from_save(&[[2, 1, 7, 0]], true, 1);
        assert_eq!(w.plots().actions.get_plot_action_count(2), 7);
    }

    /// The read changes nothing.
    #[test]
    fn get_plot_action_count_0x006fd080_only_reads() {
        let (mut w, _, _) = army();
        w.plots_mut().actions.set_plot_action_count(1, 3);
        let before = w.plots().actions.clone();
        for id in [1, 2, 9] {
            w.plots().actions.get_plot_action_count(id);
        }
        let a = &w.plots().actions;
        assert_eq!(a.counts, before.counts);
        assert_eq!(a.states, before.states);
        assert_eq!(a.updated, before.updated);
        assert_eq!(a.shown, before.shown);
        assert_eq!(a.set, before.set);
    }

    /// `GETPLOTACTIONCOUNT` (0x00665AB0) run over `w` with `pushed` on the stack, the last pushed on top, and `data` the
    /// host's tables: whether the call succeeded and the stack after.
    fn run_get_plot_action_count(
        w: &mut crate::world::World,
        pushed: &[crate::scripting::value::Value],
        data: Option<&Defines>,
    ) -> (bool, Vec<crate::scripting::value::Value>) {
        use crate::scripting::machine::{Op, Script};
        let mut ops: Vec<Op> = pushed.iter().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: crate::scripting::commands::names::GET_PLOT_ACTION_COUNT,
            args: 1,
        });
        ops.push(Op::Retn);
        let script = std::sync::Arc::new(Script::assemble("get_count", ops));
        let mut machine = crate::scripting::machine::Machine::default();
        let mut f = crate::scripting::delivery::functions(w);
        if let Some(d) = data {
            f.game.tables = Some(d);
        }
        let ok = machine.run(&script, &mut f).is_ok();
        (ok, machine.stack().to_vec())
    }

    /// One int popped (0x00665ABF), the action's count pushed (0x00665AFA) over the value below: what SetPlotActionCount
    /// stored, 0 and negatives too.
    #[test]
    fn get_plot_action_count_0x00665ab0_pushes_the_stored_count() {
        use crate::scripting::value::Value::Int as I;
        for count in [5, 0, -3] {
            let (mut w, _, _) = army();
            w.plots_mut().actions.set_plot_action_count(2, count);
            let (ok, stack) = run_get_plot_action_count(&mut w, &[I(9), I(2)], None);
            assert!(ok);
            assert_eq!(stack, [I(9), I(count)], "{count}");
        }
    }

    /// An action of the list no script gave a count answers the constructor's (0x006FCBD0), -1.
    #[test]
    fn get_plot_action_count_0x00665ab0_an_unset_action_answers_the_default() {
        use crate::scripting::value::Value::Int as I;
        let (mut w, _, _) = army();
        let (ok, stack) = run_get_plot_action_count(&mut w, &[I(2)], None);
        assert!(ok);
        assert_eq!(stack, [I(ARMY_INFO_DEFAULT_COUNT)]);
    }

    /// An id the list lacks answers 0 (`FindArmyInfoById` 0x006FCA50 null in 0x006FD080), a count stored for it or not.
    #[test]
    fn get_plot_action_count_0x00665ab0_an_unknown_action_answers_0() {
        use crate::scripting::value::Value::Int as I;
        let (mut w, _, _) = army();
        w.plots_mut().actions.counts.insert(9, 4);
        let (ok, stack) = run_get_plot_action_count(&mut w, &[I(9)], None);
        assert!(ok);
        assert_eq!(stack, [I(0)]);
    }

    /// A non-int fails the call (0xFFFFFD81 at 0x00665AC8) and no count is pushed.
    #[test]
    fn get_plot_action_count_0x00665ab0_a_non_int_fails_and_pushes_nothing() {
        use crate::scripting::value::Value::Int as I;
        let (mut w, _, _) = army();
        w.plots_mut().actions.set_plot_action_count(1, 6);
        let (ok, stack) = run_get_plot_action_count(&mut w, &[I(9), crate::scripting::value::Value::Float(1.0)], None);
        assert!(!ok);
        assert!(!stack.contains(&I(6)));
        assert!(!stack.contains(&I(ARMY_INFO_DEFAULT_COUNT)));
    }

    /// The action list is plotactiondefines' ([`PLOT_ACTION_DEFINES`]): as the first plot-action command a script runs,
    /// an action that table defines is found and its count answered.
    #[test]
    fn get_plot_action_count_0x00665ab0_reads_the_loaded_table() {
        use crate::scripting::value::Value::Int as I;
        let (mut w, _, _) = army();
        w.plots_mut().actions = PlotActions::default();
        w.plots_mut().actions.read_from_save(4, 1, 8, None);
        let defines = Defines(vec![(Some(4), Some(2))]);
        let (ok, stack) = run_get_plot_action_count(&mut w, &[I(4)], Some(&defines));
        assert!(ok);
        assert_eq!(stack, [I(8)]);
    }

    /// `GETPLOTACTIONSTATE` (0x006659E0) run over `w` with `pushed` on the stack, the last pushed on top, and `data` the
    /// host's tables: whether the call succeeded and the stack after.
    fn run_get_plot_action_state(
        w: &mut crate::world::World,
        pushed: &[crate::scripting::value::Value],
        data: Option<&Defines>,
    ) -> (bool, Vec<crate::scripting::value::Value>) {
        use crate::scripting::machine::{Op, Script};
        let mut ops: Vec<Op> = pushed.iter().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: crate::scripting::commands::names::GET_PLOT_ACTION_STATE,
            args: 1,
        });
        ops.push(Op::Retn);
        let script = std::sync::Arc::new(Script::assemble("get", ops));
        let mut machine = crate::scripting::machine::Machine::default();
        let mut f = crate::scripting::delivery::functions(w);
        if let Some(d) = data {
            f.game.tables = Some(d);
        }
        let ok = machine.run(&script, &mut f).is_ok();
        (ok, machine.stack().to_vec())
    }

    /// One int popped (0x006659EF), the action's state pushed (0x00665A2A) over the value below: what SetPlotActionState
    /// stored, 0 and negatives too.
    #[test]
    fn get_plot_action_state_0x006659e0_pushes_the_stored_state() {
        use crate::scripting::value::Value::Int as I;
        for state in [1, 7, -3, 0] {
            let (mut w, _, _) = army();
            w.plots_mut().actions.set_state(2, state);
            let (ok, stack) = run_get_plot_action_state(&mut w, &[I(9), I(2)], None);
            assert!(ok);
            assert_eq!(stack, [I(9), I(state)], "{state}");
        }
    }

    /// An action of the list no script set answers the constructor's state, 0.
    #[test]
    fn get_plot_action_state_0x006659e0_an_unset_action_answers_0() {
        use crate::scripting::value::Value::Int as I;
        let (mut w, _, _) = army();
        let (ok, stack) = run_get_plot_action_state(&mut w, &[I(2)], None);
        assert!(ok);
        assert_eq!(stack, [I(0)]);
    }

    /// An id the list lacks answers 0 (`FindArmyInfoById` 0x006FCA50 null in 0x006FD020), a state stored for it or not.
    #[test]
    fn get_plot_action_state_0x006659e0_an_unknown_action_answers_0() {
        use crate::scripting::value::Value::Int as I;
        let (mut w, _, _) = army();
        w.plots_mut().actions.states.insert(9, 4);
        let (ok, stack) = run_get_plot_action_state(&mut w, &[I(9)], None);
        assert!(ok);
        assert_eq!(stack, [I(0)]);
    }

    /// `ForScript_GetPlotActionState` (0x006FD020): an action of the list answers its state as last stored (+0x6C read at
    /// 0x006FD034), the one SetPlotActionState set, every action by its own.
    #[test]
    fn for_script_get_plot_action_state_0x006fd020_answers_the_stored_state() {
        let mut a = PlotActions::default();
        a.load_table([(4, 1), (5, 1)]);
        a.set_state(4, 2);
        a.set_state(5, 7);
        a.set_state(4, 3);
        assert_eq!(a.get_plot_action_state(4), 3);
        assert_eq!(a.get_plot_action_state(5), 7);
        a.read_from_save(5, -6, 0, None);
        assert_eq!(a.get_plot_action_state(5), -6);
    }

    /// An action of the list never given a state answers `ArmyInfo::ArmyInfo`'s (0x006FCBD0), 0.
    #[test]
    fn for_script_get_plot_action_state_0x006fd020_an_unset_action_answers_0() {
        let mut a = PlotActions::default();
        a.load_table([(4, 1)]);
        assert_eq!(a.get_plot_action_state(4), 0);
    }

    /// An id `FindArmyInfoById` (0x006FCA50) does not find answers 0 (ESI zeroed at 0x006FD026, returned at 0x006FD03D),
    /// a state stored for it all the same; an action with no ActionSet is not in the list (`load_table`).
    #[test]
    fn for_script_get_plot_action_state_0x006fd020_an_id_not_in_the_list_answers_0() {
        let mut a = PlotActions::default();
        a.load_table([(4, 1), (6, 0)]);
        a.states.insert(9, 5);
        a.states.insert(6, 5);
        assert_eq!(a.get_plot_action_state(9), 0);
        assert_eq!(a.get_plot_action_state(6), 0);
        let empty = PlotActions {
            states: [(4, 2)].into_iter().collect(),
            ..PlotActions::default()
        };
        assert_eq!(empty.get_plot_action_state(4), 0);
    }

    /// A non-int fails the call (0xFFFFFD81 at 0x006659F8) and nothing is pushed.
    #[test]
    fn get_plot_action_state_0x006659e0_a_non_int_fails_and_pushes_nothing() {
        use crate::scripting::value::Value::Int as I;
        let (mut w, _, _) = army();
        let (ok, stack) = run_get_plot_action_state(&mut w, &[I(9), crate::scripting::value::Value::Float(1.0)], None);
        assert!(!ok);
        assert!(!stack.contains(&I(1)));
        assert!(stack.len() <= 2);
    }

    /// The action list is plotactiondefines' ([`PLOT_ACTION_DEFINES`]): as the first plot-action command a script runs,
    /// an action that table defines is found and its state answered.
    #[test]
    fn get_plot_action_state_0x006659e0_reads_the_loaded_table() {
        use crate::scripting::value::Value::Int as I;
        let (mut w, _, _) = army();
        w.plots_mut().actions = PlotActions::default();
        w.plots_mut().actions.read_from_save(4, 3, 0, None);
        let defines = Defines(vec![(Some(4), Some(2))]);
        let (ok, stack) = run_get_plot_action_state(&mut w, &[I(4)], Some(&defines));
        assert!(ok);
        assert_eq!(stack, [I(3)]);
    }

    /// A plotactiondefines of its own: each row's ID and ActionSet cell, `None` for a cell whose getter (the table's slot
    /// +0x48, 0x006FDAA6 and 0x006FDABC) answers false.
    struct Defines(Vec<(Option<i32>, Option<i32>)>);

    impl crate::world::game::Data for Defines {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            if table != PLOT_ACTION_DEFINES || column != "ActionSet" {
                return None;
            }
            self.0.iter().find(|r| r.0 == Some(row))?.1
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
            (table == PLOT_ACTION_DEFINES).then_some(self.0.len() as i32)
        }
        fn m2da_row_id(&self, table: i32, index: i32, _: &str) -> Option<i32> {
            (table == PLOT_ACTION_DEFINES).then_some(())?;
            self.0.get(usize::try_from(index).ok()?)?.0
        }
    }

    fn loaded(rows: Vec<(Option<i32>, Option<i32>)>) -> PlotActions {
        let mut a = PlotActions::default();
        a.load_army_infos_from_gda(&Defines(rows));
        a
    }

    /// 0x006FDA69: `FindTable(0x8E)`: the actions come from table 0x8E's rows alone; another table's rows make none.
    #[test]
    fn load_army_infos_from_gda_0x006fda30_reads_plotactiondefines() {
        assert_eq!(PLOT_ACTION_DEFINES, 0x8E);
        struct Other;
        impl crate::world::game::Data for Other {
            fn m2da_int(&self, table: i32, _: &str, _: i32, _: &str) -> Option<i32> {
                (table != PLOT_ACTION_DEFINES).then_some(1)
            }
            fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
                None
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                None
            }
            fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
                (table != PLOT_ACTION_DEFINES).then_some(3)
            }
            fn m2da_row_id(&self, table: i32, index: i32, _: &str) -> Option<i32> {
                (table != PLOT_ACTION_DEFINES).then_some(index + 1)
            }
        }
        let mut a = PlotActions::default();
        a.load_army_infos_from_gda(&Other);
        assert!(a.table.is_empty());
        assert_eq!(loaded(vec![(Some(4), Some(2))]).table, [(4, 2)]);
    }

    /// 0x006FDABE-0x006FDAF9: a row with both cells read and non-zero is an action of that id and set.
    #[test]
    fn load_army_infos_from_gda_0x006fda30_a_full_row_is_an_action() {
        let a = loaded(vec![(Some(9), Some(2))]);
        assert_eq!(a.table, [(9, 2)]);
        assert_eq!(a.find_army_info_by_id(9), Some(0));
    }

    /// 0x006FDAC7: an ID of 0 is passed by.
    #[test]
    fn load_army_infos_from_gda_0x006fda30_an_id_of_0_is_passed_by() {
        let a = loaded(vec![(Some(0), Some(1)), (Some(3), Some(1))]);
        assert_eq!(a.table, [(3, 1)]);
    }

    /// 0x006FDACE: an ActionSet of 0 is passed by, so the action is never on the bar.
    #[test]
    fn load_army_infos_from_gda_0x006fda30_an_action_set_of_0_is_passed_by() {
        let mut a = loaded(vec![(Some(2), Some(0)), (Some(3), Some(1))]);
        assert_eq!(a.table, [(3, 1)]);
        a.set_state(2, 1);
        assert_eq!(a.get_plot_action_state(2), 0, "not an action");
    }

    /// 0x006FDABE-0x006FDAC0 (`AND BL, AL; JZ`): a row where either getter answers false is passed by.
    #[test]
    fn load_army_infos_from_gda_0x006fda30_a_cell_missing_is_passed_by() {
        let a = loaded(vec![(None, Some(1)), (Some(5), None), (Some(6), Some(1))]);
        assert_eq!(a.table, [(6, 1)]);
    }

    /// 0x006FDB16-0x006FDB22: the actions in the table's row order, not by id.
    #[test]
    fn load_army_infos_from_gda_0x006fda30_keeps_the_row_order() {
        let a = loaded(vec![(Some(12), Some(2)), (Some(1), Some(1)), (Some(7), Some(2))]);
        assert_eq!(a.table, [(12, 2), (1, 1), (7, 2)]);
    }

    /// 0x006FDA77 and 0x006FDA8E: no table, or one with no rows, makes no action.
    #[test]
    fn load_army_infos_from_gda_0x006fda30_no_table_makes_nothing() {
        const MISSING: crate::test_support::Tables = crate::test_support::Tables {
            ..crate::test_support::Tables::NONE
        };
        let mut a = PlotActions::default();
        a.load_army_infos_from_gda(&MISSING);
        assert!(a.table.is_empty());
        assert!(loaded(Vec::new()).table.is_empty());
    }

    /// `ArmyInfo::ArmyInfo` (0x006FCBD0): an action starts at state 0, count -1, not Updated, with no cooldown.
    #[test]
    fn load_army_infos_from_gda_0x006fda30_an_action_starts_as_the_constructor_makes_it() {
        let a = loaded(vec![(Some(1), Some(1))]);
        assert_eq!(a.get_plot_action_state(1), 0);
        assert_eq!(a.get_plot_action_count(1), ARMY_INFO_DEFAULT_COUNT);
        assert_eq!(ARMY_INFO_DEFAULT_COUNT, -1);
        assert!(!a.updated.contains(&1));
        assert!(!a.cooldowns.contains_key(&1));
        assert_eq!(a.get_plot_action_count(2), 0, "an id the list lacks answers 0");
    }

    /// A script's first plot-action command loads the table from the host's data (`Functions::plot_action_table`), so
    /// GetPlotActionCount of an action no script touched answers the constructor's -1.
    #[test]
    fn load_army_infos_from_gda_0x006fda30_the_scripts_see_the_loaded_list() {
        use crate::scripting::machine::{Op, Script};
        use crate::scripting::value::Value::{Int as I, Object as O, String as S};
        let (mut w, _, target) = army();
        w.plots_mut().actions = PlotActions::default();
        let defines = Defines(vec![(Some(4), Some(1))]);
        // SetLocalInt(target, "count", GetPlotActionCount(4)).
        let ops = vec![
            Op::Const(I(4)),
            Op::Action {
                command: crate::scripting::commands::names::GET_PLOT_ACTION_COUNT,
                args: 1,
            },
            Op::Const(S("count".into())),
            Op::Const(O(target)),
            Op::Action {
                command: crate::scripting::commands::names::SET_LOCAL_INT,
                args: 3,
            },
            Op::Retn,
        ];
        let script = std::sync::Arc::new(Script::assemble("count", ops));
        let mut machine = crate::scripting::machine::Machine::default();
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&defines);
        machine.run(&script, &mut f).unwrap();
        assert_eq!(local(&w, target, "count"), ARMY_INFO_DEFAULT_COUNT);
        assert_eq!(w.plots().actions.table, [(4, 1)]);
    }

    /// Actions 1 and 2 of set 1 and 3 of set 2, set 1 shown with none of them on: five empty slots.
    fn three() -> PlotActions {
        let mut a = PlotActions::default();
        a.load_table([(1, 1), (2, 1), (3, 2)]);
        a.set_set(1);
        a
    }

    /// 0x006FD16A: an id the list lacks stores nothing and takes no slot.
    #[test]
    fn set_plot_action_state_0x006fd150_an_unknown_action_is_left_alone() {
        let mut a = three();
        a.set_state(9, 1);
        assert!(a.states.is_empty());
        assert_eq!(a.get_plot_action_state(9), 0);
        assert!(!a.updated.contains(&9));
        assert_eq!(a.shown, [0; PLOT_ACTION_SLOTS]);
    }

    /// 0x006FD18A: the state is stored as given.
    #[test]
    fn set_plot_action_state_0x006fd150_stores_the_state() {
        let mut a = three();
        for state in [1, 7, -3, 0, 2] {
            a.set_state(1, state);
            assert_eq!(a.get_plot_action_state(1), state);
        }
    }

    /// 0x006FD195-0x006FD1B8: from 0 or 2 to 1 the action is flagged Updated.
    #[test]
    fn set_plot_action_state_0x006fd150_raised_to_1_from_0_or_2_is_updated() {
        let mut a = three();
        a.set_state(1, 1);
        assert!(a.updated.contains(&1), "from 0");
        a.set_state(2, 2);
        assert!(!a.updated.contains(&2));
        a.set_state(2, 1);
        assert!(a.updated.contains(&2), "from 2");
    }

    /// No other change flags it: 1 to 1, 3 to 1, 0 to 2 or 3.
    #[test]
    fn set_plot_action_state_0x006fd150_no_other_change_is_updated() {
        let mut a = three();
        a.set_state(1, 2);
        a.set_state(2, 3);
        assert!(a.updated.is_empty(), "0 to 2 or 3");
        a.set_state(2, 1);
        assert!(!a.updated.contains(&2), "3 to 1");
        a.set_state(3, 1);
        a.updated.clear();
        a.set_state(3, 1);
        assert!(!a.updated.contains(&3), "1 to 1");
    }

    /// The flag is only ever set here: lowering to 0 leaves it.
    #[test]
    fn set_plot_action_state_0x006fd150_never_clears_updated() {
        let mut a = three();
        a.set_state(1, 1);
        a.set_state(1, 0);
        assert!(a.updated.contains(&1));
    }

    /// 0x006FD2BC-0x006FD2C5: to 0 the action's slot is emptied; the others stay where they are.
    #[test]
    fn set_plot_action_state_0x006fd150_to_0_empties_its_slot_in_place() {
        let mut a = three();
        a.set_state(1, 1);
        a.set_state(2, 1);
        assert_eq!(a.shown, [1, 2, 0, 0, 0]);
        a.set_state(1, 0);
        assert_eq!(a.shown, [0, 2, 0, 0, 0]);
    }

    /// 0x006FD247: to 0 for an action not shown touches no slot.
    #[test]
    fn set_plot_action_state_0x006fd150_to_0_not_shown_changes_no_slot() {
        let mut a = three();
        a.set_state(1, 1);
        a.set_state(2, 0);
        assert_eq!(a.shown, [1, 0, 0, 0, 0]);
    }

    /// 0x006FD2FF-0x006FD32F: from 0 to anything else the action takes the first empty slot, whatever its set; not twice,
    /// and not where no slot is empty.
    #[test]
    fn set_plot_action_state_0x006fd150_raised_from_0_takes_the_first_empty_slot() {
        let mut a = three();
        a.set_state(1, 1);
        a.set_state(2, 1);
        a.set_state(1, 0);
        a.set_state(3, 4);
        assert_eq!(
            a.shown,
            [3, 2, 0, 0, 0],
            "set 2's action in set 1's list, the first empty slot"
        );
        a.set_state(3, 0);
        a.shown = vec![3, 0, 0, 0, 0];
        a.set_state(3, 1);
        assert_eq!(a.shown, [3, 0, 0, 0, 0], "already shown: not again");
        let mut full = PlotActions::default();
        full.load_table((1..=6).map(|id| (id, 1)));
        full.set_set(1);
        for id in 1..=6 {
            full.set_state(id, 1);
        }
        assert_eq!(full.shown, [1, 2, 3, 4, 5], "no empty slot: not taken");
        let mut hidden = three();
        hidden.set_set(0);
        hidden.set_state(1, 1);
        assert!(hidden.shown.is_empty(), "no list: nothing taken");
    }

    /// 0x006FD1C5: a change between two non-zero states takes no slot.
    #[test]
    fn set_plot_action_state_0x006fd150_between_non_zero_states_takes_no_slot() {
        let mut a = PlotActions::default();
        a.load_table([(1, 1)]);
        a.set_state(1, 2);
        a.set_set(1);
        assert_eq!(a.shown, [1, 0, 0, 0, 0]);
        a.shown[0] = 0;
        a.set_state(1, 1);
        assert_eq!(a.shown, [0; PLOT_ACTION_SLOTS], "2 to 1: not put in");
    }

    /// 0x006FCF77: an id the list lacks (`FindArmyInfoById` null) sets nothing.
    #[test]
    fn set_plot_action_cooldown_0x006fcf40_an_unknown_action_sets_nothing() {
        let mut a = actions();
        a.set_plot_action_cooldown(9, 5.0, 7, 0, 0, "");
        assert!(a.cooldowns.is_empty());
    }

    /// 0x006FCF7F-0x006FCF88: a negative time sets nothing and leaves a cooldown under way as it was; 0 is taken.
    #[test]
    fn set_plot_action_cooldown_0x006fcf40_a_negative_time_sets_nothing() {
        let mut a = actions();
        a.set_plot_action_cooldown(1, -1.0, 7, 0, 0, "");
        assert!(a.cooldowns.is_empty());
        a.set_plot_action_cooldown(1, 5.0, 7, 1, 2, "s");
        let before = a.cooldowns[&1].clone();
        a.set_plot_action_cooldown(1, -0.5, 8, 3, 4, "t");
        assert_eq!(a.cooldowns[&1], before);
        a.set_plot_action_cooldown(2, 0.0, 7, 0, 0, "");
        assert_eq!(a.cooldowns[&2].total, 0.0, "0 is taken");
    }

    /// 0x006FCF90-0x006FCFBA: the time is the total and the time left, and the percent left is 1.
    #[test]
    fn set_plot_action_cooldown_0x006fcf40_starts_full() {
        let mut a = actions();
        a.set_plot_action_cooldown(1, 5.0, 7, 0, 0, "");
        let c = &a.cooldowns[&1];
        assert_eq!(c.total, 5.0);
        assert_eq!(c.remaining, 5.0);
        assert_eq!(c.percent, 1.0);
    }

    /// 0x006FCFC8-0x006FCFE5: the event type, caller, target and script are kept as given.
    #[test]
    fn set_plot_action_cooldown_0x006fcf40_keeps_the_event_caller_target_and_script() {
        let mut a = actions();
        a.set_plot_action_cooldown(1, 5.0, 1001, 11, 12, "named");
        let c = &a.cooldowns[&1];
        assert_eq!(
            (c.event, c.caller, c.target, c.script.as_str()),
            (1001, 11, 12, "named")
        );
    }

    /// A second call overwrites the whole cooldown, one still running too.
    #[test]
    fn set_plot_action_cooldown_0x006fcf40_a_second_call_starts_it_again() {
        let (mut w, _, target) = army();
        w.plots_mut()
            .actions
            .set_plot_action_cooldown(1, 4.0, 7, 1, target, "a");
        crate::scripting::delivery::functions(&mut w).update_army_cooldowns(1.0);
        assert_eq!(w.plots().actions.cooldowns[&1].remaining, 3.0);
        w.plots_mut()
            .actions
            .set_plot_action_cooldown(1, 10.0, 8, 2, target + 1, "");
        assert_eq!(
            w.plots().actions.cooldowns[&1],
            Cooldown {
                total: 10.0,
                remaining: 10.0,
                percent: 1.0,
                event: 8,
                caller: 2,
                target: target + 1,
                script: String::new(),
            }
        );
    }

    /// `FindArmyInfoById` (0x006FCA50) keeps the last match: with a repeated id in the table the call still takes it.
    #[test]
    fn set_plot_action_cooldown_0x006fcf40_takes_a_repeated_id() {
        let mut a = PlotActions::default();
        a.load_table([(1, 1), (2, 1), (1, 2)]);
        assert_eq!(a.find_army_info_by_id(1), Some(2));
        a.set_plot_action_cooldown(1, 5.0, 7, 0, 0, "");
        assert_eq!(a.cooldowns[&1].remaining, 5.0);
    }

    /// `ScriptCommand::SETPLOTACTIONCOOLDOWN` (0x00665B20) passes the command's caller (its +8) as the cooldown's +0xC4 and
    /// the popped object as its target (+0xC8).
    #[test]
    fn set_plot_action_cooldown_0x006fcf40_the_caller_is_the_scripts() {
        use crate::scripting::machine::{Op, Script};
        use crate::scripting::value::Value::{Float as F, Int as I, Object as O, String as S};
        let (mut w, hero, target) = army();
        let ops = vec![
            Op::Const(S("named".into())),
            Op::Const(O(target)),
            Op::Const(I(1001)),
            Op::Const(F(5.0)),
            Op::Const(I(1)),
            Op::Action {
                command: crate::scripting::commands::names::SET_PLOT_ACTION_COOLDOWN,
                args: 5,
            },
            Op::Retn,
        ];
        let script = std::sync::Arc::new(Script::assemble("caller", ops));
        let mut machine = crate::scripting::machine::Machine::default();
        machine.caller = hero;
        let mut f = crate::scripting::delivery::functions(&mut w);
        machine.run(&script, &mut f).unwrap();
        let c = &w.plots().actions.cooldowns[&1];
        assert_eq!((c.caller, c.target, c.event, c.total), (hero, target, 1001, 5.0));
        assert_eq!(c.script, "named");
    }

    /// `ScriptCommand::SETPLOTACTIONCOOLDOWN` (0x00665B20): with five arguments it pops the id, the seconds, the event, the
    /// target and the script (0x00665B5D-0x00665BD7), and pushes nothing (`XOR EAX,EAX` at 0x00665C53).
    #[test]
    fn set_plot_action_cooldown_0x00665b20_pops_five_and_pushes_nothing() {
        use crate::scripting::value::Value::{Float as F, Int as I, Object as O, String as S};
        let (mut w, hero, target) = army();
        let left = crate::test_support::call(
            &mut w,
            hero,
            crate::scripting::commands::names::SET_PLOT_ACTION_COOLDOWN,
            &[I(1), F(5.0), I(7), O(target), S("named".into())],
        );
        assert!(left.is_empty());
        let c = &w.plots().actions.cooldowns[&1];
        assert_eq!(
            (c.total, c.event, c.target, c.script.as_str()),
            (5.0, 7, target, "named")
        );
    }

    /// 0x00665BBD: with four arguments the script is not popped (`CMP argc,5 / JL`); it stays the empty string built at
    /// 0x00665BB8, and the value under the four arguments is left on the stack.
    #[test]
    fn set_plot_action_cooldown_0x00665b20_four_arguments_leave_the_stack_below() {
        use crate::scripting::value::Value::{Float as F, Int as I, Object as O, String as S};
        let (mut w, hero, target) = army();
        let left = crate::test_support::call_counted(
            &mut w,
            hero,
            crate::scripting::commands::names::SET_PLOT_ACTION_COOLDOWN,
            &[I(1), F(5.0), I(7), O(target), S("below".into())],
            4,
        );
        assert_eq!(left, [S("below".into())]);
        let c = &w.plots().actions.cooldowns[&1];
        assert_eq!((c.total, c.event, c.target), (5.0, 7, target));
        assert_eq!(c.script, "");
    }

    /// An empty fifth argument is popped and stored as the empty script, the same as a call of four.
    #[test]
    fn set_plot_action_cooldown_0x00665b20_an_empty_script_is_none() {
        use crate::scripting::value::Value::{Float as F, Int as I, Object as O, String as S};
        let (mut w, hero, target) = army();
        let left = crate::test_support::call(
            &mut w,
            hero,
            crate::scripting::commands::names::SET_PLOT_ACTION_COOLDOWN,
            &[I(2), F(3.0), I(7), O(target), S("".into())],
        );
        assert!(left.is_empty());
        assert_eq!(w.plots().actions.cooldowns[&2].script, "");
    }

    /// Each failed pop jumps to 0x00665BF1 (-639): a value of the wrong type fails the script and sets no cooldown.
    #[test]
    fn set_plot_action_cooldown_0x00665b20_a_wrong_type_fails_and_sets_nothing() {
        use crate::scripting::machine::{Op, Script};
        use crate::scripting::value::Value::{Int as I, Object as O, String as S};
        let (mut w, hero, target) = army();
        // The seconds given as an int: StackPopFloat (0x00665B7B) fails.
        let ops = vec![
            Op::Const(S("named".into())),
            Op::Const(O(target)),
            Op::Const(I(7)),
            Op::Const(I(5)),
            Op::Const(I(1)),
            Op::Action {
                command: crate::scripting::commands::names::SET_PLOT_ACTION_COOLDOWN,
                args: 5,
            },
            Op::Retn,
        ];
        let script = std::sync::Arc::new(Script::assemble("wrong", ops));
        let mut machine = crate::scripting::machine::Machine::default();
        machine.caller = hero;
        let result = machine.run(&script, &mut crate::scripting::delivery::functions(&mut w));
        assert!(result.is_err());
        assert!(w.plots().actions.cooldowns.is_empty());
    }

    /// A world for `ArmyControl::UpdateCooldowns` (0x006FC7B0): a controlled hero, a target with the script "t", and the
    /// actions 1 and 2 of set 1 and 3 of set 2; 1 and 3 have state 1 and set 1 is shown, so the shown list is [1, 0, 0, 0, 0]
    /// (2, state 0, and 3, of set 2, are not on it).
    fn army() -> (crate::world::World, u32, u32) {
        let (mut w, area) = crate::test_support::world();
        let hero = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        let target = crate::test_support::creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        w.script_state_mut(target).unwrap().script = "t".into();
        // What the tests' scripts keep on the target, declared as its template declares its variables.
        crate::test_support::declare_ints(&mut w, target, &["count", "heard", "own", "named"]);
        w.party_state_mut().selection.put(&[hero]);
        w.plots_mut().actions.load_table([(1, 1), (2, 1), (3, 2)]);
        w.plots_mut().actions.set_state(1, 1);
        w.plots_mut().actions.set_state(3, 1);
        w.plots_mut().actions.set_set(1);
        assert_eq!(w.plots().actions.shown, [1, 0, 0, 0, 0]);
        (w, hero, target)
    }

    /// A world for `HandleMessage_UsePlotActionMessage` (0x006FC480): a creature controlled in the area, and the shown
    /// list [3, 0, 7, 0, 0].
    fn clicking() -> (crate::world::World, u32, u32) {
        let (mut w, area) = crate::test_support::world();
        let hero = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        w.party_state_mut().selection.put(&[hero]);
        w.plots_mut().actions.shown = vec![3, 0, 7, 0, 0];
        (w, hero, area)
    }

    /// 0x006FC540: the event's type is 0x44.
    #[test]
    fn use_plot_action_message_0x006fc480_sends_event_0x44() {
        let (w, _, _) = clicking();
        let (_, e) = handle_message_use_plot_action_message(&w, 0).unwrap();
        assert_eq!(e.kind, USE_PLOT_ACTION);
    }

    /// 0x006FC52B-0x006FC535: the creator is the controlled creature's id.
    #[test]
    fn use_plot_action_message_0x006fc480_creator_is_the_controlled_creature() {
        let (w, hero, _) = clicking();
        let (_, e) = handle_message_use_plot_action_message(&w, 2).unwrap();
        assert_eq!(e.creator, hero);
    }

    /// 0x006FC4F2, 0x006FC538: int 0 is the slot's action id, the only int.
    #[test]
    fn use_plot_action_message_0x006fc480_int_0_is_the_slots_action() {
        let (w, _, _) = clicking();
        assert_eq!(
            handle_message_use_plot_action_message(&w, 0).unwrap().1.data.ints(),
            [3]
        );
        assert_eq!(
            handle_message_use_plot_action_message(&w, 2).unwrap().1.data.ints(),
            [7]
        );
    }

    /// The target is the constructor's invalid (0x0069BAC0); this function never sets it.
    #[test]
    fn use_plot_action_message_0x006fc480_target_left_invalid() {
        let (w, _, _) = clicking();
        let (_, e) = handle_message_use_plot_action_message(&w, 0).unwrap();
        assert_eq!(e.target, crate::scripting::value::OBJECT_INVALID);
    }

    /// 0x006FC4F7: the receiver is the controlled creature's area (creature+0x254), not the module or another area.
    #[test]
    fn use_plot_action_message_0x006fc480_goes_to_the_creatures_area() {
        let (mut w, hero, _) = clicking();
        let other = w.add(
            crate::world::state::object::ObjectType::Area,
            "b",
            "b",
            w.module(),
            Vec3::ZERO,
        );
        w.put_in_area(hero, other);
        let (to, _) = handle_message_use_plot_action_message(&w, 0).unwrap();
        assert_eq!(to, other);
    }

    /// When the player clicks an empty slot of the plot action bar, the army control shall immediately send the use
    /// event with the action id 0, as for any slot of the list. [HandleMessage_UsePlotActionMessage 0x006FC480: the test
    /// at 0x006FC4ED is of a null entry; SetPlotActionSet 0x006FDB40 pads the list with the default ArmyInfo(0, 0)]
    #[test]
    fn a_click_on_an_empty_plot_action_slot_sends_the_event_with_action_0() {
        let (w, hero, _) = clicking();
        let (_, e) = handle_message_use_plot_action_message(&w, 1).expect("an event");
        assert_eq!((e.kind, e.creator, e.data.ints()), (USE_PLOT_ACTION, hero, &[0][..]));
    }

    /// 0x006FC4DD and 0x006FC4D1: a slot past the list's end, or a list with nothing in it (set 0), reads the null default.
    #[test]
    fn use_plot_action_message_0x006fc480_slot_past_the_end_sends_nothing() {
        let (mut w, _, _) = clicking();
        assert!(handle_message_use_plot_action_message(&w, 5).is_none());
        w.plots_mut().actions.shown.clear();
        assert!(handle_message_use_plot_action_message(&w, 0).is_none());
    }

    /// 0x006FC4B5: no controlled creature sends nothing, whatever the slot holds.
    #[test]
    fn use_plot_action_message_0x006fc480_no_controlled_creature_sends_nothing() {
        let (mut w, _, _) = clicking();
        w.party_state_mut().selection.put(&[]);
        assert!(handle_message_use_plot_action_message(&w, 0).is_none());
    }

    /// The slot is read from the list `SetPlotActionState` (0x006FD150) keeps: an action turned off leaves the default
    /// action in its slot (0x006FD2BC), so a click there sends the action id 0 and the next slot still sends its own
    /// action (0x006FC4DF).
    #[test]
    fn use_plot_action_message_0x006fc480_reads_the_slots_as_set_plot_action_state_left_them() {
        let (mut w, _, _) = clicking();
        w.plots_mut().actions = three();
        w.plots_mut().actions.set_state(1, 1);
        w.plots_mut().actions.set_state(2, 1);
        w.plots_mut().actions.set_state(1, 0);
        assert_eq!(
            handle_message_use_plot_action_message(&w, 0).unwrap().1.data.ints(),
            [0]
        );
        assert_eq!(
            handle_message_use_plot_action_message(&w, 1).unwrap().1.data.ints(),
            [2]
        );
    }

    /// The events given (`DeliverNow`'s are delivered at once).
    fn queued(w: &crate::world::World) -> Vec<crate::scripting::events::Queued> {
        w.given_events().into_iter().map(|(_, q)| q.clone()).collect()
    }

    /// Scripts by name, each ending in a return.
    #[derive(Default)]
    struct Table(HashMap<String, std::sync::Arc<crate::scripting::machine::Script>>);

    impl Table {
        fn with(mut self, name: &str, mut ops: Vec<crate::scripting::machine::Op>) -> Self {
            ops.push(crate::scripting::machine::Op::Retn);
            self.0.insert(
                name.into(),
                std::sync::Arc::new(crate::scripting::machine::Script::assemble(name, ops)),
            );
            self
        }
    }

    impl crate::scripting::events::Scripts for Table {
        fn load(&mut self, name: &str) -> Option<std::sync::Arc<crate::scripting::machine::Script>> {
            self.0.get(name).cloned()
        }
    }

    /// `SetLocalInt(object, name, value)` (64).
    fn set_int(object: u32, name: &str, value: i32) -> Vec<crate::scripting::machine::Op> {
        use crate::scripting::machine::Op;
        use crate::scripting::value::Value::{Int as I, Object as O, String as S};
        vec![
            Op::Const(I(value)),
            Op::Const(S(name.into())),
            Op::Const(O(object)),
            Op::Action {
                command: crate::scripting::commands::names::SET_LOCAL_INT,
                args: 3,
            },
        ]
    }

    fn local(w: &crate::world::World, o: u32, name: &str) -> i32 {
        w.script_state(o).unwrap().locals.ints.get(name).copied().unwrap_or(0)
    }

    /// 0x006FC7E5/0x006FC7EC: while the game is paused nothing loses time and nothing is sent.
    #[test]
    fn update_cooldowns_0x006fc7b0_does_nothing_while_paused() {
        let (mut w, _, target) = army();
        w.plots_mut().actions.set_plot_action_cooldown(1, 1.0, 7, 0, target, "");
        w.set_paused(true);
        crate::scripting::delivery::functions(&mut w).update_army_cooldowns(2.0);
        assert_eq!(w.plots().actions.cooldowns[&1].remaining, 1.0);
        assert_eq!(w.plots().actions.cooldowns[&1].percent, 1.0);
        assert!(queued(&w).is_empty());
    }

    /// 0x006FC809: with no controlled creature nothing loses time and nothing is sent.
    #[test]
    fn update_cooldowns_0x006fc7b0_does_nothing_with_no_controlled_creature() {
        let (mut w, _, target) = army();
        w.party_state_mut().selection.put(&[]);
        w.plots_mut().actions.set_plot_action_cooldown(1, 1.0, 7, 0, target, "");
        crate::scripting::delivery::functions(&mut w).update_army_cooldowns(2.0);
        assert_eq!(w.plots().actions.cooldowns[&1].remaining, 1.0);
        assert!(queued(&w).is_empty());
    }

    /// 0x006FC7F2: the list walked is the shown one (+0x68), so an action of another set (3) or of state 0 (2) keeps its time.
    #[test]
    fn update_cooldowns_0x006fc7b0_counts_down_only_the_shown_actions() {
        let (mut w, _, target) = army();
        for id in [1, 2, 3] {
            w.plots_mut()
                .actions
                .set_plot_action_cooldown(id, 4.0, 7, 0, target, "");
        }
        crate::scripting::delivery::functions(&mut w).update_army_cooldowns(1.0);
        assert_eq!(w.plots().actions.cooldowns[&1].remaining, 3.0);
        assert_eq!(w.plots().actions.cooldowns[&2].remaining, 4.0, "state 0: not shown");
        assert_eq!(w.plots().actions.cooldowns[&3].remaining, 4.0, "set 2: not shown");
        assert_eq!(w.plots().actions.cooldowns[&3].percent, 1.0);
    }

    /// With set 0 the shown list is empty (SetPlotActionSet 0x006FDB40), so no cooldown runs.
    #[test]
    fn update_cooldowns_0x006fc7b0_runs_nothing_with_no_set_shown() {
        let (mut w, _, target) = army();
        w.plots_mut().actions.set_plot_action_cooldown(1, 4.0, 7, 0, target, "");
        w.plots_mut().actions.set_set(0);
        crate::scripting::delivery::functions(&mut w).update_army_cooldowns(1.0);
        assert_eq!(w.plots().actions.cooldowns[&1].remaining, 4.0);
    }

    /// 0x006FC84E-0x006FC859: an ended cooldown (0 left) is passed by: it keeps 0 and sends no second event.
    #[test]
    fn update_cooldowns_0x006fc7b0_passes_an_ended_cooldown_by() {
        let (mut w, _, target) = army();
        w.plots_mut().actions.set_plot_action_cooldown(1, 1.0, 7, 0, target, "");
        crate::scripting::delivery::functions(&mut w).update_army_cooldowns(1.0);
        assert_eq!(queued(&w).len(), 1);
        crate::scripting::delivery::functions(&mut w).update_army_cooldowns(1.0);
        assert_eq!(w.plots().actions.cooldowns[&1].remaining, 0.0);
        assert_eq!(w.plots().actions.cooldowns[&1].percent, 0.0);
        assert_eq!(queued(&w).len(), 1, "sent once");
    }

    /// 0x006FC87C-0x006FC8D1: the time left loses dt and stops at 0, never below.
    #[test]
    fn update_cooldowns_0x006fc7b0_takes_dt_off_and_stops_at_0() {
        let (mut w, _, target) = army();
        w.plots_mut().actions.set_plot_action_cooldown(1, 4.0, 7, 0, target, "");
        crate::scripting::delivery::functions(&mut w).update_army_cooldowns(1.5);
        assert_eq!(w.plots().actions.cooldowns[&1].remaining, 2.5);
        crate::scripting::delivery::functions(&mut w).update_army_cooldowns(10.0);
        assert_eq!(w.plots().actions.cooldowns[&1].remaining, 0.0);
    }

    /// 0x006FC91B/0x006FC934: the percent is the time left over the time set.
    #[test]
    fn update_cooldowns_0x006fc7b0_percent_is_what_is_left_of_the_whole() {
        let (mut w, _, target) = army();
        w.plots_mut().actions.set_plot_action_cooldown(1, 4.0, 7, 0, target, "");
        crate::scripting::delivery::functions(&mut w).update_army_cooldowns(1.0);
        assert_eq!(w.plots().actions.cooldowns[&1].percent, 0.75);
        crate::scripting::delivery::functions(&mut w).update_army_cooldowns(5.0);
        assert_eq!(w.plots().actions.cooldowns[&1].percent, 0.0);
    }

    /// 0x006FC936-0x006FC941: the event is sent where the new time left is exactly 0, not while any is left.
    #[test]
    fn update_cooldowns_0x006fc7b0_sends_the_event_only_at_0() {
        let (mut w, _, target) = army();
        w.plots_mut().actions.set_plot_action_cooldown(1, 2.0, 7, 0, target, "");
        crate::scripting::delivery::functions(&mut w).update_army_cooldowns(1.0);
        assert!(queued(&w).is_empty(), "time is left");
        crate::scripting::delivery::functions(&mut w).update_army_cooldowns(1.0);
        assert_eq!(queued(&w).len(), 1);
    }

    /// 0x006FC968-0x006FCA11: the event is of the cooldown's type, made by the controlled creature, int 0 the action's id,
    /// no target of its own (the receiver stands in), for the cooldown's target, not the caller.
    #[test]
    fn update_cooldowns_0x006fc7b0_event_is_the_cooldowns_from_the_controlled_creature() {
        let (mut w, hero, target) = army();
        let caller = target + 100;
        w.plots_mut()
            .actions
            .set_plot_action_cooldown(1, 1.0, 1001, caller, target, "");
        crate::scripting::delivery::functions(&mut w).update_army_cooldowns(1.0);
        let pending = w.given_events();
        assert_eq!(pending.len(), 1);
        let (to, q) = &pending[0];
        assert_eq!(*to, target);
        assert_eq!(q.event.kind, 1001);
        assert_eq!(q.event.creator, hero);
        assert_eq!(q.event.data.ints(), [1]);
        assert_eq!(q.event.target, crate::scripting::value::OBJECT_INVALID);
    }

    /// 0x006FC9DC-0x006FC9EF: the cooldown's script is the event's own script (+0x2C), not its string 0; with none, none.
    #[test]
    fn update_cooldowns_0x006fc7b0_the_script_is_the_events_own() {
        let (mut w, _, target) = army();
        w.plots_mut()
            .actions
            .set_plot_action_cooldown(1, 1.0, 7, 0, target, "named");
        crate::scripting::delivery::functions(&mut w).update_army_cooldowns(1.0);
        let q = queued(&w);
        assert_eq!(q[0].script.as_deref(), Some("named"));
        assert!(q[0].event.data.strings().is_empty(), "not string 0");
        let (mut w, _, target) = army();
        w.plots_mut().actions.set_plot_action_cooldown(1, 1.0, 7, 0, target, "");
        crate::scripting::delivery::functions(&mut w).update_army_cooldowns(1.0);
        assert_eq!(queued(&w)[0].script, None);
    }

    /// `AIMaster::DeliverNow` (0x006FCA11): the ended cooldown's event runs inside the call, on the target's own script, and
    /// nothing waits on the queue.
    #[test]
    fn update_cooldowns_0x006fc7b0_delivers_the_ended_cooldown_at_once() {
        let (mut w, _, target) = army();
        w.plots_mut().actions.set_plot_action_cooldown(1, 1.0, 7, 0, target, "");
        let mut scripts = Table::default().with("t", set_int(target, "heard", 1));
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.scripts = Some(&mut scripts);
        f.update_army_cooldowns(1.0);
        assert_eq!(local(f.game.world, target, "heard"), 1, "delivered inside the call");
        assert!(queued(f.game.world).is_empty(), "nothing waits on the queue");
    }

    /// The cooldown's script runs in place of the target's own (`RunEventScript` 0x00698960 takes the event's +0x2C).
    #[test]
    fn update_cooldowns_0x006fc7b0_runs_the_cooldowns_script_in_place_of_the_targets() {
        let (mut w, _, target) = army();
        w.plots_mut()
            .actions
            .set_plot_action_cooldown(1, 1.0, 7, 0, target, "named");
        let mut scripts = Table::default()
            .with("t", set_int(target, "own", 1))
            .with("named", set_int(target, "named", 1));
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.scripts = Some(&mut scripts);
        f.update_army_cooldowns(1.0);
        assert_eq!(local(f.game.world, target, "named"), 1);
        assert_eq!(local(f.game.world, target, "own"), 0);
    }

    /// 0x006FCA1B/0x006FC820: the list's size and entry are read again at each step, after the earlier slot's event has run
    /// (`DeliverNow` 0x006FCA11), so an action that event's script takes off the list (state 0) keeps its time this frame.
    #[test]
    fn update_cooldowns_0x006fc7b0_reads_the_list_again_after_each_event() {
        use crate::scripting::machine::Op;
        use crate::scripting::value::Value::Int as I;
        let (mut w, _, target) = army();
        w.plots_mut().actions.set_state(2, 1);
        assert_eq!(w.plots().actions.shown, [1, 2, 0, 0, 0]);
        w.plots_mut().actions.set_plot_action_cooldown(1, 1.0, 7, 0, target, "");
        w.plots_mut().actions.set_plot_action_cooldown(2, 4.0, 7, 0, target, "");
        // SetPlotActionState(2, 0).
        let hide = vec![
            Op::Const(I(0)),
            Op::Const(I(2)),
            Op::Action {
                command: crate::scripting::commands::names::SET_PLOT_ACTION_STATE,
                args: 2,
            },
        ];
        let mut scripts = Table::default().with("t", hide);
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.scripts = Some(&mut scripts);
        f.update_army_cooldowns(1.0);
        assert_eq!(f.game.world.plots().actions.shown, [1, 0, 0, 0, 0]);
        assert_eq!(f.game.world.plots().actions.cooldowns[&1].remaining, 0.0);
        assert_eq!(
            f.game.world.plots().actions.cooldowns[&2].remaining,
            4.0,
            "off the list before its turn"
        );
    }

    /// An action shown in slot 0 with state 1, count 2 and flagged Updated: what a load reads over.
    fn shown_action() -> PlotActions {
        let mut a = actions();
        a.set_set(1);
        a.set_state(1, 1);
        a.set_plot_action_count(1, 2);
        a
    }

    /// 0x006FDD84-0x006FDD94: a saved action of the list gets its state, count and Updated.
    #[test]
    fn army_control_read_from_save_0x006fdcf0_reads_an_action_of_the_list() {
        let mut a = actions();
        a.army_control_read_from_save(&[[2, 2, 7, 1]], true, 0);
        assert_eq!(a.get_plot_action_state(2), 2);
        assert_eq!(a.get_plot_action_count(2), 7);
        assert!(a.updated.contains(&2));
    }

    /// 0x006FDD8B: a saved action whose id the list lacks is passed by, nothing stored for it.
    #[test]
    fn army_control_read_from_save_0x006fdcf0_skips_an_id_the_list_lacks() {
        let mut a = actions();
        a.army_control_read_from_save(&[[9, 1, 3, 1]], true, 0);
        assert!(!a.states.contains_key(&9));
        assert!(!a.counts.contains_key(&9));
        assert!(!a.updated.contains(&9));
    }

    /// 0x006FDD99-0x006FDD9E: every record is visited; one skipped does not end the loop.
    #[test]
    fn army_control_read_from_save_0x006fdcf0_reads_every_record_past_a_skipped_one() {
        let mut a = actions();
        a.army_control_read_from_save(&[[1, 1, 4, 0], [9, 1, 0, 0], [2, 2, 5, 0]], true, 0);
        assert_eq!(a.get_plot_action_count(1), 4);
        assert_eq!(a.get_plot_action_state(2), 2);
        assert_eq!(a.get_plot_action_count(2), 5);
    }

    /// 0x006FDDC0-0x006FDDD6: Enabled is the saved byte, false over the constructor's true.
    #[test]
    fn army_control_read_from_save_0x006fdcf0_enabled_is_the_saved_byte() {
        let mut a = actions();
        assert!(a.enabled);
        a.army_control_read_from_save(&[], false, 0);
        assert!(!a.enabled);
        a.army_control_read_from_save(&[], true, 0);
        assert!(a.enabled);
    }

    /// 0x006FDDE7: SetPlotActionSet runs after the actions are read, so the list shows the saved set's actions by the
    /// states just read, in table order, padded, NewActionSet raised.
    #[test]
    fn army_control_read_from_save_0x006fdcf0_the_set_shows_the_read_states() {
        let mut a = with_states(&[]);
        a.army_control_read_from_save(&[[3, 1, 0, 0], [1, 2, 0, 0], [2, 0, 0, 0], [5, 1, 0, 0]], true, 1);
        assert_eq!(a.set, 1);
        assert_eq!(a.shown, [1, 3, 0, 0, 0]);
        assert_eq!(a.shown.len(), PLOT_ACTION_SLOTS);
        assert!(a.new_set);
    }

    /// 0x006FDDE7 with a saved 0: the set is 0 and the list empty, whatever was shown before.
    #[test]
    fn army_control_read_from_save_0x006fdcf0_set_0_shows_nothing() {
        let mut a = actions();
        a.set_state(1, 1);
        a.set_set(1);
        assert_eq!(a.shown, [1, 0, 0, 0, 0]);
        a.army_control_read_from_save(&[[1, 1, 0, 0]], true, 0);
        assert_eq!(a.set, 0);
        assert!(a.shown.is_empty());
    }

    /// 0x006FDDE1: the saved set is read as a byte (`GetUInt8`, `movzx eax, al`), so a set above 255 comes back as its low
    /// byte.
    #[test]
    fn army_control_read_from_save_0x006fdcf0_reads_the_set_as_a_byte() {
        let mut a = with_states(&[(1, 1)]);
        a.army_control_read_from_save(&[], true, 0x101);
        assert_eq!(a.set, 1);
        assert_eq!(a.shown, [1, 0, 0, 0, 0]);
    }

    /// When a game is saved, the plot actions control shall write every action of its list in the list's order, one no
    /// script has touched with the constructor's state 0, count -1 and no Updated. [ArmyControl::WriteToSave 0x006FCAE0:
    /// the list 0x41CB sized to +0x58's count, element i its ArmyInfo; ArmyInfo::WriteToSave 0x006FC680; ArmyInfo::ArmyInfo
    /// 0x006FCBD0]
    #[test]
    fn write_to_save_0x006fcae0_writes_every_action_in_the_lists_order() {
        let mut a = PlotActions::default();
        a.load_table([(7, 1), (2, 1), (5, 2)]);
        a.set_state(2, 1);
        a.set_plot_action_count(5, 4);
        assert_eq!(a.saved_army_infos(), [[7, 0, -1, 0], [2, 1, -1, 1], [5, 0, 4, 0]]);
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
