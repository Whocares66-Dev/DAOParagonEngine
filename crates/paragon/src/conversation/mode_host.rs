//! The modes' parts the app holds, handed to the controller's update at the head of the world's frame
//! (`GameModeController::Update` 0x00641F90, [`crate::scripting::world_pass::world_frame`]): the dialogue mode's
//! conversation (its acceptance, its start line, its deletion, core's `DialogueHost`) and the cutscene mode's player
//! (its teardown and end script, [`CutsceneEnd`]). A cut a conversation's end action or a cut's end script loads is
//! read inside the leave, so its request is on the queue for the switch's second take.

use crate::conversation::cutscene::Cutscenes;
use crate::conversation::cutscene::loading::{CutsceneEnd, take_asked};
use crate::conversation::dialogue::open_conversation::{Dialogue, OpenAt};
use crate::conversation::dialogue::rules_host::{InstallFiles, Installed};
use crate::conversation::dialogue::talks::Talks;
use crate::scripting::ScriptCache;
use bevy::ecs::world::CommandQueue;
use bevy::prelude::*;
use paragon_core::conversation::ambient::AmbientDialogs;
use paragon_core::conversation::dialogue_mode::DialogueHost;
use paragon_core::game_modes::game_mode_controller::FrameHost;
use paragon_core::gui::ConversationRequest;
use paragon_core::world::World;

/// The frame's head over the app's world (core's `FrameRun::begin`: the clock advanced to `elapsed`, then the
/// controller's one switch, `GameModeController::Update` 0x00641F90, the CALL to `SwitchMode` at 0x00641F9A), the app's
/// mode parts the switch's host; `seconds` the frame's. The parts (the dialogue, the barks, the line the remote control
/// asked for, the cutscenes) leave the world for core's call, which has the whole world, and come back after; what the
/// host queues of the app is applied after the call, before anything else of the frame runs. An app without the
/// conversations' plugins (a test of the scripts alone) has none of the parts, and its switch runs with no host. None
/// where the app has no install, no scripts read so far or no rules' world.
pub(crate) fn begin_frame(
    world: &mut bevy::prelude::World,
    elapsed: f64,
    seconds: f32,
) -> Option<paragon_core::frame::FrameRun> {
    let area_shown = world
        .get_resource::<crate::world::level::AreaToShow>()
        .is_some_and(|s| s.0.is_some());
    let mut queue = CommandQueue::default();
    let parts = world.contains_resource::<Dialogue>()
        && world.contains_resource::<crate::conversation::dialogue::barks::Barks>()
        && world.contains_resource::<OpenAt>()
        && world.contains_resource::<Cutscenes>();
    let run = if parts {
        world.resource_scope(|world, mut dialogue: Mut<Dialogue>| {
            world.resource_scope(|world, mut barks: Mut<crate::conversation::dialogue::barks::Barks>| {
                world.resource_scope(|world, mut open_at: Mut<OpenAt>| {
                    world.resource_scope(|world, mut cutscenes: Mut<Cutscenes>| {
                        crate::scripting::rules::with_scripts(world, |rules, install, cache, talks| {
                            let no_talks = Talks::default();
                            let data = crate::scripting::install_data::InstallData::new(install, talks);
                            let mut host = ModeHost {
                                queue: &mut queue,
                                install,
                                cache,
                                talks: talks.unwrap_or(&no_talks),
                                data: &data,
                                dialogue: &mut dialogue,
                                barks: &mut barks.0,
                                open_at: &mut open_at.0,
                                cutscenes: &mut cutscenes,
                                area_shown,
                            };
                            paragon_core::frame::FrameRun::begin(rules, &mut host, elapsed, seconds)
                        })
                    })
                })
            })
        })
    } else {
        crate::scripting::rules::with_scripts(world, |rules, _, _, _| {
            let mut none = paragon_core::game_modes::game_mode_controller::NoHost;
            paragon_core::frame::FrameRun::begin(rules, &mut none, elapsed, seconds)
        })
    };
    queue.apply(world);
    run
}

/// What the controller's switch calls on in the app ([`FrameHost`]).
pub(crate) struct ModeHost<'a> {
    /// What the host's parts queue of the app, applied after core's call ([`begin_frame`]).
    pub queue: &'a mut CommandQueue,
    pub install: &'a paragon_assets::Index,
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

impl ModeHost<'_> {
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

impl FrameHost for ModeHost<'_> {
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
        // The teardown's writes to the app, queued beside the rule and handed to the head's queue after it, in the
        // order made.
        let mut queue = CommandQueue::default();
        CutsceneEnd {
            queue: &mut queue,
            playing: self.cutscenes.finished.take(),
            install: self.install,
            cache: &mut *self.cache,
            talks: Some(self.talks),
            area_shown: self.area_shown,
        }
        .end_cutscene(world);
        self.queue.append(&mut queue);
    }

    fn data(&self) -> Option<&dyn paragon_core::world::game::Data> {
        Some(self.data)
    }
}
