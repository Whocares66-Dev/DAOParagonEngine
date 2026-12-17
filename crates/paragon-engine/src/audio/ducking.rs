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
//! (`paragon_core::audio::categories::duck_gain`, 0x005C3A80); the duck's pitch is kept by its category the same way,
//! the largest in magnitude (`duck_pitch`), and added to its voices' pitch.

use crate::audio::mixer::{Listener, Mixer, VoiceId};
use crate::audio::soundbank::EventRef;
use bevy::prelude::*;
use paragon_core::audio::ducking::{DuckOrder, parse_duck_order};
use paragon_core::audio::music_ducks::DuckSound;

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

/// What ducks: a category's ducking event, or an event's instance by its first voice (the game modes', the pause's and
/// the music's ducking events among them, played and stopped by the manager as any other: [`carry_out`]).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Source {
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

/// Part of `CContentRenderer_FMOD::AddCategory` (0x005C4980): the project's category tree walked, each category given
/// to core's [`paragon_core::audio::categories::CategoryTree::add`] under its parent, with its effective authored
/// linear volume (`parent × child`), keyed in lower case.
fn add_categories(
    category: &paragon_formats::fev::Category,
    inherited: f32,
    volumes: &mut std::collections::HashMap<String, f32>,
    tree: &mut paragon_core::audio::categories::CategoryTree,
) {
    let effective = inherited * category.volume.clamp(0.0, 1.0);
    volumes.insert(category.name.to_ascii_lowercase(), effective);
    for child in &category.children {
        tree.add(&category.name, &child.name);
        add_categories(child, effective, volumes, tree);
    }
}

/// Part of `SoundManager::UpdateDucking` (0x005BD220) and `CClientExoApp::SetPaused` (0x005D6740): a ducking event's
/// `PlayOneShot` (0x005BC7F0), a new 2-D instance of the manager whose `OnStart` runs its ducks and pauses, or its
/// `StopByPath` (0x005BA100), every instance of the name stopped, whoever started it.
pub(crate) fn carry_out(mixer: &mut Mixer, listener: &Listener, sound: DuckSound) {
    match sound {
        DuckSound::Play(path) => {
            crate::audio::creature_sound::play_event(mixer, listener, path, listener.at, false, &[], "ducking");
        }
        DuckSound::Stop(path) => mixer.stop_sound(path),
    }
}

/// `SoundManager::UpdateDucking` (0x005BD220), first in the manager's update: the modes' and the music's ducking events
/// (the track the music left sounding last frame), the categories' ducking events, then every duck stepped.
fn duck(
    time: Res<Time<crate::frame::Frame>>,
    music: Res<crate::audio::music::Music>,
    mut ducking: ResMut<Ducking>,
    mut mixer: ResMut<Mixer>,
    (volumes, listener): (Res<crate::audio::mixer::Volumes>, Res<Listener>),
    mut loaded: Local<bool>,
) {
    let _phase = paragon_assets::profile::phase("sys ducking::duck");
    let dt = time.delta_secs();
    let mut on: Vec<(Source, Option<EventRef>)> = Vec::new();
    // `ApplyVolumeOptions` (0x005BC2F0): a music option silenced stops the music's ducking events.
    for sound in ducking.0.music.apply_volume_options(volumes.music) {
        carry_out(&mut mixer, &listener, sound);
    }
    // `SoundManager::Initialize` loads the category ducking events once (`LoadCategoryDuckingEvents` 0x005BCF60).
    if !std::mem::replace(&mut *loaded, true)
        && let Some(fev) = mixer.bank.project("audio_categories")
    {
        mixer.category_ducking =
            paragon_core::audio::ducking::CategoryDucking::load(fev.events.iter().map(|e| e.path.as_str()));
        mixer.category_volumes.clear();
        let mixer = &mut *mixer;
        mixer.categories = Default::default();
        add_categories(
            &fev.project.categories,
            1.0,
            &mut mixer.category_volumes,
            &mut mixer.categories,
        );
    }
    let mode = mixer.mode;
    for sound in ducking.0.update_ducking(mode, music.sounding_track(), volumes.music) {
        carry_out(&mut mixer, &listener, sound);
    }
    for path in mixer.category_ducking.sounding() {
        on.push((Source::Category(path.to_owned()), None));
    }
    for (v, event) in mixer.ducking_events() {
        on.push((Source::Event(v), Some(event)));
    }
    for (source, event) in &on {
        if ducking.0.is_playing(source) {
            continue;
        }
        // Started (again): its orders from its event, the attack from 0 (0x005B9170 → 0x005B6240).
        let event = event.clone().or_else(|| match source {
            Source::Category(path) => mixer.bank.event(path),
            Source::Event(_) => None,
        });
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
    mixer.pitches.clone_from(&ducking.0.pitches);
}

#[cfg(test)]
impl Ducking {
    pub(crate) fn duck_system() -> std::any::TypeId {
        IntoSystem::into_system(duck).system_type()
    }
}
