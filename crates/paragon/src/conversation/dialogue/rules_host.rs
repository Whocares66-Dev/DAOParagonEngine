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
            f.run_event_script(receiver, event) // DeliverNow's ProcessEvent, 0x0064ADD0
        });
    }
}

/// The install's conversations (paragon-data's reading, a failure logged) and the talk tables.
pub(crate) struct InstallFiles<'a> {
    pub install: &'a daolib_sys::Index,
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

/// The conversation rules' world as a system holds it: the install, the script world and its cache, the talk tables.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct TalkWorld<'w> {
    pub install: Res<'w, crate::world::level::Install>,
    pub world: ResMut<'w, crate::scripting::ScriptWorld>,
    pub cache: ResMut<'w, ScriptCache>,
    pub talks: Res<'w, Talks>,
}

impl TalkWorld<'_> {
    /// `rule` run with a [`rules::walk::Talk`] over this world.
    pub fn talk<R>(&mut self, rule: impl FnOnce(&mut rules::walk::Talk<'_>) -> R) -> R {
        let mut scripts = Installed {
            install: &self.install.0,
            cache: &mut self.cache,
            talks: Some(&self.talks),
        };
        let files = InstallFiles {
            install: &self.install.0,
            talks: &self.talks,
        };
        rule(&mut rules::walk::Talk {
            world: &mut self.world.0,
            scripts: &mut scripts,
            files: &files,
        })
    }
}
