//! The plot script commands' handlers on an object (SetPlotGiver, the plot actions, GetPlotSummary, GetPlotGUID), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;
use crate::world::objects::script_commands::get_plot_summary;
use crate::world::state::object::ObjectType;
use std::sync::Arc;

impl Functions<'_> {
    pub(super) fn set_plot_giver(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetPlotGiver (0x00663E90, the object's slot 98, 0x0074E6A0; DAOLib
        // dev/script_commands/plotman.md): a creature's or placeable's flag (+0x25A, saved as
        // SavegameIsPlotGiver), any non-zero as 1; anything else nothing. The journal's list of
        // plot givers and the overhead icon (PlotGiver, or PlotDestination for one the party
        // counts a destination, with the PlotAssist option on), refreshed when the flag
        // changes, are the host's to draw from the flag.
        let o = m.pop_object()?;
        let giver = m.pop_int()? != 0;
        if let Some(o) = self
            .world
            .get_mut(o)
            .filter(|o| matches!(o.kind, ObjectType::Creature | ObjectType::Placeable))
        {
            o.state.insert("plot_giver", giver.into());
        }
        Ok(())
    }

    // The plot actions control.
    // SetPlotActionState 0x00665980: handler (DAOLib dev/script_commands)
    pub(super) fn set_plot_action_state(&mut self, m: &mut Machine) -> Result<(), String> {
        let id = m.pop_int()?;
        let state = m.pop_int()?;
        self.plot_action_table();
        self.world.plot_actions.set_state(id, state);
        Ok(())
    }

    // GetPlotActionState 0x006659E0 (ForScript_GetPlotActionState 0x006FD020: the action found by `FindArmyInfoById` 0x006FCA50, 0 for none)
    pub(super) fn get_plot_action_state(&mut self, m: &mut Machine) -> Result<(), String> {
        let id = m.pop_int()?;
        self.plot_action_table();
        m.push(Value::Int(self.world.plot_actions.get_plot_action_state(id)));
        Ok(())
    }

    // SetPlotActionCount 0x00665A50 (ForScript_SetPlotActionCount 0x006FD050: only an action in the list)
    pub(super) fn set_plot_action_count(&mut self, m: &mut Machine) -> Result<(), String> {
        let id = m.pop_int()?;
        let count = m.pop_int()?;
        self.plot_action_table();
        self.world.plot_actions.set_plot_action_count(id, count);
        Ok(())
    }

    // GetPlotActionCount 0x00665AB0 (ForScript_GetPlotActionCount 0x006FD080)
    pub(super) fn get_plot_action_count(&mut self, m: &mut Machine) -> Result<(), String> {
        let id = m.pop_int()?;
        self.plot_action_table();
        m.push(Value::Int(self.world.plot_actions.get_plot_action_count(id)));
        Ok(())
    }

    // SetPlotActionSet 0x006658E0: handler (DAOLib dev/script_commands)
    pub(super) fn set_plot_action_set(&mut self, m: &mut Machine) -> Result<(), String> {
        let set = m.pop_int()?;
        self.plot_action_table();
        self.world.plot_actions.set_set(set);
        Ok(())
    }

    // SetPlotActionsEnabled 0x00665930 (ForScript_SetPlotActionsEnabled 0x006FC450: the byte stored, the attribute notified)
    pub(super) fn set_plot_actions_enabled(&mut self, m: &mut Machine) -> Result<(), String> {
        self.world.plot_actions.enabled = m.pop_int()? != 0;
        Ok(())
    }

    // SetPlotActionCooldown (0x00665B20, ForScript 0x006FCF40): the action, the seconds, the event type, the object it goes to
    // and the script, popped only when the call has more than four arguments (`4 < param_3`, 0x00665BBD; the machine
    // puts the empty default under a shorter call: `Functions::call`).
    pub(super) fn set_plot_action_cooldown(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        let id = m.pop_int()?;
        let seconds = m.pop_float()?;
        let event = m.pop_int()?;
        let target = m.pop_object()?;
        // SetPlotActionCooldown 861 (0x00665B20): the script name is popped for more than 4 arguments alone
        // (`CMP argc,5 / JL` at 0x00665BBD), else it stays empty.
        let script = if args >= crate::scripting::commands::PLOT_ACTION_COOLDOWN_SCRIPT_ARGS {
            m.pop_string()?
        } else {
            Arc::from("")
        };
        self.plot_action_table();
        let caller = m.caller;
        self.world
            .plot_actions
            .set_plot_action_cooldown(id, seconds, event, caller, target, &script);
        Ok(())
    }

    // Plots, by their files (plots.rs).
    pub(super) fn get_plot_summary(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetPlotSummary (0x006640B0): the flag's journal text (0x0075F520) cut to what lies between "<summary>"
        // (0x00B08044) and "</summary>" (0x00B0802C); "" when the text is empty or lacks either marker.
        let plot = m.pop_string()?;
        let flag = m.pop_int()?;
        let journal = self.plot(&plot).and_then(|p| p.flag(flag).map(|f| f.journal));
        let text = journal
            .filter(|&j| j != u32::MAX)
            .and_then(|j| self.data.and_then(|d| d.string(j as i32)))
            .unwrap_or_default();
        m.push(Value::String(Arc::from(get_plot_summary(&text)))); // 0x006640B0: the handler, which inlines the cut (the substr at 0x00664256)
        Ok(())
    }

    // GetPlotGUID 0x0065FE60 (ForScript_GetPlotGUID 0x0075CB30: the plot found by its resref, answering the manager's key, its GUID)
    pub(super) fn get_plot_guid(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetPlotGUID: the plot's GUID by its resref; "" for none.
        let plot = m.pop_string()?;
        // ForScript_GetPlotGUID (0x0075CB30, called at 0x0065FF01): a GUID, or a resref in another case, answers ""
        // (the `JNZ` at 0x0065FF08 falling to the "" assigned at 0x0065FF26).
        // It is asked only where the client has a party (`CClientExoApp::GetParty` 0x005D57C0 at 0x0065FEE2, the
        // `JZ` at 0x0065FEE9); with none, the empty string constructed at 0x0065FED2 is pushed.
        // Left: the party's plot manager null (+0x210, the `JZ` at 0x0065FEF3): Paragon's plots are the host's
        // `Data` (`Functions::plot`) and their state the world's, so a party never lacks them. Left too: the
        // error codes, -639 for a failed pop (0x0065FEC4), which is `pop_string`'s `Err` here, and -638 for a
        // failed push (0x0065FF6C), which `Machine::push` cannot give. The wide strings' constructors,
        // assignment and destructors (0x004C0D90, 0x004C4140, 0x004C2AB0, 0x004C0DB0) are the `Arc<str>`'s.
        let guid = crate::game::party::membership::get_party(self.world)
            .and_then(|_| self.for_script_get_plot_guid(&plot))
            .unwrap_or_default();
        m.push(Value::String(Arc::from(guid)));
        Ok(())
    }

    // GetPlotFlagRewardId 0x00660100 (ForScript_GetPlotFlagRewardId 0x0075F710 over FindPlot 0x0075E850)
    pub(super) fn get_plot_flag_reward_id(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetPlotFlagRewardId: the flag's reward (a row of the rewards table); 0 for none.
        let plot = m.pop_string()?;
        let flag = m.pop_int()?;
        let reward = self.plot(&plot).and_then(|p| p.flag(flag).map(|f| f.reward));
        m.push(Value::Int(reward.unwrap_or(0)));
        Ok(())
    }
}

