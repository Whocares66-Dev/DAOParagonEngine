//! An area's ambient sound (#30): its sound objects, the `SoundList` of the `.are` and of its sounds
//! regions (trigger Type 4), as the engine plays them (DAOLib dev/AUDIO.md, "Ambience", Q5 and Q7,
//! lib-agent-2's reading).
//!
//! A sound object is an FMOD event placed in the world. The engine starts the event of every active
//! object as the area is entered and leaves the distance to FMOD (its rolloff, its virtual
//! voices); with 64 real channels a machine cannot do that and neither need Paragon: an object is
//! played while the listener is within the event's farthest distance (times the object's
//! `MaxDistanceMult`) and stopped beyond it, which sounds the same and keeps the voices to the
//! few near. The object's own fields change the event as the engine changes it when
//! `MaxDistanceMult` is above 0: volume times 10^(Volume/20) (Volume 0 or less), pitch added,
//! fade-in and fade-out replaced, both distances times the multiplier. A sounds region's sounds
//! are heard from the listener's own place while it is inside the region and from the nearest
//! point of its outline otherwise (the pannable object's tick, 0x007C2EE0).
//!
//! Each object keeps the reverb preset of its place ([`reverb_preset_at`]), as the engine's does (0x007C2122, object
//! +0x460). Nothing sounds it yet: the reverb itself is FMOD's, its channel groups and DSP, with the area's three presets
//! at +0x414 on groups 1 to 3 (SetReverbPresets 0x005C37F0; DAOLib dev/AUDIO.md). A voice whose object is `Occludable` is
//! tested against the geometry (occlusion.rs).
//!
//! Not done: cones, the reverb's sound, priorities (the engine never gives them to FMOD).

use crate::audio::mixer::{Listener, Mixer, Spatial, VoiceId, VoiceSpec};
use crate::audio::soundbank::{EventRef, Part, Repeat, parts, rand};
use bevy::prelude::*;
use daolib_sys::AreaSound;

/// The most objects sounding at once.
const MAX_PLAYING: usize = 28;

struct Run {
    part: Part,
    voice: Option<VoiceId>,
    next_at: Option<f32>,
    last_entry: Option<usize>,
    done: bool,
}

struct Object {
    sound: AreaSound,
    event: Option<EventRef>,
    /// A sounds region's outline.
    region: Option<Vec<Vec2>>,
    /// The reverb preset of its place.
    reverb: String,
    runs: Vec<Run>,
}

impl Object {
    fn playing(&self) -> bool {
        !self.runs.is_empty()
    }

    /// Where the object is heard from, the game's space (Z up).
    fn heard_from(&self, listener: &Listener) -> Vec3 {
        let Some(outline) = &self.region else {
            return Vec3::from_array(self.sound.at);
        };
        let here = listener.at.truncate();
        if inside(here, outline) {
            return listener.at;
        }
        let mut best = (f32::MAX, here);
        for i in 0..outline.len() {
            let (a, b) = (outline[i], outline[(i + 1) % outline.len()]);
            let ab = b - a;
            let t = if ab.length_squared() > 0.0 {
                ((here - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let p = a + ab * t;
            let d = p.distance_squared(here);
            if d < best.0 {
                best = (d, p);
            }
        }
        best.1.extend(listener.at.z)
    }

    /// The farthest the event is heard, metres.
    fn range(&self) -> f32 {
        let Some(e) = &self.event else { return 0.0 };
        let mult = if self.sound.max_distance_mult > 0.0 {
            self.sound.max_distance_mult
        } else {
            1.0
        };
        e.event().max_distance * mult
    }
}

fn inside(p: Vec2, outline: &[Vec2]) -> bool {
    let mut odd = false;
    let n = outline.len();
    for i in 0..n {
        let (a, b) = (outline[i], outline[(i + n - 1) % n]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            odd = !odd;
        }
    }
    odd
}

/// The reverb preset of a point (CCArea::GetReverbPresetAtPoint 0x0067DCB0): of the triggers that hold one (their cast,
/// slot 0x1D4: CCTriggerAudioReverb, kind 3, and CCTriggerAudioVolume, kind 4) whose shape holds the point, the one whose
/// bounding box has the smallest area, the first of equals and only below 9999999; else the area's own.
pub fn reverb_preset_at<'a>(
    own: &'a str,
    triggers: impl IntoIterator<Item = (i32, &'a [Vec2], &'a str)>,
    point: Vec2,
) -> &'a str {
    let mut smallest = 9_999_999.0_f32;
    let mut preset = own;
    for (kind, outline, reverb) in triggers {
        if !matches!(kind, 3 | 4) || !inside(point, outline) {
            continue;
        }
        let (min, max) = outline
            .iter()
            .fold((Vec2::MAX, Vec2::MIN), |(a, b), p| (a.min(*p), b.max(*p)));
        let size = (max.x - min.x) * (max.y - min.y);
        if size < smallest {
            smallest = size;
            preset = reverb;
        }
    }
    preset
}

/// An area's sound objects and what they play.
#[derive(Resource, Default)]
pub struct Ambience {
    objects: Vec<Object>,
    clock: f32,
}

impl Ambience {
    pub fn playing(&self) -> usize {
        self.objects.iter().filter(|o| o.playing()).count()
    }

