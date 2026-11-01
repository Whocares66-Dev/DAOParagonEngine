//! The ducking of the game's sound categories (#30), as the engine does it (DAOLib dev/AUDIO.md, "The ducking events",
//! lib-agent-2's reading of 0x005B9750, 0x005B6270, 0x005BD220 and 0x005BCCD0).
//!
//! A duck is an order in an event's parameter names, `#duck:<category>,<attack ms>,<hold ms>,<release ms>,<dB>`, taken
//! as the event's instance is made; while the event plays its category's gain goes down to 10^(dB/20) over the attack
//! (1 - (1 - G)·t/A), holds there while the event plays and for the hold after it stops, then comes back over the
//! release (G + (1 - G)·t/R); starting the event again starts the attack from 0. Of several ducks on a category the
//! smallest gain wins (0x005C3A80).
//!
//! The events that duck, here:
//! - the engine's own in `audio_categories/ducking`, by the game mode (0x005BD220): `OnCutscene` in a conversation or
//!   a cutscene (one for both), `OnGamePause` while paused in explore, combat, death, conversation or cutscene,
//!   `OnGameloading` while loading (the exe asks for `OnGameLoading`; FMOD's lookup taken to ignore case, inferred),
//!   and by the music's track (0x005BCCD0) `OnExploreMusic` while `main` sounds, `OnCombatMusic` while `combat` does;
//! - a voice line's own event (`bhm100_jowan/VO/36451_m`'s `#duck:music,500,0,2000,-6`), while its voice plays;
//! - the events played through [`DuckingVoices`] while their voice sounds: the music's stingers, the cutscenes' sound
//!   actions (`arl100cs_sunset`'s own score ducks the music by 60 dB and the ambience by 45), the scripts' PlaySound.
//!
//! Not done: a category's children taking its duck (the category tree is not read through the shim: a duck reaches
//! the voices of exactly its category), the duck's pitch (the sixth field), `#pause:` (the categories paused), the
//! voices of conversations (audio.rs plays them outside the mixer, so ducks on the VO categories do nothing), the
//! `CategoryDucking` events by their counts, and the ducks of the other events (effects', creatures', ambience's).

use crate::audio::mixer::{Mixer, VoiceId};
use crate::audio::soundbank::EventRef;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_script::GameMode;

/// One `#duck:` order.
#[derive(Clone, Debug, PartialEq)]
struct Order {
    category: String,
    attack: f32,
    hold: f32,
    release: f32,
    gain: f32,
}

/// The `#duck:` orders of an event's parameters (0x005B9750): the fields ×0.001 to seconds, the dB to a gain clamped to
/// 0 at or below 0.001 and to 1 at or above 1 (0x005B6110).
fn orders(event: &EventRef) -> Vec<Order> {
    event.event().parameters.iter().filter_map(|p| parse(&p.name)).collect()
}

