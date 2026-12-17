//! The ducking of the game's sound categories (#30), as the engine does it (DAOLib dev/AUDIO.md, "The ducking events",
//! lib-agent-2's reading of 0x005B9750, 0x005B6270, 0x005BD220 and 0x005BCCD0).
//!
//! A duck is an order in an event's parameter names, `#duck:<category>,<attack ms>,<hold ms>,<release ms>,<dB>`, taken
//! as the event's instance is made; while the event plays its category's gain goes down to 10^(dB/20) over the attack
//! (1 - (1 - G)·t/A), holds there while the event plays and for the hold after it stops, then comes back over the
//! release (G + (1 - G)·t/R); starting the event again (`SoundDuck::OnStart` 0x005B6240) goes back to the attack from 0
//! only from the release or the end: in the attack it goes on, in the hold it holds on from 0. Of several ducks on a
//! category the smallest gain wins (0x005C3A80).
//!
//! The events that duck, here:
//! - the engine's own in `audio_categories/ducking`, by the game mode as it changes (0x005BD220): `OnDeath` from the
//!   death mode's start to its end, `OnCutscene` through a conversation or a cutscene (one for both, running on between
//!   them), by the pause (0x005D6740) `OnGamePause` from a pause begun in explore, combat, death, conversation or
//!   cutscene to the unpause (`paragon_core::audio::ducking::Ducking::pause_changed`),
//!   `OnGameLoading` through a load (the exe's own spelling, the string at 0x00AFEF60; the bank's event is found by
//!   `SoundBank::event`, which compares paths ignoring ASCII case),
//!   and by the music's track as it changes (0x005BCCD0) `OnExploreMusic` from when `main` sounds, `OnCombatMusic`
//!   from when `combat` does, while the music's volume is above silence;
//! - each category's ducking event (`audio_categories/CategoryDucking/<category>`) while one or more sounds of the
//!   category are started (the counts are the mixer's, `paragon_core::audio::ducking::CategoryDucking`; 0x005BD486);
//! - every event started as an instance, while its first voice sounds (`Mixer::on_start`, `SoundEventInstance::OnStart`
//!   0x005B9170, which every start runs whatever plays it): a voice line's own (`bhm100_jowan/VO/36451_m`'s
//!   `#duck:music,500,0,2000,-6`), the music's stingers, the cutscenes' sound actions (`arl100cs_sunset`'s own score
//!   ducks the music by 60 dB and the ambience by 45), the scripts' PlaySound, the effects', creatures' and sound
//!   objects'.
//!
//! A duck reaches its category's direct children too, and one with no category name every category
//! (`paragon_core::audio::categories::duck_gain`, 0x005C3A80). The duck's pitch is not kept
//! (`paragon_core::audio::ducking::parse_duck_order` says why: no event the game plays has one).

use crate::audio::mixer::{Mixer, VoiceId, pause_orders};
use crate::audio::soundbank::EventRef;
use bevy::prelude::*;
use paragon_core::audio::ducking::parse_duck_order;
use paragon_core::audio::ducking::{DuckOrder, ON_GAME_LOADING, ON_GAME_PAUSE};

/// The `#duck:` orders of an event's parameters (0x005B9750): the fields ×0.001 to seconds, the dB to a gain by
/// `Audio::DecibelsToGain` (0x005B6110, `paragon_core::audio::event_properties::decibels_to_gain`).
fn orders(event: &EventRef) -> Vec<DuckOrder> {
    event
        .event()
        .parameters
        .iter()
        .filter_map(|p| parse_duck_order(&p.name))
        .collect()
}

/// What ducks: an instance of an engine event, or an event's instance by its first voice.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Source {
    /// An instance of an event the manager played (the game modes', the pause's and the music's ducking events), by its
    /// number in [`paragon_core::audio::music_ducks::MusicDucks`], and its path.
    Music(u32, &'static str),
    /// A category's ducking event, by its path, which plays while its count is 1 or more.
    Category(String),
    Event(VoiceId),
}

/// The ducks running, by their source, each with its envelopes ([`paragon_core::audio::ducking::Ducking`]). The pause's
/// `OnGamePause` is played and stopped in it as the game's pause flag changes (`CClientExoApp::SetPaused` 0x005D6740,
/// mixer.rs `track_mode`).
#[derive(Resource, Default)]
pub struct Ducking(pub(crate) paragon_core::audio::ducking::Ducking<Source>);