    /// The scripts' PlaySoundObject, StopSoundObject and ActivateSoundByTag (the script crate's `StartObject` and
    /// `StopObject`): the objects of the tag sound (while the listener is in range) or not. A rough pass: the engine
    /// starts or stops the object's event and keeps its Active flag apart (DAOLib dev/script_commands/sounds.md); here
    /// both are the one flag (inferred).
    pub fn set_active(&mut self, tag: &str, active: bool) -> usize {
        let mut n = 0;
        for o in self
            .objects
            .iter_mut()
            .filter(|o| o.sound.tag.eq_ignore_ascii_case(tag))
        {
            o.sound.active = active;
            n += 1;
        }
        n
    }
}

pub struct AmbiencePlugin;

impl Plugin for AmbiencePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Ambience>()
            .add_systems(Update, (area_sounds, play_sounds).chain());
    }
}

/// The area shown sets its sound objects (and ends those of the one left).
fn area_sounds(shown: Res<crate::world::level::AreaToShow>, mut ambience: ResMut<Ambience>, mut mixer: ResMut<Mixer>) {
    let _phase = daolib_sys::profile::phase("sys ambience::area_sounds");
    if !shown.is_changed() {
        return;
    }
    let Some(area) = &shown.0 else { return };
    for o in ambience.objects.drain(..) {
        for r in o.runs {
            if let Some(v) = r.voice {
                // The area's teardown stops an object and deletes its instance at once, which cuts the fade (INFERRED, #169).
                mixer.stop(v);
            }
        }
    }
    let mut objects = Vec::new();
    let mut add = |sound: &AreaSound, region: Option<Vec<Vec2>>| {
        let event = (!sound.event.is_empty())
            .then(|| mixer.bank.event(&sound.event))
            .flatten();
        if event.is_none() && !sound.event.is_empty() {
            warn!("ambience: no event {}", sound.event);
        }
        let reverb = reverb_preset_at(
            &area.reverb_preset,
            area.triggers
                .iter()
                .map(|t| (t.kind, t.outline.as_slice(), t.reverb.as_str())),
            Vec2::new(sound.at[0], sound.at[1]),
        )
        .to_owned();
        objects.push(Object {
            sound: sound.clone(),
            event,
            region,
            reverb,
            runs: Vec::new(),
        });
    };
    for s in &area.sounds {
        add(s, None);
    }
    for t in area.triggers.iter().filter(|t| t.kind == 4) {
        for s in &t.sounds {
            add(s, Some(t.outline.clone()));
        }
    }
    info!(
        "ambience: area {} (reverb {:?}) has {} sound objects ({} in its sounds regions, in {} reverb regions, {} under another preset), {} with an event",
        area.tag,
        area.reverb_preset,
        objects.len(),
        objects.iter().filter(|o| o.region.is_some()).count(),
        area.triggers.iter().filter(|t| !t.reverb.is_empty()).count(),
        objects.iter().filter(|o| o.reverb != area.reverb_preset).count(),
        objects.iter().filter(|o| o.event.is_some()).count()
    );
    ambience.objects = objects;
}

