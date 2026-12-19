//! Interface movie sound queue (`PlayGUISound`, `StopGUISound`, `GUIManager::PlaySound`).

use crate::audio::mixer::Mixer;
use bevy::prelude::*;
use paragon_data::tables::Tables;
use std::borrow::Cow;
use std::sync::Arc;

/// What a movie asks of the sound.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum InterfaceSound {
    /// `PlayGUISound`: a row of `sound_gui` and a column.
    Play(i32, Cow<'static, str>),
    /// `StopGUISound`: the same.
    #[cfg(feature = "gui")]
    Stop(i32, String),
    /// `PlaySound`: an event by its path (`GUIManager::PlaySound` 0x00522BF0).
    #[cfg(any(feature = "gui", test))]
    Event(String),
}

/// The interface sounds the movies asked for, taken by [`interface_sounds`].
#[derive(Resource, Default, Clone)]
pub struct InterfaceSounds(pub(super) Arc<std::sync::Mutex<Vec<InterfaceSound>>>);

impl InterfaceSounds {
    pub(super) fn send(&self, sound: InterfaceSound) {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(sound);
    }

    pub fn push(&self, row: i32, column: &str) {
        self.send(InterfaceSound::Play(row, Cow::Owned(column.to_owned())));
    }

    #[cfg(feature = "gui")]
    pub fn stop(&self, row: i32, column: &str) {
        self.send(InterfaceSound::Stop(row, column.to_owned()));
    }

    #[cfg(any(feature = "gui", test))]
    pub fn event(&self, path: &str) {
        self.send(InterfaceSound::Event(path.to_owned()));
    }
}

/// The interface's sounds (DAOLib dev/AUDIO.md, "The interface's sounds", lib-agent-2's reading of
/// 0x00522C30, core's `play_gui_sound`): a negative row plays nothing; the cell of `sound_gui` at the row and the
/// column (the movies send `Click`), else row 0's (empty), is an FMOD event path played as it is, 2-D: by the backend's
/// PlaySound (0x005BC7F0), so a looping event loops, until `StopGUISound` (0x00522DC0) finds the same cell and calls
/// the backend's StopSound (0x005BA100; the fade map's background, FadeMap.as:155). The stop is the scripts'
/// StopSound's.
pub(super) fn interface_sounds(
    sounds: Res<InterfaceSounds>,
    install: Res<crate::world::level::Install>,
    listener: Res<crate::audio::mixer::Listener>,
    mut mixer: ResMut<Mixer>,
    interface: Option<ResMut<paragon_core::gui::Interface>>,
    mut taken: Local<Vec<InterfaceSound>>,
) {
    let _phase = paragon_assets::profile::phase("sys gamesound::interface_sounds");
    // Part of `CCPlaceable::PlayOpenContainerSound` (0x0074C2B0): consume the sound event queued when
    // `GUIInventory::OnShow` (0x00731280) opens a placeable container panel. Avoid dereferencing `Interface` mutably
    // when nothing is pending so Bevy change detection stays quiet on ordinary frames.
    if interface.as_deref().is_some_and(|ui| ui.open_container_sound.is_some())
        && let Some(mut ui) = interface
        && let Some(path) = ui.open_container_sound.take()
        && ui.open_container.is_some()
    {
        crate::audio::creature_sound::play_event(&mut mixer, &listener, &path, listener.at, false, &[], "container");
    }
    {
        let mut queue = sounds.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if queue.is_empty() {
            return;
        }
        std::mem::swap(&mut *taken, &mut *queue);
    }
    // `GUIManager::PlayGUISound` (0x00522C30) and `StopGUISound` (0x00522DC0) find the path alike: core's
    // `play_gui_sound`.
    let cell = |row: i32, column: &str| match install.0.table_cell("sound_gui.gda", row, column) {
        Ok(paragon_data::tables::Cell::Text(t)) => Some(t),
        _ => None,
    };
    for sound in taken.drain(..) {
        let (path, stop) = match sound {
            #[cfg(any(feature = "gui", test))]
            InterfaceSound::Event(path) => (Some(path), false),
            #[cfg(feature = "gui")]
            InterfaceSound::Stop(row, column) => (paragon_core::gui::sound::play_gui_sound(row, &column, cell), true),
            InterfaceSound::Play(row, column) => (paragon_core::gui::sound::play_gui_sound(row, &column, cell), false),
        };
        let Some(path) = path else {
            debug!("interface sound: none");
            continue;
        };
        if stop {
            mixer.stop_sound(&path);
            continue;
        }
        crate::audio::creature_sound::start_event(
            &mut mixer,
            &listener,
            crate::audio::creature_sound::StartEvent {
                path: &path,
                at: listener.at,
                attenuated: false,
                keep: true,
                owner: crate::audio::mixer::EventOwner::Manager,
                cutscene_scale: false,
                values: &[],
                what: "interface",
            },
        );
    }
}
