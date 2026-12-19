//! The plot script commands' handlers on an object (SetPlotGiver, the plot actions, GetPlotSummary, GetPlotGUID), each
//! a slot of the exe's `CVirtualMachineCommands` table.

use crate::game::party::membership;
use crate::scripting::commands::Functions;
use crate::scripting::commands::machine::helpers::opt_string;
use crate::scripting::commands::names::{
    GET_PLOT_ACTION_STATE, SET_PLOT_ACTION_COUNT, SET_PLOT_ACTION_SET, SET_PLOT_ACTION_STATE,
};
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;
use crate::world::objects::plot_actions::plot_action_table;
use crate::world::objects::script_commands::get_plot_summary;
use crate::world::plots::flags::plot as find_plot;
use std::sync::Arc;

impl Functions<'_> {
    pub(crate) fn set_plot_giver(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetPlotGiver (0x00663E90, the object's slot 98, 0x0074E6A0; DAOLib
        // dev/script_commands/plotman.md): any non-zero as 1, through the object's setter
        // ([`World::set_plot_giver`](crate::world::World::set_plot_giver)). The overhead icon
        // (PlotGiver, or PlotDestination for one the party counts a destination, with the PlotAssist option on) is the
        // host's to draw from the flag.
        let o = m.pop_object()?;
        let giver = m.pop_int()? != 0;
        self.game.world.set_plot_giver(o, giver);
        Ok(())
    }

    // The plot actions control.
    /// The handler of `SET_PLOT_ACTION_STATE | SET_PLOT_ACTION_COUNT | SET_PLOT_ACTION_SET`.
    pub(crate) fn set_plot_action(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        let first = m.pop_int()?;
        let second = (command != SET_PLOT_ACTION_SET).then(|| m.pop_int()).transpose()?;
        plot_action_table(&mut self.game);
        let actions = &mut self.game.world.plots_mut().actions;
        match command {
            SET_PLOT_ACTION_STATE => actions.set_state(first, second.unwrap_or(0)),
            SET_PLOT_ACTION_COUNT => actions.set_plot_action_count(first, second.unwrap_or(0)),
            _ => actions.set_set(first),
        }
        Ok(())
    }

    /// The handler of `GET_PLOT_ACTION_STATE | GET_PLOT_ACTION_COUNT`.
    pub(crate) fn get_plot_action(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        let id = m.pop_int()?;
        plot_action_table(&mut self.game);
        let actions = &self.game.world.plots().actions;
        let v = if command == GET_PLOT_ACTION_STATE {
            actions.get_plot_action_state(id)
        } else {
            actions.get_plot_action_count(id)
        };
        m.push(Value::Int(v));
        Ok(())
    }

    // SetPlotActionsEnabled 0x00665930 (ForScript_SetPlotActionsEnabled 0x006FC450: the byte stored, the attribute
    // notified)
    pub(crate) fn set_plot_actions_enabled(&mut self, m: &mut Machine) -> Result<(), String> {
        self.game.world.plots_mut().actions.enabled = m.pop_int()? != 0;
        Ok(())
    }

    // SetPlotActionCooldown (0x00665B20, ForScript 0x006FCF40): the action, the seconds, the event type, the object it
    // goes to and the script, popped only when the call has more than four arguments (`4 < param_3`, 0x00665BBD; the
    // machine puts the empty default under a shorter call: `Functions::call`).
    pub(crate) fn set_plot_action_cooldown(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        let id = m.pop_int()?;
        let seconds = m.pop_float()?;
        let event = m.pop_int()?;
        let target = m.pop_object()?;
        // SetPlotActionCooldown 861 (0x00665B20): the script name is popped for more than 4 arguments alone
        // (`CMP argc,5 / JL` at 0x00665BBD), else it stays empty.
        let script = opt_string(m, args, crate::scripting::commands::PLOT_ACTION_COOLDOWN_SCRIPT_ARGS)?;
        plot_action_table(&mut self.game);
        let caller = m.caller;
        self.game
            .world
            .plots_mut()
            .actions
            .set_plot_action_cooldown(id, seconds, event, caller, target, &script);
        Ok(())
    }

    // Plots, by their files (plots.rs).
    pub(crate) fn get_plot_summary(&self, m: &mut Machine) -> Result<(), String> {
        // GetPlotSummary (0x006640B0): the flag's journal text (0x0075F520) cut to what lies between "<summary>"
        // (0x00B08044) and "</summary>" (0x00B0802C); "" when there is no party or the text is empty or lacks either
        // marker.
        let plot = m.pop_string()?;
        let flag = m.pop_int()?;
        let journal = self
            .has_party()
            .then(|| find_plot(self.game.world, &plot))
            .flatten()
            .and_then(|p| p.flag(flag).map(|f| f.journal));
        let text = journal
            .filter(|&j| j != u32::MAX)
            .and_then(|j| self.game.tables.string(j as i32))
            .unwrap_or_default();
        // 0x006640B0: the handler, which inlines the cut (the substr at 0x00664256)
        m.push(Value::String(Arc::from(get_plot_summary(&text))));
        Ok(())
    }

    // GetPlotGUID 0x0065FE60 (ForScript_GetPlotGUID 0x0075CB30: the plot found by its resref, answering the manager's
    // key, its GUID)
    pub(crate) fn get_plot_guid(&self, m: &mut Machine) -> Result<(), String> {
        // GetPlotGUID: the plot's GUID by its resref; "" for none.
        let plot = m.pop_string()?;
        // ForScript_GetPlotGUID (0x0075CB30, called at 0x0065FF01): a GUID, or a resref in another case, answers ""
        // (the `JNZ` at 0x0065FF08 falling to the "" assigned at 0x0065FF26).
        // It is asked only where the client has a party (`CClientExoApp::GetParty` 0x005D57C0 at 0x0065FEE2, the
        // `JZ` at 0x0065FEE9); with none, the empty string constructed at 0x0065FED2 is pushed.
        // Left: the party's plot manager null (+0x210, the `JZ` at 0x0065FEF3): the world's plot manager is never
        // missing. Left too: the error codes, -639 for a failed pop (0x0065FEC4), which is `pop_string`'s `Err` here,
        // and -638 for a failed push (0x0065FF6C), which `Machine::push` cannot give.
        let guid = membership::get_party(self.game.world)
            .and_then(|_| self.game.world.plots().manager.guid_by_resref(&plot))
            .unwrap_or_default()
            .to_owned();
        m.push(Value::String(Arc::from(guid)));
        Ok(())
    }

    // GetPlotFlagRewardId 0x00660100 (ForScript_GetPlotFlagRewardId 0x0075F710 over FindPlot 0x0075E850)
    pub(crate) fn get_plot_flag_reward_id(&self, m: &mut Machine) -> Result<(), String> {
        // GetPlotFlagRewardId: the flag's reward (a row of the rewards table); 0 when there is no party or none found.
        let plot = m.pop_string()?;
        let flag = m.pop_int()?;
        let reward = self
            .has_party()
            .then(|| find_plot(self.game.world, &plot))
            .flatten()
            .and_then(|p| p.flag(flag).map(|f| f.reward));
        m.push(Value::Int(reward.unwrap_or(0)));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::scripting::commands::names::{GET_PLOT_FLAG_REWARD_ID, GET_PLOT_SUMMARY};
    use crate::scripting::value::Value::{Int as I, String as S};
    use crate::test_support::{Strings, call_with_data, enter_plots, world};
    use crate::world::plots::plot::{PlotData, PlotFlagData};
    use std::sync::Arc;

    /// `GetPlotSummary` (0x006640B0) and `GetPlotFlagRewardId` (0x00660100) check `party && party->plotManager`,
    /// returning `""` and `0` respectively when there is no party.
    #[test]
    fn get_plot_summary_and_reward_id_require_party() {
        let (mut w, _) = world();
        let hero = w.hero();
        let party = w.party();
        let strings = Strings::default().string(10, "<summary>Quest text</summary>");
        enter_plots(
            &mut w,
            [PlotData {
                guid: "GUID1".into(),
                resref: "plt_test".into(),
                flags: vec![PlotFlagData {
                    id: 1,
                    journal: 10,
                    reward: 42,
                    ..Default::default()
                }],
                ..Default::default()
            }],
        );

        let args = [S(Arc::from("plt_test")), I(1)];
        let (ran, stack) = call_with_data(&mut w, Some(&strings), hero, GET_PLOT_SUMMARY, &args, 2);
        assert!(ran.is_ok());
        assert_eq!(stack, [S(Arc::from("Quest text"))]);
        let (ran, stack) = call_with_data(&mut w, Some(&strings), hero, GET_PLOT_FLAG_REWARD_ID, &args, 2);
        assert!(ran.is_ok());
        assert_eq!(stack, [I(42)]);

        w.destroy(party);
        let (ran, stack) = call_with_data(&mut w, Some(&strings), hero, GET_PLOT_SUMMARY, &args, 2);
        assert!(ran.is_ok());
        assert_eq!(stack, [S(Arc::from(""))]);
        let (ran, stack) = call_with_data(&mut w, Some(&strings), hero, GET_PLOT_FLAG_REWARD_ID, &args, 2);
        assert!(ran.is_ok());
        assert_eq!(stack, [I(0)]);
    }
}
