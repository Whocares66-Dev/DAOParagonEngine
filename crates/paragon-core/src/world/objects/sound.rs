//! A sound object's own fields (`CCSoundObject`): whether it is on, whether it was asked to play, and whether it is in
//! the world. Only a sound object holds one (a component of its entity, [`World::sound`](crate::world::World::sound));
//! its event, positions and ranges are the audio host's, which reads these flags and hands the playing one back as its
//! tick changes it.

use crate::audio::sound_object::SoundObjectState;
use crate::world::state::object::ObjectType;

/// A sound object's three flags (`CCSoundObject`).
#[derive(Clone, Debug, PartialEq, Eq, bevy_ecs::component::Component)]
pub struct Sound {
    /// Active (+0x4A0): on as made (`CCSoundObject::CCSoundObject` 0x007C1F10, at 0x007C1FAE); the area's list and a
    /// save read it, ActivateSoundByTag (`SetActive` 0x007C2190) writes it, and the save keeps it.
    pub active: bool,
    /// Whether it was asked to play (+0x4A1): off as made (0x007C1FB5); PlaySoundObject (0x007C20F0) sets it,
    /// StopSoundObject (0x007C1FF0) clears it, and the audio host's tick writes it as it starts the sound. Neither load
    /// sets it.
    pub playing: bool,
    /// In the world (+0x4A2): off as made (0x007C1F10); the object's slot 0x140, `CCSoundObject::SetActive(unsigned
    /// char)` (0x007C2090, [`crate::world::World::sound_set_in_world`]), writes it: the area made current after a load
    /// puts each of its sound objects in (`CCArea::SetSoundsAndMusicActive` 0x0067C160,
    /// [`crate::world::World::set_area_sounds_in_world`]), the load's reset and a script's SetObjectActive(FALSE) take
    /// one out. Not saved (`SaveToStruct` 0x007C2970 has no field of it). The object holds an event instance (+0x440)
    /// while it is in, the audio host making the event with it.
    pub in_world: bool,
}

impl Default for Sound {
    fn default() -> Self {
        Self {
            active: true,
            playing: false,
            in_world: false,
        }
    }
}

crate::record! { Sound {
    active: Flag;
    playing: Flag;
    in_world: Flag;
} }

impl Sound {
    /// Its flags as the sound object's rules read them ([`crate::audio::sound_object`]): an event instance held while
    /// it is in the world.
    fn state(&self) -> SoundObjectState {
        SoundObjectState {
            active: self.active,
            playing: self.playing,
            in_world: self.in_world,
            has_instance: self.in_world,
        }
    }
}

impl crate::world::World {
    /// A sound object's flags (`CCSoundObject`'s), the part of the object of id `id`: none for an id naming no object
    /// and for an object of another kind.
    pub fn sound(&self, id: u32) -> Option<&Sound> {
        self.part(id)
    }

    /// [`Self::sound`], to change it: the part is marked changed, not the object.
    pub fn sound_mut(&mut self, id: u32) -> Option<&mut Sound> {
        self.part_mut(id)
    }

    /// A sound object's slot 0x140, `CCSoundObject::SetActive(unsigned char)` (0x007C2090), the in-world setter
    /// ([`SoundObjectState::set_in_world`]): the flag stored; out, the object stopped (its playing flag cleared where
    /// it had an instance, `Stop` 0x007C1FF0) and its instance deleted; in, its instance made where it had none. It
    /// never calls `CCObject::SetActive` (0x00698CD0): the object's active byte (+0x2C5), its scene and its commands
    /// are left as they are, and Active (+0x4A0) too. Whether `id` is a sound object.
    pub fn sound_set_in_world(&mut self, id: u32, in_world: bool) -> bool {
        let Some(sound) = self.sound_mut(id) else {
            return false;
        };
        let mut state = sound.state();
        state.set_in_world(in_world);
        (sound.playing, sound.in_world) = (state.playing, state.in_world);
        true
    }

