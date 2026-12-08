//! The app's answers to core's two conversation edges: the scripts and plots as the install's machine runs them
//! ([`Installed`]), and the install's conversations and talk tables ([`InstallFiles`]).

use crate::conversation::dialogue::talks::Talks;
use crate::scripting::ScriptCache;
use bevy::prelude::*;
use paragon_core::conversation as rules;
use paragon_core::conversation::file::ConversationFile;
use std::sync::Arc;

/// The install's scripts and plots.
pub(crate) struct Installed<'a> {
    pub install: &'a paragon_assets::Index,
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
    ) -> Option<rules::scene_objects::ReleaseShown> {
        crate::scripting::with_world_functions(world, self.install, self.cache, self.talks, |f| {
            rules::scene_objects::release_look_at(&mut f.game, creature, None)
        })
    }

    fn deliver_now(
        &mut self,
        world: &mut paragon_core::world::World,
        receiver: u32,
        event: paragon_core::scripting::events::EventData,
    ) {
        crate::scripting::with_world_functions(world, self.install, self.cache, self.talks, |f| {
            f.run_event_script(receiver, event); // DeliverNow's ProcessEvent, 0x0064ADD0
        });
    }

    fn with_game(
        &mut self,
        world: &mut paragon_core::world::World,
        rule: &mut dyn FnMut(&mut paragon_core::game::Game<'_>),
    ) {
        crate::scripting::with_world_functions(world, self.install, self.cache, self.talks, |f| rule(&mut f.game));
    }
}

/// The install's conversations (paragon-data's reading, a failure logged) and the talk tables.
pub(crate) struct InstallFiles<'a> {
    pub install: &'a paragon_assets::Index,
    pub talks: &'a Talks,
}

impl rules::Files for InstallFiles<'_> {
    fn open(&self, name: &str) -> Option<Arc<ConversationFile>> {
        paragon_data::conversations::read(self.install, name)
            .map_err(|e| warn!("{e}"))
            .ok()
    }

    fn text_empty(&self, strref: u32) -> bool {
        self.talks.text(strref).is_empty()
    }
}

/// Whether the app holds every part a conversation's rule runs with: the install, the script cache, the rules' world
/// and the talk tables. An app without them (a test's) plays no conversation, and the systems that run the rules pass
/// over.
pub(crate) fn talk_parts(world: &World) -> bool {
    crate::scripting::rules::has_rules(world)
        && world.contains_resource::<crate::world::level::Install>()
        && world.contains_resource::<ScriptCache>()
        && world.contains_resource::<Talks>()
}

/// `rule` run with a [`rules::walk::Talk`] over the app's rules' world, with the install's scripts and files and the
/// talk tables (the seam's [`crate::scripting::rules::with_scripts`]: an exclusive system's, the rules holding the
/// whole world while they run). None where a part is missing ([`talk_parts`]).
pub(crate) fn talk<R>(world: &mut World, rule: impl FnOnce(&mut rules::walk::Talk<'_>) -> R) -> Option<R> {
    crate::scripting::rules::with_scripts(world, |world, install, cache, talks| {
        let talks = talks?;
        let mut scripts = Installed {
            install,
            cache,
            talks: Some(talks),
        };
        let files = InstallFiles { install, talks };
        Some(rule(&mut rules::walk::Talk {
            world,
            scripts: &mut scripts,
            files: &files,
        }))
    })
    .flatten()
}
