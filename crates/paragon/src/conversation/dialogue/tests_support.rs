//! What the conversation's tests share.

use bevy::prelude::*;
use daolib_sys::PlotCheck;
use paragon_core::conversation as rules;
use std::collections::HashSet;

/// A scripts double: records each call with the globals a script would read, and answers as told.
#[derive(Default)]
pub(super) struct Mock {
    pub(super) log: Vec<String>,
    pub(super) fails: HashSet<String>,
    pub(super) returns: std::collections::HashMap<String, i32>,
}

impl rules::Scripts for Mock {
    fn run(&mut self, world: &mut paragon_core::world::World, name: &str, owner: u32) -> Result<Option<i32>, String> {
        let g = world.conversation_globals;
        self.log.push(format!(
            "run {name} owner={owner} parameter={} ambient={}",
            g.parameter, g.ambient
        ));
        if self.fails.contains(name) {
            return Err("no such script".into());
        }
        Ok(self.returns.get(name).copied())
    }

    fn plot_flag(&mut self, _: &mut paragon_core::world::World, plot: &str, flag: i32, _: u32) -> bool {
        self.log.push(format!("get {plot} {flag}"));
        false
    }

    fn set_plot_flag(&mut self, _: &mut paragon_core::world::World, plot: &str, flag: i32, value: bool, _: u32) {
        self.log.push(format!("set {plot} {flag} {value}"));
    }

    fn release_look_at(
        &mut self,
        world: &mut paragon_core::world::World,
        creature: u32,
    ) -> Option<rules::ReleaseShown> {
        paragon_core::scripting::commands::Functions::new(world).release_look_at(creature, None)
    }

    fn deliver_now(
        &mut self,
        world: &mut paragon_core::world::World,
        receiver: u32,
        event: paragon_core::scripting::events::EventData,
    ) {
        paragon_core::scripting::commands::Functions::new(world).run_event_script(receiver, event);
    }
}

pub(super) fn check(script: &str, parameter: i32, plot: &str, flag: i32, test: u8) -> PlotCheck {
    PlotCheck {
        plot: plot.into(),
        flag,
        test,
        script: script.into(),
        parameter,
    }
}
