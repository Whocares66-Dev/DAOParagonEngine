//! The app's side of core's conversation rules: a line's conditions and actions run as the installed scripts.

use crate::conversation::dialogue::talks::Talks;
use crate::scripting::{ScriptCache, ScriptWorld};
use bevy::prelude::*;
use daolib_sys::{ConversationLine, PlotCheck};
use paragon_core::conversation as rules;

/// A condition or action as the core's rules read it.
pub(super) struct CheckRef<'a>(pub(super) &'a PlotCheck);

impl rules::Check for CheckRef<'_> {
    fn plot(&self) -> &str {
        &self.0.plot
    }
    fn flag(&self) -> i32 {
        self.0.flag
    }
    fn test(&self) -> u8 {
        self.0.test
    }
    fn script(&self) -> &str {
        &self.0.script
    }
    fn parameter(&self) -> i32 {
        self.0.parameter
    }
}

/// A line as the core's rules read it (`paragon_core::conversation::Line`).
pub(super) struct LineRef<'a> {
    line: &'a ConversationLine,
    condition: CheckRef<'a>,
    action: CheckRef<'a>,
}

impl<'a> LineRef<'a> {
    pub(super) fn new(line: &'a ConversationLine) -> Self {
        Self {
            line,
            condition: CheckRef(&line.condition),
            action: CheckRef(&line.action),
        }
    }
}

impl<'a> rules::Line for LineRef<'a> {
    type Check = CheckRef<'a>;
    fn is_player(&self) -> bool {
        self.line.player
    }
    fn speaker(&self) -> &str {
        &self.line.speaker
    }
    fn text(&self) -> u32 {
        self.line.text
    }
    fn ambient(&self) -> bool {
        self.line.ambient
    }
    fn visibility(&self) -> i32 {
        self.line.visibility
    }
    fn condition(&self) -> &CheckRef<'a> {
        &self.condition
    }
    fn action(&self) -> &CheckRef<'a> {
        &self.action
    }
    fn children(&self) -> &[u32] {
        &self.line.children
    }
    fn fast_path(&self) -> bool {
        self.line.fast_path
    }
    fn skip(&self) -> bool {
        self.line.skip
    }
    fn has_cutscene(&self) -> bool {
        self.line.cutscene
    }
    fn switches(&self) -> &[(String, i32)] {
        &self.line.switches
    }
}

/// The install's scripts and plots.
pub(crate) struct Installed<'a> {
    pub install: &'a daolib_sys::Index,
    pub cache: &'a mut ScriptCache,
    pub talks: Option<&'a Talks>,
}

impl rules::Scripts for Installed<'_> {
    fn run(&mut self, world: &mut paragon_core::world::World, name: &str, owner: u32) -> Result<Option<i32>, String> {
        let ran = crate::scripting::run_now_in(world, self.install, self.cache, self.talks, name, owner);
        if let Err(e) = &ran {
            warn!("conversation script {name}: {e}");
        }
        ran
    }

    fn plot_flag(&mut self, world: &mut paragon_core::world::World, plot: &str, flag: i32, owner: u32) -> bool {
        crate::scripting::plots::plot_flag(world, self.install, self.cache, self.talks, plot, flag, owner)
    }

    fn set_plot_flag(
        &mut self,
        world: &mut paragon_core::world::World,
        plot: &str,
        flag: i32,
        value: bool,
        owner: u32,
    ) {
        crate::scripting::plots::set_plot_flag(world, self.install, self.cache, self.talks, plot, flag, value, owner);
    }

    fn release_look_at(
        &mut self,
        world: &mut paragon_core::world::World,
        creature: u32,
    ) -> Option<rules::ReleaseShown> {
        crate::scripting::with_world_functions(world, self.install, self.cache, self.talks, |f| {
            f.release_look_at(creature, None)
        })
    }

    fn deliver_now(
        &mut self,
        world: &mut paragon_core::world::World,
        receiver: u32,
        event: paragon_core::scripting::events::EventData,
    ) {
        crate::scripting::with_world_functions(world, self.install, self.cache, self.talks, |f| {
            f.run_event_script(receiver, event) // DeliverNow's ProcessEvent, 0x0064ADD0
        });
    }
}

/// What the conditions and actions run with: the world, the scripts, the talk tables, and the owner.
pub(super) struct Runner<'a> {
    pub(super) world: &'a mut ScriptWorld,
    pub(super) scripts: &'a mut dyn rules::Scripts,
    pub(super) talks: &'a Talks,
    pub(super) owner: u32,
    /// The conversation's count of lines passed over in a row (+0x90): IsLineAvailable fails from 1000.
    pub(super) passed: u32,
}

impl Runner<'_> {
    /// The same, for another conversation's owner (a bark cleared by another's start).
    pub(super) fn for_owner(&mut self, owner: u32) -> Runner<'_> {
        Runner {
            world: self.world,
            scripts: self.scripts,
            talks: self.talks,
            owner,
            passed: 0,
        }
    }
}

/// A conversation's action (`RunAction` 0x007EEDC0, `paragon_core::conversation::run_action`): a line's, a reply's, the end's.
/// It answers whether the script could be run. A run's unbalanced stack (RunScript's 0 at 0x00A32058..0x00A32087) is not
/// told apart: Paragon's machine answers such a run as run (inferred, #169).
pub(super) fn run_action(run: &mut Runner<'_>, check: &PlotCheck, ambient: bool) -> bool {
    rules::run_action(
        &mut run.world.0,
        &mut *run.scripts,
        run.owner,
        &CheckRef(check),
        ambient,
    )
}

#[cfg(test)]
mod tests {
    use crate::conversation::dialogue::open_conversation::end_action;
    use crate::conversation::dialogue::tests_support::Mock;
    use crate::conversation::dialogue::tests_support::check;

    use super::*;
    use daolib_sys::Conversation;

    /// A conversation's end action runs as a line's does, its test written as the value.
    #[test]
    fn the_end_action_is_run_like_a_lines() {
        let c = Conversation {
            end: check("done", 7, "p", 2, 1),
            ..Default::default()
        };
        let mut world = ScriptWorld(paragon_core::world::World::default());
        let talks = Talks::default();
        let mut mock = Mock::default();
        let mut run = Runner {
            world: &mut world,
            scripts: &mut mock,
            talks: &talks,
            owner: 4,
            passed: 0,
        };
        assert!(run_action(&mut run, &end_action(&c), true));
        assert_eq!(mock.log, ["run done owner=4 parameter=7 ambient=true", "set p 2 true"]);
    }
}
