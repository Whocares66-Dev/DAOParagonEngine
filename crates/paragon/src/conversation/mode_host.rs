//! The modes' parts the app holds, handed to the controller's update at the head of the world's frame
//! (`GameModeController::Update` 0x00641F90, [`crate::scripting::world_pass::world_frame`]): the dialogue mode's conversation (its
//! acceptance, its start line, its deletion, core's `DialogueHost`) and the cutscene mode's player (its teardown and
//! end script, [`CutsceneEnd`]). A cut a conversation's end action or a cut's end script loads is read inside the leave,
//! so its request is on the queue for the switch's second take.

use crate::conversation::cutscene::Cutscenes;
use crate::conversation::cutscene::loading::{CutsceneEnd, take_asked};
use crate::conversation::dialogue::open_conversation::Dialogue;
use crate::conversation::dialogue::rules_host::{InstallFiles, Installed};
use crate::conversation::dialogue::talks::Talks;
use crate::scripting::ScriptCache;
use bevy::prelude::*;
use paragon_core::conversation::ambient::AmbientDialogs;
use paragon_core::conversation::dialogue_mode::DialogueHost;
use paragon_core::game_modes::game_mode_controller::FrameHost;
use paragon_core::gui::ConversationRequest;
use paragon_core::world::World;

/// The resources the mode host is made of, as the frame's head ([`crate::scripting::world_pass::world_frame`]) takes them. An app
/// without the conversations' plugins (a test of the scripts alone) has none, and its update runs with no host parts.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct ModeParts<'w, 's> {
    commands: Commands<'w, 's>,
    dialogue: Option<ResMut<'w, Dialogue>>,
    barks: Option<ResMut<'w, crate::conversation::dialogue::barks::Barks>>,
    open_at: Option<ResMut<'w, crate::conversation::dialogue::open_conversation::OpenAt>>,
    cutscenes: Option<ResMut<'w, Cutscenes>>,
    shown: Option<Res<'w, crate::world::level::AreaToShow>>,
}

impl ModeParts<'_, '_> {
    /// The frame's head (core's `FrameRun::begin`: the clock advanced to `elapsed`, then the controller's one switch,
    /// `GameModeController::Update` 0x00641F90, the CALL to `SwitchMode` at 0x00641F9A), the app's mode parts the switch's
    /// host; `seconds` the frame's.
    pub(crate) fn begin_frame(
        &mut self,
        world: &mut World,
        install: &daolib_sys::Index,
        cache: &mut ScriptCache,
        talks: Option<&Talks>,
        elapsed: f64,
        seconds: f32,
    ) -> paragon_core::frame::FrameRun {
        let (Some(dialogue), Some(barks), Some(open_at), Some(cutscenes)) = (
            self.dialogue.as_deref_mut(),
            self.barks.as_deref_mut(),
            self.open_at.as_deref_mut(),
            self.cutscenes.as_deref_mut(),
        ) else {
            let mut none = paragon_core::game_modes::game_mode_controller::NoHost;
            return paragon_core::frame::FrameRun::begin(world, &mut none, elapsed, seconds);
        };
        let no_talks = Talks::default();
        let data = crate::scripting::install_data::InstallData::new(install, talks);
        let mut host = ModeHost {
            commands: &mut self.commands,
            install,
            cache,
            talks: talks.unwrap_or(&no_talks),
            data: &data,
            dialogue,
            barks: &mut barks.0,
            open_at: &mut open_at.0,
            cutscenes,
            area_shown: self.shown.as_ref().is_some_and(|s| s.0.is_some()),
        };
        paragon_core::frame::FrameRun::begin(world, &mut host, elapsed, seconds)
    }
}

/// What the controller's switch calls on in the app ([`FrameHost`]).
pub(crate) struct ModeHost<'a, 'w, 's> {
    pub commands: &'a mut Commands<'w, 's>,
    pub install: &'a daolib_sys::Index,
    pub cache: &'a mut ScriptCache,
    pub talks: &'a Talks,
    /// The install's tables, which a conversation's and a cut's enter read for the area's placeables
    /// ([`FrameHost::data`]).
    pub data: &'a dyn paragon_core::world::game::Data,
    pub dialogue: &'a mut Dialogue,
    pub barks: &'a mut AmbientDialogs,
    /// The line the remote control asks the next conversation accepted to open at.
    pub open_at: &'a mut Option<u32>,
    pub cutscenes: &'a mut Cutscenes,
    pub area_shown: bool,
}

impl ModeHost<'_, '_, '_> {
    /// `rule` run on the dialogue mode's host part over the install's scripts and files.
    fn dialogue<R>(&mut self, rule: impl FnOnce(&mut DialogueHost<'_>) -> R) -> R {
        let mut scripts = Installed {
            install: self.install,
            cache: &mut *self.cache,
            talks: Some(self.talks),
        };
        let files = InstallFiles {
            install: self.install,
            talks: self.talks,
        };
        let mut host = DialogueHost {
            mode: &mut self.dialogue.mode,
            barks: &mut *self.barks,
            scripts: &mut scripts,
            files: &files,
            open_at: self.open_at.take(),
        };
        let answer = rule(&mut host);
        *self.open_at = host.open_at;
        answer
    }
}

impl FrameHost for ModeHost<'_, '_, '_> {
    fn accept_conversation(&mut self, world: &mut World, request: ConversationRequest) -> bool {
        self.dialogue(|host| host.accept_conversation(world, request))
    }

    fn enter_dialogue(&mut self, world: &mut World) {
        self.dialogue(|host| host.enter_dialogue(world));
        self.dialogue.follow_conversation(world, self.install);
    }

    fn delete_conversation(&mut self, world: &mut World) {
        self.dialogue(|host| host.delete_conversation(world));
        take_asked(world, self.install, self.area_shown);
    }

    fn end_cutscene(&mut self, world: &mut World) {
        // The teardown's writes to the app, queued beside the rule and handed to the frame's commands after it, in the
        // order made.
        let mut queue = bevy::ecs::world::CommandQueue::default();
        CutsceneEnd {
            queue: &mut queue,
            playing: self.cutscenes.finished.take(),
            install: self.install,
            cache: &mut *self.cache,
            talks: Some(self.talks),
            area_shown: self.area_shown,
        }
        .end_cutscene(world);
        self.commands.append(&mut queue);
    }

    fn data(&self) -> Option<&dyn paragon_core::world::game::Data> {
        Some(self.data)
    }
}