fn play_sounds(time: Res<Time>, listener: Res<Listener>, mut ambience: ResMut<Ambience>, mut mixer: ResMut<Mixer>) {
    let _phase = daolib_sys::profile::phase("sys ambience::play_sounds");
    if !listener.placed {
        return;
    }
    ambience.clock += time.delta_secs();
    let now = ambience.clock;
    let mut playing = ambience.playing();
    for o in &mut ambience.objects {
        let Some(event) = o.event.clone() else { continue };
        let at = o.heard_from(&listener);
        let d = at.distance(listener.at);
        let near = o.sound.active && d < o.range();
        if !near {
            if o.playing() {
                for r in o.runs.drain(..) {
                    if let Some(v) = r.voice {
                        mixer.stop_event(v);
                    }
                }
                playing -= 1;
            }
            continue;
        }
        if !o.playing() {
            if playing >= MAX_PLAYING {
                continue;
            }
            let ps = parts(&event, &[]);
            if ps.is_empty() {
                continue;
            }
            playing += 1;
            o.runs = ps
                .into_iter()
                .map(|part| Run {
                    part,
                    voice: None,
                    next_at: None,
                    last_entry: None,
                    done: false,
                })
                .collect();
        }
        let mult = o.sound.max_distance_mult;
        let range = o.range();
        let (min, max) = if mult > 0.0 {
            (event.event().min_distance * mult, range)
        } else {
            (event.event().min_distance, range)
        };
        for r in &mut o.runs {
            if let Some(v) = r.voice {
                if mixer.alive(v) {
                    mixer.set_at(v, at);
                    continue;
                }
                r.voice = None;
                if let Repeat::Spawn { min_ms, max_ms } = r.part.repeat {
                    let wait = min_ms as f32 + rand() * (max_ms.saturating_sub(min_ms)) as f32;
                    r.next_at = Some(now + wait / 1000.0);
                } else if r.part.repeat == Repeat::Once {
                    r.done = true;
                }
            }
            if r.done || r.next_at.is_some_and(|t| now < t) {
                continue;
            }
            let Some(i) = r.part.pick(r.last_entry) else {
                r.done = true;
                continue;
            };
            r.last_entry = Some(i);
            let (wave, _, file) = &r.part.entries[i];
            let mut gain = r.part.gain;
            let mut pitch = r.part.pitch;
            let mut fade_in = event.event().fade_in_ms as f32 / 1000.0;
            let mut fade_out = event.event().fade_out_ms as f32 / 1000.0;
            if mult > 0.0 {
                if o.sound.volume <= 0.0 {
                    let f = 10f32.powf(o.sound.volume / 20.0);
                    gain *= if f < 0.001 { 0.0 } else { f };
                }
                pitch += o.sound.pitch;
                fade_in = o.sound.fade_in_ms as f32 / 1000.0;
                fade_out = o.sound.fade_out_ms as f32 / 1000.0;
            }
            let mut spec = VoiceSpec::new(format!("ambient {} [{file}]", event.path()), wave.clone(), gain);
            spec.pitch = pitch;
            spec.category = event.event().category.to_ascii_lowercase();
            spec.fade_out = fade_out.max(crate::audio::mixer::MIN_FADE_OUT);
            spec.looping = r.part.repeat == Repeat::Loop;
            spec.fade_in = fade_in;
            spec.spatial = Some(Spatial {
                at,
                min,
                max,
                envelope: r.part.distance_envelope().cloned(),
                occludable: o.sound.occludable,
            });
            r.voice = Some(mixer.play(spec));
            r.next_at = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(at: f32, half: f32) -> Vec<Vec2> {
        vec![
            Vec2::new(at - half, -half),
            Vec2::new(at + half, -half),
            Vec2::new(at + half, half),
            Vec2::new(at - half, half),
        ]
    }

    #[test]
    fn a_point_takes_the_smallest_reverb_region_that_holds_it_else_the_areas() {
        let (big, small, music) = (square(0.0, 10.0), square(0.0, 2.0), square(0.0, 1.0));
        let triggers = || {
            [
                (3, big.as_slice(), "hall"),
                (4, small.as_slice(), "closet"),
                // A music region has no preset to give, however small.
                (5, music.as_slice(), "music"),
            ]
        };
        assert_eq!(reverb_preset_at("own", triggers(), Vec2::ZERO), "closet");
        assert_eq!(reverb_preset_at("own", triggers(), Vec2::new(5.0, 0.0)), "hall");
        assert_eq!(reverb_preset_at("own", triggers(), Vec2::new(50.0, 0.0)), "own");
    }
}