fn parse(name: &str) -> Option<Order> {
    let order = name.strip_prefix("#duck:")?;
    let fields: Vec<&str> = order.split(',').map(str::trim).collect();
    let number = |i: usize| fields.get(i).and_then(|f| f.parse::<f32>().ok());
    let db = number(4)?;
    let g = 10f32.powf(db / 20.0);
    let gain = if g <= 0.001 {
        0.0
    } else if g >= 1.0 {
        1.0
    } else {
        g
    };
    Some(Order {
        category: fields.first()?.to_ascii_lowercase(),
        attack: number(1)? * 0.001,
        hold: number(2)? * 0.001,
        release: number(3)? * 0.001,
        gain,
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    Attack,
    Hold,
    /// The event has stopped: the hold counted down.
    After,
    Release,
}

/// An order's envelope (0x005B6270).
#[derive(Clone, Debug)]
struct Envelope {
    order: Order,
    stage: Stage,
    t: f32,
}

impl Envelope {
    fn new(order: Order) -> Self {
        Self {
            order,
            stage: Stage::Attack,
            t: 0.0,
        }
    }

    /// Steps it by dt with the event playing or not; its gain now, or none once released.
    fn step(&mut self, dt: f32, playing: bool) -> Option<f32> {
        let o = &self.order;
        self.t += dt;
        if !playing && matches!(self.stage, Stage::Attack | Stage::Hold) {
            // The hold is counted only after the event has stopped (+0x44).
            self.stage = Stage::After;
            self.t = 0.0;
        }
        loop {
            match self.stage {
                Stage::Attack if self.t >= o.attack => {
                    self.t -= o.attack;
                    self.stage = Stage::Hold;
                }
                Stage::After if self.t >= o.hold => {
                    self.t -= o.hold;
                    self.stage = Stage::Release;
                }
                Stage::Release if self.t >= o.release => return None,
                _ => break,
            }
        }
        Some(match self.stage {
            Stage::Attack => 1.0 - (1.0 - o.gain) * self.t / o.attack.max(f32::EPSILON),
            Stage::Hold | Stage::After => o.gain,
            Stage::Release => o.gain + (1.0 - o.gain) * self.t / o.release.max(f32::EPSILON),
        })
    }
}

/// What ducks: an engine event by its path, or a voice of a line or the stinger by its own key.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Source {
    Engine(&'static str),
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

/// The ducks running, by their source, each with its envelopes.
#[derive(Resource, Default)]
pub struct Ducking {
    running: HashMap<Source, (bool, Vec<Envelope>)>,
}

pub struct DuckingPlugin;

impl Plugin for DuckingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Ducking>()
            .init_resource::<DuckingVoices>()
            .add_systems(Update, duck.after(crate::audio::music::MusicSystems));
    }
}

/// The game modes' ducking events (0x005BD220's tables): which is on in which mode.
fn engine_events(mode: GameMode, paused: bool, track: Option<&str>) -> Vec<&'static str> {
    let mut on = Vec::new();
    if mode.is_dialog_or_cutscene() {
        on.push("audio_categories/ducking/OnCutscene");
    }
    if mode == GameMode::Loading {
        on.push("audio_categories/ducking/OnGameloading");
    }
    if paused
        && matches!(
            mode,
            GameMode::Explore | GameMode::Combat | GameMode::Dead | GameMode::Dialog | GameMode::Cutscene
        )
    {
        on.push("audio_categories/ducking/OnGamePause");
    }
    // The track's names compared exactly (0x00AFEBD8, 0x00AFED3C).
    match track {
        Some("main") => on.push("audio_categories/ducking/OnExploreMusic"),
        Some("combat") => on.push("audio_categories/ducking/OnCombatMusic"),
        _ => {}
    }
    on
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
) {
    let _phase = daolib_sys::profile::phase("sys ducking::duck");
    let dt = time.delta_secs();
    let mode = world.0.interface.game_mode;
    let mut on: Vec<(Source, Option<EventRef>)> = Vec::new();
    for path in engine_events(mode, virtual_time.is_paused(), music.sounding_track(&mixer)) {
        on.push((Source::Engine(path), None));
    }
    for (entity, clip) in &voices {
        let source = Source::Voice(entity);
        // A line's own event (`<bank>/VO/<strref>_m`), looked up once, as it starts.
        let event = if ducking.running.contains_key(&source) {
            None
        } else {
            clip.0
                .trim_end_matches(".wav")
                .split_once('/')
                .and_then(|(bank, line)| mixer.bank.event(&format!("{bank}/VO/{line}")))
        };
        on.push((source, event));
    }
    played.0.retain(|(v, _)| mixer.alive(*v));
    for (v, event) in &played.0 {
        on.push((Source::Event(*v), Some(event.clone())));
    }
    for (source, event) in &on {
        if ducking.running.get(source).is_some_and(|(playing, _)| *playing) {
            continue;
        }
        // Started (again): its orders from its event, the attack from 0 (0x005B9170 → 0x005B6240).
        let event = event.clone().or_else(|| match source {
            Source::Engine(path) => mixer.bank.event(path),
            _ => None,
        });
        let envelopes: Vec<Envelope> = match (event, ducking.running.remove(source)) {
            (Some(e), _) => orders(&e).into_iter().map(Envelope::new).collect(),
            (None, Some((_, old))) => old.into_iter().map(|e| Envelope::new(e.order)).collect(),
            (None, None) => Vec::new(),
        };
        if !envelopes.is_empty() {
            debug!("ducking: {source:?} on, {} orders", envelopes.len());
        }
        ducking.running.insert(source.clone(), (true, envelopes));
    }
    let mut gains: std::collections::HashMap<String, f32> = std::collections::HashMap::new();
    ducking.running.retain(|source, (playing, envelopes)| {
        *playing = on.iter().any(|(s, _)| s == source);
        let still = *playing;
        envelopes.retain_mut(|e| match e.step(dt, still) {
            Some(g) => {
                let slot = gains.entry(e.order.category.clone()).or_insert(1.0);
                *slot = slot.min(g);
                true
            }
            None => false,
        });
        still || !envelopes.is_empty()
    });
    mixer.ducks = gains;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_order_reads_as_the_engine_parses_it() {
        let o = parse("#duck:music, 1000,0,2000,-6").unwrap();
        assert_eq!(o.category, "music");
        assert!((o.attack - 1.0).abs() < 1e-6 && o.hold == 0.0 && (o.release - 2.0).abs() < 1e-6);
        assert!((o.gain - 0.501_187).abs() < 1e-4);
        assert_eq!(parse("#duck:ambient,500,0,1000,-60").unwrap().gain, 0.0);
        assert_eq!(parse("#duck:ambient,500,0,1000,0").unwrap().gain, 1.0);
        assert!(parse("#music:bhm_mage_end").is_none());
    }

    #[test]
    fn a_duck_attacks_holds_while_playing_then_after_its_hold_releases() {
        let mut e = Envelope::new(parse("#duck:music,1000,500,1000,-60").unwrap());
        assert!((e.step(0.5, true).unwrap() - 0.5).abs() < 1e-5);
        assert_eq!(e.step(1.0, true), Some(0.0));
        assert_eq!(e.step(10.0, true), Some(0.0));
        // Stopped: the hold counts from now, then the release.
        assert_eq!(e.step(0.25, false), Some(0.0));
        assert_eq!(e.step(0.25, false), Some(0.0));
        assert!((e.step(0.5, false).unwrap() - 0.25).abs() < 1e-5);
        assert_eq!(e.step(0.8, false), None);
    }

    #[test]
    fn the_modes_choose_the_engine_events() {
        assert_eq!(
            engine_events(GameMode::Dialog, false, None),
            vec!["audio_categories/ducking/OnCutscene"]
        );
        assert!(engine_events(GameMode::Explore, true, Some("main")).contains(&"audio_categories/ducking/OnGamePause"));
        assert!(engine_events(GameMode::Gui, true, None).is_empty());
        assert_eq!(
            engine_events(GameMode::Combat, false, Some("combat")),
            vec!["audio_categories/ducking/OnCombatMusic"]
        );
        assert!(engine_events(GameMode::Explore, false, Some("bhm_jowan_mage")).is_empty());
    }
}