pub(crate) fn register(app: &mut App) {
    app.init_resource::<Ducking>().add_systems(
        Update,
        duck.in_set(crate::frame::ModeUpdateSet)
            .before(crate::audio::music::area_theme),
    );
}

/// Collects each category's effective authored linear volume down the tree (`parent × child`), keyed in lower case.
fn collect_category_volumes(
    category: &paragon_formats::fev::Category,
    inherited: f32,
    out: &mut std::collections::HashMap<String, f32>,
) {
    let effective = inherited * category.volume.clamp(0.0, 1.0);
    out.insert(category.name.to_ascii_lowercase(), effective);
    for child in &category.children {
        collect_category_volumes(child, effective, out);
    }
}

/// `SoundManager::UpdateDucking` (0x005BD220), first in the manager's update: the modes' and the music's ducking events
/// (the track the music left sounding last frame), the categories' ducking events, then every duck stepped.
fn duck(
    time: Res<Time<crate::frame::Frame>>,
    music: Res<crate::audio::music::Music>,
    mut ducking: ResMut<Ducking>,
    mut mixer: ResMut<Mixer>,
    volumes: Res<crate::audio::mixer::Volumes>,
    mut loaded: Local<bool>,
    mut pauses: Local<Vec<(u32, Vec<String>)>>,
) {
    let _phase = paragon_assets::profile::phase("sys ducking::duck");
    let dt = time.delta_secs();
    let mut on: Vec<(Source, Option<EventRef>)> = Vec::new();
    // `ApplyVolumeOptions` (0x005BC2F0): a music option silenced stops the music's ducking events.
    ducking.0.music.apply_volume_options(volumes.music);
    // `SoundManager::Initialize` loads the category ducking events once (`LoadCategoryDuckingEvents` 0x005BCF60).
    if !std::mem::replace(&mut *loaded, true)
        && let Some(fev) = mixer.bank.project("audio_categories")
    {
        mixer.category_ducking =
            paragon_core::audio::ducking::CategoryDucking::load(fev.events.iter().map(|e| e.path.as_str()));
        mixer.category_volumes.clear();
        collect_category_volumes(&fev.project.categories, 1.0, &mut mixer.category_volumes);
    }
    ducking
        .0
        .update_ducking(mixer.mode, music.sounding_track(), volumes.music);
    // Release only on a stop. Category pauses are boolean setters, independent of duck envelopes.
    pauses.retain(|(id, categories)| {
        let playing = ducking.0.music.instances.iter().any(|(live, _)| live == id);
        if !playing {
            for category in categories {
                mixer.set_category_paused(category, false);
            }
        }
        playing
    });
    for &(id, path) in &ducking.0.music.instances {
        on.push((Source::Music(id, path), None));
    }
    for path in mixer.category_ducking.sounding() {
        on.push((Source::Category(path.to_owned()), None));
    }
    for (v, event) in mixer.ducking_events() {
        on.push((Source::Event(*v), Some(event.clone())));
    }
    for (source, event) in &on {
        if ducking.0.is_playing(source) {
            continue;
        }
        // Started (again): its orders from its event, the attack from 0 (0x005B9170 → 0x005B6240).
        let event = event.clone().or_else(|| match source {
            Source::Music(_, path) => mixer.bank.event(path),
            Source::Category(path) => mixer.bank.event(path),
            Source::Event(_) => None,
        });
        if let (Source::Music(id, ON_GAME_PAUSE | ON_GAME_LOADING), Some(event)) = (source, &event) {
            let categories = pause_orders(event);
            if !categories.is_empty() {
                for category in &categories {
                    mixer.set_category_paused(category, true);
                }
                pauses.push((*id, categories));
            }
        }
        // A duck the event already made is restarted by `OnStart`; the orders are made as the instance is.
        let count = ducking
            .0
            .start(source.clone(), || event.map_or_else(Vec::new, |e| orders(&e)));
        if count != 0 {
            debug!("ducking: {source:?} on, {count} orders");
        }
    }
    let on: Vec<Source> = on.into_iter().map(|(s, _)| s).collect();
    mixer.ducks = ducking.0.step(&on, dt);
}

#[cfg(test)]
impl Ducking {
    pub(crate) fn duck_system() -> std::any::TypeId {
        IntoSystem::into_system(duck).system_type()
    }
}
