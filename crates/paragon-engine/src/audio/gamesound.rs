//! The game's sound beyond the voice of conversations (#30): the mixer, the music, the ambience,
//! and the scripts' sound requests (PlaySound, StopSound, SetMusicIntensity; DAOLib
//! dev/script_commands/sounds.md). dev/AUDIO.md is the plan.
//!
//! PARAGON_SOUND=off plays none of it (the voice of conversations is PARAGON_VOICE's).

mod cutscene;
mod interface;
mod scripts;
#[cfg(test)]
mod tests;

pub use interface::InterfaceSounds;

use crate::audio::mixer::Mixer;
use crate::audio::music::MusicCommand;
use crate::audio::soundbank::SoundBank;
use bevy::prelude::*;
use paragon_core::gui::sound::SoundRequest;
use std::path::PathBuf;
use std::sync::Arc;

pub struct GameSoundPlugin(pub PathBuf);

/// Bind playback and dialogue timing to the same install, including after a campaign switch.
fn read_sound_settings(
    install: Res<crate::world::level::Install>,
    mut mixer: ResMut<Mixer>,
    voices: Option<ResMut<crate::audio::Voices>>,
    settings: Option<Res<crate::settings::Settings>>,
) {
    if !install.is_changed() {
        return;
    }
    mixer.settings = crate::audio::mixer::read_sound_settings(&install.0);
    mixer.bank = Arc::new(SoundBank::from_install(install.0.clone()));
    mixer.bank_generation = mixer.bank_generation.wrapping_add(1);
    if let Some(mut voices) = voices
        && settings.is_none_or(|s| s.voice == crate::settings::Voice::Install)
    {
        voices.0 = mixer.bank.clone();
    }
}

impl Plugin for GameSoundPlugin {
    fn build(&self, app: &mut App) {
        crate::audio::register_sound(app);
        let off = crate::settings::Settings::in_world(app.world()).sound_off;
        let mixer = Mixer::with_sound_off(Arc::new(SoundBank::new(&self.0)), off);
        // The UI and scripts still write requests while muted. Only their playback systems are optional.
        app.insert_resource(mixer)
            .add_message::<MusicCommand>()
            .add_message::<SoundRequest>()
            .init_resource::<InterfaceSounds>()
            .add_systems(First, read_sound_settings);
        crate::audio::mixer::register(app);
        if off {
            info!("sound: PARAGON_SOUND=off");
            crate::audio::creature_sound::register_inputs(app);
            // Movie requests use a shared queue instead of Bevy's self-expiring messages.
            app.add_systems(Last, |sounds: Res<InterfaceSounds>| {
                sounds
                    .0
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .clear();
            });
            return;
        }
        crate::audio::music::register(app);
        crate::audio::ducking::register(app);
        crate::audio::ambience::register(app);
        crate::audio::occlusion::register(app);
        app.add_plugins(crate::audio::creature_sound::CreatureSoundPlugin)
            .init_resource::<cutscene::CutsceneVoices>()
            .add_systems(
                Update,
                // What the scripts asked of the sound in the world pass and what the movies asked in the interface's
                // update, each in the frame it was asked, as the exe's calls play at once: the rules' messages read every
                // frame, with no run condition (a reader skipped through a pause would read its backlog late).
                (
                    scripts::script_requests,
                    cutscene::cutscene_sounds,
                    interface::interface_sounds,
                    start_music,
                )
                    .chain()
                    .after(crate::frame::InterfaceUpdateSet),
            );
    }
}

/// The tracks the events started hand the music controller (`SoundEventInstance::Start` 0x005BAC80 → `PlayTrack`
/// 0x005B70C0, core's `start_track`), whoever started them (a line, a cut's sound, a script, a creature), as the
/// music's commands.
pub(super) fn start_music(mut mixer: ResMut<Mixer>, mut music: MessageWriter<MusicCommand>) {
    let _phase = paragon_assets::profile::phase("sys gamesound::start_music");
    let orders = mixer.bypass_change_detection().take_music_orders();
    if orders.is_empty() {
        return;
    }
    mixer.set_changed();
    for order in orders {
        info!("music: an event's start orders {order:?}");
        music.write(MusicCommand::Track {
            name: order.track,
            return_to_main: order.return_to_main,
            delay: order.delay,
        });
    }
}
