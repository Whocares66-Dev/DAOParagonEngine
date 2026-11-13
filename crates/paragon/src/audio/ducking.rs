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
//!   them), by the pause (0x005D6740) `OnGamePause` while paused in explore, combat, death, conversation or cutscene,
//!   `OnGameLoading` through a load (the exe's own spelling, the string at 0x00AFEF60; the bank's event is found by
//!   `SoundBank::event`, which compares paths ignoring ASCII case),
//!   and by the music's track as it changes (0x005BCCD0) `OnExploreMusic` from when `main` sounds, `OnCombatMusic`
//!   from when `combat` does, while the music's volume is above silence;
//! - a voice line's own event (`bhm100_jowan/VO/36451_m`'s `#duck:music,500,0,2000,-6`), while its voice plays;
//! - the events played through [`DuckingVoices`] while their voice sounds: the music's stingers, the cutscenes' sound
//!   actions (`arl100cs_sunset`'s own score ducks the music by 60 dB and the ambience by 45), the scripts' PlaySound.
//!
//! A duck reaches its category's direct children too, and one with no category name every category
//! (`paragon_core::audio::duck_gain`, 0x005C3A80).
//!
//! Not done: the duck's pitch (the sixth field, `SetCategory`'s +0x24 and +0x28), the
//! `CategoryDucking` events by their counts (0x005BD486: each of the map at +0xF4 started while its count is above 0, stopped otherwise), and the ducks of the other events (effects', creatures', ambience's).

use crate::audio::mixer::{Mixer, VoiceId};
use crate::audio::soundbank::EventRef;
use bevy::prelude::*;
use paragon_core::audio::{DuckOrder, ducking_engine_events, parse_duck_order};

/// The `#duck:` orders of an event's parameters (0x005B9750): the fields ×0.001 to seconds, the dB to a gain by
/// `Audio::DecibelsToGain` (0x005B6110, `paragon_core::audio::decibels_to_gain`).
fn orders(event: &EventRef) -> Vec<DuckOrder> {
    event
        .event()
        .parameters
        .iter()
        .filter_map(|p| parse_duck_order(&p.name))
        .collect()
}

/// What ducks: an engine event by its path, or a voice of a line or the stinger by its own key.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Source {
    Engine(&'static str),
    /// An instance of an event the manager played (the game modes' and the music's ducking events), by its number in
    /// [`paragon_core::audio::MusicDucks`], and its path.
    Music(u32, &'static str),
    Voice(Entity),
    Event(VoiceId),
}

/// The voices whose events' `#duck:` orders duck while they sound, one voice for each event played: given by who plays
/// them, dropped here as they end.
#[derive(Resource, Default)]
pub struct DuckingVoices(Vec<(VoiceId, EventRef)>);

impl DuckingVoices {
    /// The event played on these voices (its first stands for it), if it has a `#duck:` order.
    pub fn push(&mut self, voices: &[VoiceId], event: &EventRef) {
        if let Some(&v) = voices.first()
            && event.event().parameters.iter().any(|p| p.name.starts_with("#duck:"))
        {
            self.0.push((v, event.clone()));
        }
    }
}

/// The ducks running, by their source, each with its envelopes ([`paragon_core::audio::Ducking`]).
#[derive(Resource, Default)]
pub struct Ducking(paragon_core::audio::Ducking<Source>);

pub struct DuckingPlugin;

impl Plugin for DuckingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Ducking>()
            .init_resource::<DuckingVoices>()
            .add_systems(Update, duck.after(crate::audio::music::MusicSystems));
    }
}

#[allow(clippy::too_many_arguments)]
fn duck(
    time: Res<Time<Real>>,
    virtual_time: Res<Time<Virtual>>,
    world: Res<crate::scripting::ScriptWorld>,
    music: Res<crate::audio::music::Music>,
    voices: Query<(Entity, &crate::audio::SpokenClip)>,
    mut played: ResMut<DuckingVoices>,
    mut ducking: ResMut<Ducking>,
    mut mixer: ResMut<Mixer>,
    volumes: Res<crate::audio::mixer::Volumes>,
) {
    let _phase = daolib_sys::profile::phase("sys ducking::duck");
    let dt = time.delta_secs();
    let mode = world.0.interface.game_mode;
    let mut on: Vec<(Source, Option<EventRef>)> = Vec::new();
    for path in ducking_engine_events(mode, virtual_time.is_paused()) {
        on.push((Source::Engine(path), None));
    }
    ducking
        .0
        .update_ducking(mixer.mode, music.sounding_track(&mixer), volumes.music);
    for &(id, path) in &ducking.0.music.instances {
        on.push((Source::Music(id, path), None));
    }
    for (entity, clip) in &voices {
        let source = Source::Voice(entity);
        // A line's own event (`<bank>/VO/<strref>_m`), looked up once, as it starts.
        let event = if ducking.0.is_running(&source) {
            None
        } else {
            paragon_core::audio::voice_event_path(&clip.0).and_then(|path| mixer.bank.event(&path))
        };
        on.push((source, event));
    }
    played.0.retain(|(v, _)| mixer.alive(*v));
    for (v, event) in &played.0 {
        on.push((Source::Event(*v), Some(event.clone())));
    }
    for (source, event) in &on {
        if ducking.0.is_playing(source) {
            continue;
        }
        // Started (again): its orders from its event, the attack from 0 (0x005B9170 → 0x005B6240).
        let event = event.clone().or_else(|| match source {
            Source::Engine(path) | Source::Music(_, path) => mixer.bank.event(path),
            _ => None,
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
}
