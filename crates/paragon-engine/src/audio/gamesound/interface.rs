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
    mut taken: Local<Vec<InterfaceSound>>,
) {
    let _phase = paragon_assets::profile::phase("sys gamesound::interface_sounds");
    {
        let mut queue = sounds.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if queue.is_empty() {
            return;
        }
        std::mem::swap(&mut *taken, &mut *queue);
    }
    for sound in taken.drain(..) {
        match sound {
            #[cfg(any(feature = "gui", test))]
            InterfaceSound::Event(path) => {
                crate::audio::creature_sound::start_event(
                    &mut mixer,
                    &listener,
                    &path,
                    listener.at,
                    false,
                    true,
                    crate::audio::mixer::EventOwner::Manager,
                    false,
                    &[],
                    "interface",
                );
            }
            #[cfg(feature = "gui")]
            InterfaceSound::Stop(row, column) => {
                if row < 0 {
                    continue;
                }
                let cell = |row: i32| match install.0.table_cell("sound_gui.gda", row, &column) {
                    Ok(paragon_data::tables::Cell::Text(t)) => {
                        let trimmed = t.trim();
                        if trimmed.is_empty() {
                            None
                        } else if trimmed.len() == t.len() {
                            Some(t)
                        } else {
                            Some(trimmed.to_owned())
                        }
                    }
                    _ => None,
                };
                let Some(path) = cell(row).or_else(|| cell(0)) else {
                    debug!("interface sound {row} {column}: none");
                    continue;
                };
                mixer.stop_sound(&path);
            }
            InterfaceSound::Play(row, column) => {
                // `GUIManager::PlayGUISound` (0x00522C30): core's `play_gui_sound` finds the path.
                let cell = |row: i32, column: &str| match install.0.table_cell("sound_gui.gda", row, column) {
                    Ok(paragon_data::tables::Cell::Text(t)) => Some(t),
                    _ => None,
                };
                let Some(path) = paragon_core::gui::sound::play_gui_sound(row, &column, cell) else {
                    debug!("interface sound {row} {column}: none");
                    continue;
                };
                crate::audio::creature_sound::start_event(
                    &mut mixer,
                    &listener,
                    &path,
                    listener.at,
                    false,
                    true,
                    crate::audio::mixer::EventOwner::Manager,
                    false,
                    &[],
                    "interface",
                );
            }
        }
    }
}