#[cfg(test)]
mod get_plot_guid_tests {
    use crate::scripting::commands::Functions;
    use crate::scripting::commands::names::GET_PLOT_GUID;
    use crate::scripting::machine::{Machine, Op, Script};
    use crate::scripting::value::Value;
    use crate::world::World;
    use crate::world::game::Data;
    use crate::world::plots::{PlotData, find_plot};
    use std::collections::BTreeMap;
    use std::sync::Arc;

    /// The plot's GUID, as its file and the scripts' constants have it.
    const GUID: &str = "0123ABCD";

    /// A plot manager holding the one plot `plt_bears` of [`GUID`], found as `PlotManager::FindPlot` finds one.
    struct Bears;

    impl Data for Bears {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn plot(&self, plot: &str) -> Option<Arc<PlotData>> {
            let mut plots = BTreeMap::new();
            plots.insert(
                GUID.to_owned(),
                Arc::new(PlotData {
                    guid: GUID.into(),
                    resref: "plt_bears".into(),
                    ..Default::default()
                }),
            );
            find_plot(&plots, plot).cloned()
        }
    }

    fn s(t: &str) -> Value {
        Value::String(Arc::from(t))
    }

    /// GetPlotGUID run on `w` with 7 beneath `arg`, [`Bears`] as the plots: whether the run ended without an error, and
    /// the stack it leaves.
    fn get_plot_guid(w: &mut World, arg: Value) -> (bool, Vec<Value>) {
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(Value::Int(7)),
                Op::Const(arg),
                Op::Action {
                    command: GET_PLOT_GUID,
                    args: 1,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        let mut f = Functions::new(w);
        f.data = Some(&Bears);
        let run = machine.run(&script, &mut f).is_ok();
        (run, machine.stack().to_vec())
    }

    /// 0x0065FEAA pops the one string, 0x0065FF44 pushes one string: the 7 beneath stays.
    #[test]
    fn get_plot_guid_0x0065fe60_pops_one_string_and_pushes_one_string() {
        let mut w = World::default();
        assert_eq!(
            get_plot_guid(&mut w, s("plt_bears")),
            (true, vec![Value::Int(7), s(GUID)])
        );
    }

    /// 0x0065FEB1: an argument that is not a string fails the pop (-639), and nothing is pushed.
    #[test]
    fn get_plot_guid_0x0065fe60_fails_without_a_string() {
        let mut w = World::default();
        let (run, stack) = get_plot_guid(&mut w, Value::Int(3));
        assert!(!run);
        assert!(!stack.iter().any(|v| matches!(v, Value::String(_))), "{stack:?}");
    }

    /// ForScript_GetPlotGUID 0x0075CB30 (called at 0x0065FF01): with a party, the plot named by its resref answers its GUID.
    #[test]
    fn get_plot_guid_0x0065fe60_answers_the_guid_of_the_plot_named_by_resref() {
        let mut w = World::default();
        assert!(crate::game::party::membership::get_party(&w).is_some());
        assert_eq!(get_plot_guid(&mut w, s("plt_bears")).1[1], s(GUID));
    }

    /// 0x0065FF08 to 0x0065FF0A: a resref in another case, the plot's GUID, or a name no plot has answers "".
    #[test]
    fn get_plot_guid_0x0065fe60_answers_empty_for_anything_but_the_exact_resref() {
        let mut w = World::default();
        for name in ["PLT_BEARS", GUID, "plt_wolves", ""] {
            assert_eq!(
                get_plot_guid(&mut w, s(name)),
                (true, vec![Value::Int(7), s("")]),
                "{name:?}"
            );
        }
    }

    /// `JZ` at 0x0065FEE9 after CClientExoApp::GetParty (0x005D57C0): with no party the lookup is skipped and the empty
    /// string (0x0065FED2) is pushed, even for the plot's own resref.
    #[test]
    fn get_plot_guid_0x0065fe60_answers_empty_with_no_party() {
        let mut w = World::default();
        let party = w.party();
        w.destroy(party);
        assert_eq!(crate::game::party::membership::get_party(&w), None);
        assert_eq!(
            get_plot_guid(&mut w, s("plt_bears")),
            (true, vec![Value::Int(7), s("")])
        );
    }
}