    /// `CCArea::SetSoundsAndMusicActive` (0x0067C160), its sound objects' part: each sound object of the area's list
    /// given its in-world setter ([`Self::sound_set_in_world`], slot 0x140 at 0x0067C1D2) with `in_world`. The load's
    /// end puts the area made current in (`GameModeLoading`, the call with 1 after the load's events have run), the
    /// load's reset takes the old area out (with 0); the music's part is the audio host's.
    pub fn set_area_sounds_in_world(&mut self, area: u32, in_world: bool) {
        if self.get(area).is_none_or(|o| o.kind != ObjectType::Area) {
            return;
        }
        let sounds: Vec<u32> = self
            .ids()
            .into_iter()
            .filter(|&id| {
                self.get(id).is_some_and(|o| o.kind == ObjectType::Sound)
                    && self.place(id).is_some_and(|p| p.area == area)
            })
            .collect();
        for id in sounds {
            self.sound_set_in_world(id, in_world);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::math::Vec3;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// The in-world flag of each object, in the order given.
    fn in_world(w: &World, ids: &[u32]) -> Vec<bool> {
        ids.iter()
            .map(|&id| w.sound(id).expect("a sound object").in_world)
            .collect()
    }

    /// A sound object shall be made out of the world; when its area is put in the world, each sound object of that area
    /// and no other shall be in it, and when the area is taken out, each shall be out and stopped, its Active and the
    /// object's active byte left as they were. [`CCSoundObject::CCSoundObject` 0x007C1F10 (+0x4A2 0);
    /// `CCArea::SetSoundsAndMusicActive` 0x0067C160: slot 0x140 at 0x0067C1D2; `CCSoundObject::SetActive(unsigned
    /// char)` 0x007C2090, `Stop` 0x007C1FF0]
    #[test]
    fn set_sounds_and_music_active_0x0067c160_puts_the_areas_sound_objects_in_and_out() {
        let (mut w, area) = crate::test_support::world();
        let other = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let here = w.add(ObjectType::Sound, "fire", "", area, Vec3::ZERO);
        let away = w.add(ObjectType::Sound, "fire", "", other, Vec3::ZERO);
        assert_eq!(in_world(&w, &[here, away]), [false, false], "made out of the world");
        w.set_area_sounds_in_world(area, true);
        assert_eq!(in_world(&w, &[here, away]), [true, false], "the area's alone");
        w.sound_mut(here).unwrap().playing = true;
        w.set_area_sounds_in_world(area, false);
        let sound = w.sound(here).unwrap();
        assert_eq!((sound.in_world, sound.playing, sound.active), (false, false, true));
        assert!(
            w.activity(here).unwrap().active,
            "the active byte is not the in-world setter's"
        );
    }

    /// When a sound object out of the world is put out again, its playing flag shall be left as it is: it has no
    /// instance to stop. [`CCSoundObject::Stop` 0x007C1FF0: the test of +0x440]
    #[test]
    fn set_active_0x007c2090_out_of_the_world_stops_nothing_without_an_instance() {
        let (mut w, area) = crate::test_support::world();
        let o = w.add(ObjectType::Sound, "fire", "", area, Vec3::ZERO);
        w.sound_mut(o).unwrap().playing = true;
        assert!(w.sound_set_in_world(o, false));
        assert_eq!(w.sound(o).map(|s| (s.in_world, s.playing)), Some((false, true)));
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        assert!(!w.sound_set_in_world(c, false), "not a sound object");
    }

    /// When a sound object is made, it shall hold `active = true`, `playing = false`, and `in_world = false`, expose
    /// its three flag records, and `World::sound` shall answer `None` for any non-sound object.
    /// [`CCSoundObject::CCSoundObject` 0x007C1F10: 0x007C1FAE, 0x007C1FB5, 0x007C1FC8;
    /// `CClientExoApp::GetSoundObjectById` 0x005D59B0]
    #[test]
    fn sound_constructor_0x007c1f10_and_records_hold_default_flags() {
        use super::Sound;
        use crate::scripting::value::OBJECT_INVALID;
        use crate::world::state::record::{Value, get, set};

        let (mut w, area) = crate::test_support::world();
        let s = w.add(ObjectType::Sound, "amb", "", area, Vec3::ZERO);
        let wp = w.add(ObjectType::Waypoint, "wp", "", area, Vec3::ZERO);

        let default_sound = Sound {
            active: true,
            playing: false,
            in_world: false,
        };
        assert_eq!(w.sound(s), Some(&default_sound));
        assert!(w.sound(wp).is_none());
        assert!(w.sound_mut(wp).is_none());
        assert!(w.sound(OBJECT_INVALID).is_none());

        let s_mut = w.sound_mut(s).unwrap();
        assert!(set(s_mut, "active", Value::Flag(false)));
        assert!(set(s_mut, "playing", Value::Flag(true)));
        assert!(set(s_mut, "in_world", Value::Flag(true)));
        assert_eq!(get(s_mut, "active"), Some(Value::Flag(false)));
        assert_eq!(get(s_mut, "playing"), Some(Value::Flag(true)));
        assert_eq!(get(s_mut, "in_world"), Some(Value::Flag(true)));
    }

    /// When `AIUpdate` ticks a sound object, it shall start playing iff `active && !playing && in_world` outside
    /// `GameMode::Loading` (9); `SetActive(unsigned char)` and `SetActive(bool)` keep `in_world` and `active`
    /// independent. [`CCSoundObject::AIUpdate` 0x007C2150: 0x007C2153..0x007C217B; `CCSoundObject::SetActive(unsigned
    /// char)` 0x007C2090; `CCSoundObject::SetActive(bool)` 0x007C2190]
    #[test]
    fn sound_ai_update_0x007c2150_plays_only_when_active_in_world_not_playing_and_not_loading() {
        use crate::audio::sound_object::{ActiveOrder, InWorldOrder, SoundObjectState};
        use crate::gui::GameMode;

        let mut state = SoundObjectState::default();
        assert!(!state.ai_update_plays(GameMode::Explore), "not active or in_world");
        assert_eq!(state.set_active(true), Some(ActiveOrder::Play));
        assert!(!state.playing, "no instance yet");
        assert!(!state.ai_update_plays(GameMode::Explore), "not in_world");

        assert_eq!(state.set_in_world(true), InWorldOrder::MakeEvent);
        state.has_instance = true;
        assert!(state.ai_update_plays(GameMode::Explore));
        assert!(state.ai_update_plays(GameMode::Combat));
        assert!(!state.ai_update_plays(GameMode::Loading), "mode 9 suppresses play");

        assert!(state.play_sound_object());
        assert!(state.playing);
        assert!(!state.ai_update_plays(GameMode::Explore), "already playing");

        // Same-value SetActive(true) is a no-op; SetActive(false) stops playing while leaving in_world = true.
        assert_eq!(state.set_active(true), None);
        assert_eq!(state.set_active(false), Some(ActiveOrder::Stop));
        assert!(!state.active && !state.playing && state.in_world && state.has_instance);
    }

    /// When scripts activate, play, or stop sound objects, `ActivateSoundByTag` shall toggle `active` and `playing` and
    /// emit `ActivateObject` only for matching sound objects in the controlled creature's area on state change,
    /// `PlaySoundObject` and `StopSoundObject` shall write `playing` without touching `active`, and
    /// `set_area_sounds_in_world` shall ignore invalid/non-area IDs. [`ScriptCommand::ACTIVATE_SOUND_BY_TAG` 0x0065D0C0 ->
    /// `CCArea::ActivateSoundByTag` 0x0067C230 -> `CCSoundObject::SetActive` 0x007C2190; `ScriptCommand::SOUNDOBJECTPLAY`
    /// 0x0065BD40 -> `Play` 0x007C20F0; `ScriptCommand::SOUNDOBJECTSTOP` 0x0065BD90 -> `Stop` 0x007C1FF0;
    /// `CCArea::SetSoundsAndMusicActive` 0x0067C160]
    #[test]
    fn sound_activation_0x0065d0c0_0x0065bd40_0x0065bd90_controls_play_and_active_by_area_and_tag() {
        use crate::gui::sound::SoundRequest;
        use crate::scripting::commands::names::{ACTIVATE_SOUND_BY_TAG, PLAY_SOUND_OBJECT, STOP_SOUND_OBJECT};
        use crate::scripting::value::{OBJECT_INVALID, Value};
        use crate::test_support::call;
        use crate::world::area::{SoundObject, add_sound};

        let (mut w, area) = crate::test_support::world();
        let other = w.add(ObjectType::Area, "other", "other", w.module(), Vec3::ZERO);
        let hero = w.hero();
        let here = add_sound(
            &mut w,
            area,
            SoundObject {
                id: None,
                tag: "torch",
                at: Vec3::ZERO,
                turn: crate::math::Quat::IDENTITY,
                active: true,
            },
        );
        let away = add_sound(
            &mut w,
            other,
            SoundObject {
                id: None,
                tag: "torch",
                at: Vec3::ZERO,
                turn: crate::math::Quat::IDENTITY,
                active: true,
            },
        );
        let unplaced = add_sound(
            &mut w,
            OBJECT_INVALID,
            SoundObject {
                id: None,
                tag: "torch",
                at: Vec3::ZERO,
                turn: crate::math::Quat::IDENTITY,
                active: true,
            },
        );
        w.add(ObjectType::Placeable, "torch", "", area, Vec3::ZERO);

        // set_area_sounds_in_world ignores OBJECT_INVALID or non-area IDs.
        w.set_area_sounds_in_world(OBJECT_INVALID, true);
        w.set_area_sounds_in_world(hero, true);
        assert!(!w.sound(unplaced).unwrap().in_world);

        // ActivateSoundByTag("torch", 0) twice: only `here` changes once.
        call(
            &mut w,
            hero,
            ACTIVATE_SOUND_BY_TAG,
            &[Value::String("torch".into()), Value::Int(0)],
        );
        call(
            &mut w,
            hero,
            ACTIVATE_SOUND_BY_TAG,
            &[Value::String("torch".into()), Value::Int(0)],
        );
        assert_eq!(w.sound(here).map(|s| (s.active, s.playing)), Some((false, false)));
        assert_eq!(w.sound(away).map(|s| s.active), Some(true), "other area untouched");

        // PlaySoundObject sets playing without setting active; StopSoundObject clears playing without clearing active.
        call(&mut w, hero, PLAY_SOUND_OBJECT, &[Value::Object(here)]);
        assert_eq!(w.sound(here).map(|s| (s.active, s.playing)), Some((false, true)));
        call(&mut w, hero, STOP_SOUND_OBJECT, &[Value::Object(here)]);
        assert_eq!(w.sound(here).map(|s| (s.active, s.playing)), Some((false, false)));

        // Re-activating via ActivateSoundByTag sets active + playing.
        call(
            &mut w,
            hero,
            ACTIVATE_SOUND_BY_TAG,
            &[Value::String("torch".into()), Value::Int(5)],
        );
        assert_eq!(w.sound(here).map(|s| (s.active, s.playing)), Some((true, true)));

        assert_eq!(
            w.told::<SoundRequest>(),
            [
                SoundRequest::ActivateObject {
                    object: here,
                    active: false,
                },
                SoundRequest::StartObject(here),
                SoundRequest::StopObject(here),
                SoundRequest::ActivateObject {
                    object: here,
                    active: true,
                },
            ]
        );
    }

    /// When a sound object builds its event properties or a music-volume trigger changes state, `CreateEventInstance`
    /// shall apply decibel volume/cone scaling (`10^(dB/20)` clamped to `0.0` at `<= 0.001`) only when
    /// `max_distance_mult > 0` and `dB <= 0`, `CCSoundObjectPannable` shall force `cone_outside_volume = 1.0`, and
    /// `SetMusicVolumeStateByTag` shall update matching music-volume triggers in the controlled area alone.
    /// [`CCSoundObject::CreateEventInstance` 0x007C23D0: 0x007C2593..0x007C26CC; `Audio::DecibelsToGain` 0x005B6110;
    /// `CCSoundObjectPannable::CreateEventInstance` 0x007C2750: 0x007C2778..0x007C2783;
    /// `ScriptCommand::SET_MUSIC_VOLUME_STATE_BY_TAG` 0x0065D1B0; `CCTriggerAudioMusicVolume::SetEnterState` 0x00799350]
    #[test]
    fn sound_volume_rules_0x007c23d0_0x005b6110_scale_decibels_cone_and_music_volume() {
        use crate::gui::sound::SoundRequest;
        use crate::scripting::commands::names::{SET_MUSIC_INTENSITY, SET_MUSIC_VOLUME_STATE_BY_TAG};
        use crate::scripting::value::Value;
        use crate::test_support::call;
        use crate::world::objects::trigger::{Trigger, TriggerClass};
        use paragon_audio::event_properties::{EventProperties, SoundObjectFields, decibels_to_gain};

        // DecibelsToGain (0x005B6110): 0 dB = 1.0, >0 dB clamped to 1.0, -6 dB ~= 0.501187, <= -60 dB = 0.0.
        assert_eq!(decibels_to_gain(0.0), 1.0);
        assert_eq!(decibels_to_gain(6.0), 1.0);
        assert!((decibels_to_gain(-6.0) - 0.501_187).abs() < 1e-5);
        assert_eq!(decibels_to_gain(-60.0), 0.0);

        let base_event = EventProperties {
            volume: 0.8,
            pitch: 1.0,
            fade_in_ms: 10,
            fade_out_ms: 20,
            min_distance: 2.0,
            max_distance: 10.0,
            cone_inside: 30.0,
            cone_outside: 60.0,
            cone_outside_volume: 0.5,
            custom_rolloff: false,
        };

        // max_distance_mult <= 0 skips property scaling completely (0x007C2593..0x007C25A0).
        let unscaled_fields = SoundObjectFields {
            volume_db: -6.0,
            pitch: 2.0,
            fade_in_ms: 500,
            fade_out_ms: 600,
            max_distance_mult: 0.0,
            cone_inside: 45.0,
            cone_outside: 90.0,
            cone_volume_db: -60.0,
        };
        let mut unscaled = base_event;
        unscaled.apply_object_fields_to_event(&unscaled_fields, false);
        assert_eq!(unscaled, base_event);

        // Positive volume_db or NaN is ignored (0x007C25C0..0x007C25CD); negative scales volume & cone_outside_volume.
        let mut scaled = base_event;
        scaled.apply_object_fields_to_event(
            &SoundObjectFields {
                volume_db: -20.0,
                pitch: 0.5,
                fade_in_ms: 100,
                fade_out_ms: 200,
                max_distance_mult: 2.5,
                cone_inside: 40.0,
                cone_outside: 80.0,
                cone_volume_db: -60.0,
            },
            false,
        );
        assert!((scaled.volume - 0.08).abs() < 1e-5);
        assert_eq!(scaled.cone_outside_volume, 0.0);
        assert_eq!(scaled.min_distance, 5.0);
        assert_eq!(scaled.max_distance, 25.0);
        assert_eq!(scaled.pitch, 1.5);

        // Positive/NaN volume_db leaves event volume unchanged; pannable forces cone_outside_volume = 1.0 (0x007C2778).
        let mut pannable = base_event;
        pannable.apply_object_fields_to_event(
            &SoundObjectFields {
                volume_db: 3.0,
                cone_volume_db: f32::NAN,
                max_distance_mult: 1.0,
                ..unscaled_fields
            },
            true,
        );
        assert_eq!(pannable.volume, base_event.volume);
        assert_eq!(pannable.cone_outside_volume, 1.0);

        // Music-volume trigger state & intensity commands scope to controlled area and music-volume class (0x0065D1B0).
        let (mut w, area) = crate::test_support::world();
        let other = w.add(ObjectType::Area, "other", "other", w.module(), Vec3::ZERO);
        let hero = w.hero();
        let music_here = w.add(ObjectType::Trigger, "mus", "", area, Vec3::ZERO);
        *w.trigger_mut(music_here).unwrap() = Trigger::made(5);
        let music_away = w.add(ObjectType::Trigger, "mus", "", other, Vec3::ZERO);
        *w.trigger_mut(music_away).unwrap() = Trigger::made(5);
        let plain_here = w.add(ObjectType::Trigger, "mus", "", area, Vec3::ZERO);

        call(
            &mut w,
            hero,
            SET_MUSIC_VOLUME_STATE_BY_TAG,
            &[Value::String("mus".into()), Value::Int(4)],
        );
        call(&mut w, hero, SET_MUSIC_INTENSITY, &[Value::Int(2)]);

        assert_eq!(
            w.trigger(music_here).unwrap().class,
            TriggerClass::MusicVolume(crate::world::objects::trigger::MusicVolume { enter_state: 4 })
        );
        assert_eq!(
            w.trigger(music_away).unwrap().class,
            TriggerClass::MusicVolume(crate::world::objects::trigger::MusicVolume { enter_state: 0 })
        );
        assert_eq!(w.trigger(plain_here).unwrap().class, TriggerClass::Plain);
        assert_eq!(
            w.told::<SoundRequest>(),
            [
                SoundRequest::MusicVolumeState {
                    trigger: music_here,
                    state: 4,
                },
                SoundRequest::MusicIntensity(2.0),
            ]
        );
    }
}
