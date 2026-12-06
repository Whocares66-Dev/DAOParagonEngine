//! `CCSoundObject`: a sound object's flags and its tick.

use crate::gui::GameMode;

// --- A sound object (CCSoundObject, 0x4B0 bytes) ---------------------------------------------------------------------

/// What the host does after [`SoundObjectState::set_in_world`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InWorldOrder {
    Nothing,
    /// The event is made (vtable +0x1C0, `CreateEventInstance` 0x007C23D0).
    MakeEvent,
    /// `StopSoundObject`, then the instance is deleted at once (which likely cuts the fade-out).
    StopAndDelete,
}

/// What the host does after [`SoundObjectState::set_active`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActiveOrder {
    /// `ForScript_PlaySoundObject`.
    Play,
    /// `ForScript_StopSoundObject`.
    Stop,
}

/// A sound object's flags: `Active` (+0x4A0, the template's and saved), playing (+0x4A1), in the world (+0x4A2), and
/// whether it holds an event instance (+0x440).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SoundObjectState {
    pub active: bool,
    pub playing: bool,
    pub in_world: bool,
    pub has_instance: bool,
}

impl SoundObjectState {
    /// The vtable +0x140 setter (0x007C2090; the ledger calls it `SetActive`, it sets the +0x4A2 flag): the area's load
    /// ends with it true for every sound object (0x0067C160), its teardown with it false. True makes the event if
    /// there is none; false stops the object and deletes the instance.
    pub fn set_in_world(&mut self, in_world: bool) -> InWorldOrder {
        self.in_world = in_world;
        if in_world {
            if self.has_instance {
                return InWorldOrder::Nothing;
            }
            return InWorldOrder::MakeEvent;
        }
        // The stop that goes first clears the flag where there was an instance to stop (0x007C1FF0).
        self.stop_sound_object();
        self.has_instance = false;
        InWorldOrder::StopAndDelete
    }

    /// `ForScript_PlaySoundObject` (0x007C20F0): with an event instance, the playing flag (+0x4A1) is set and the event
    /// started (the host's, again if it plays: no check); without one, nothing. Active (+0x4A0) is left as it is, so a
    /// script's play does not save the object as on. Whether the host has an event to start.
    pub fn play_sound_object(&mut self) -> bool {
        if self.has_instance {
            self.playing = true;
        }
        self.has_instance
    }

    /// `ForScript_StopSoundObject` (0x007C1FF0): with an instance, the playing flag cleared and the event stopped;
    /// Active is left set, so the tick ([`Self::ai_update_plays`]) starts an active object again. The flag is a latch:
    /// nothing else clears it, not an event ending or going out of earshot (FMOD's own). Whether the host has an event
    /// to stop.
    pub fn stop_sound_object(&mut self) -> bool {
        if self.has_instance {
            self.playing = false;
        }
        self.has_instance
    }

    /// `CCSoundObject::SetActive` (0x007C2190): a changed value is kept and starts (`Play`) or stops (`Stop`) the
    /// object; the same value does nothing.
    pub fn set_active(&mut self, active: bool) -> Option<ActiveOrder> {
        if active == self.active {
            return None;
        }
        self.active = active;
        if active {
            self.play_sound_object();
            Some(ActiveOrder::Play)
        } else {
            self.stop_sound_object();
            Some(ActiveOrder::Stop)
        }
    }

    /// The tick (vtable +0x160, `AIUpdate` 0x007C2150): the object plays when it is active, not playing and in the
    /// world, unless the game is loading. No range test: distance is FMOD's.
    pub fn ai_update_plays(&self, mode: GameMode) -> bool {
        self.active && !self.playing && self.in_world && mode != GameMode::Loading
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::tests_support::startable;

    /// A sound object of these flags: Active, playing, in the world, holding an instance.
    fn flags(active: bool, playing: bool, in_world: bool, has_instance: bool) -> SoundObjectState {
        SoundObjectState {
            active,
            playing,
            in_world,
            has_instance,
        }
    }

    // AIUpdate 0x007C2150 and the two setters: a sound plays once active and in the world, never while loading.
    #[test]
    fn a_sound_object_plays_when_active_and_in_the_world_but_not_while_loading() {
        let mut s = SoundObjectState::default();
        assert_eq!(s.set_in_world(true), InWorldOrder::MakeEvent);
        assert!(!s.ai_update_plays(GameMode::Explore), "not active");
        assert_eq!(s.set_active(true), Some(ActiveOrder::Play));
        assert_eq!(s.set_active(true), None);
        assert!(s.ai_update_plays(GameMode::Explore));
        assert!(!s.ai_update_plays(GameMode::Loading));
        s.playing = true;
        assert!(!s.ai_update_plays(GameMode::Explore));
        s.has_instance = true;
        assert_eq!(s.set_in_world(false), InWorldOrder::StopAndDelete);
        assert!(!s.has_instance);
    }

    // ReadFields 0x007C21C0 reads Active with the object's own Active as the default (0x007C21FF) and hands it to
    // SetActive (0x007C2221). A new object is active and not playing, with no event yet (constructor 0x007C1F10: +0x4A0
    // = 1 at 0x007C1FAE, +0x4A1 = 0): an Active of 1 (or none) changes nothing, an Active of 0 leaves it inactive and
    // not playing, and the area's tick then starts only the active one.
    #[test]
    fn reading_active_into_a_new_sound_object_plays_nothing_and_inactive_stays_silent() {
        let mut on = flags(true, false, false, false);
        assert_eq!(on.set_active(true), None);
        assert_eq!((on.active, on.playing), (true, false));
        let mut off = on;
        assert_eq!(off.set_active(false), Some(ActiveOrder::Stop));
        assert_eq!((off.active, off.playing), (false, false));
        for s in [&mut on, &mut off] {
            assert_eq!(s.set_in_world(true), InWorldOrder::MakeEvent);
            s.has_instance = true;
        }
        assert!(on.ai_update_plays(GameMode::Explore));
        assert!(!off.ai_update_plays(GameMode::Explore));
    }

    // 0x007C2099: the in-world flag (+0x4A2) is stored before either branch, with or without an instance.
    // 0x007C20D0-0x007C20E1: in the world with no instance, the event is made (+0x1C0); 0x007C20D7: with an instance
    // already, nothing: no event, the flags and the instance kept.
    #[test]
    fn putting_a_sound_object_in_the_world_makes_its_event_only_without_an_instance() {
        for has_instance in [false, true] {
            let mut s = flags(false, has_instance, false, has_instance);
            let order = [InWorldOrder::MakeEvent, InWorldOrder::Nothing][usize::from(has_instance)];
            assert_eq!(s.set_in_world(true), order);
            assert!(s.in_world);
            assert_eq!((s.has_instance, s.playing), (has_instance, has_instance));
            s.set_in_world(false);
            assert!(!s.in_world);
        }
    }

    // 0x007C20A2 calls StopSoundObject 0x007C1FF0: the playing flag cleared only where there is an instance.
    // 0x007C20B3-0x007C20C1: the instance is destroyed and cleared, so the next entry into the world makes a new event.
    #[test]
    fn taking_a_sound_object_out_of_the_world_stops_it_and_deletes_its_instance() {
        let mut s = flags(false, true, true, true);
        assert_eq!(s.set_in_world(false), InWorldOrder::StopAndDelete);
        assert!(!s.playing && !s.has_instance);
        assert_eq!(s.set_in_world(true), InWorldOrder::MakeEvent);
        let mut s = flags(false, true, true, false);
        s.set_in_world(false);
        assert!(s.playing, "no instance: the stop leaves the flag");
    }

    // 0x007C2090 never writes Active (+0x4A0): after out and back in, an active object not playing is started by the
    // tick (AIUpdate 0x007C2150).
    #[test]
    fn the_in_world_setter_leaves_active_so_the_tick_starts_the_object_again() {
        let mut s = SoundObjectState {
            playing: true,
            ..startable()
        };
        s.set_in_world(false);
        assert!(s.active);
        assert!(!s.ai_update_plays(GameMode::Explore), "out of the world");
        s.set_in_world(true);
        s.has_instance = true;
        assert!(s.active);
        assert!(s.ai_update_plays(GameMode::Explore));
    }

    // 0x007C215A: an object not Active is never started; 0x007C216C: an object out of the world is not started;
    // 0x007C2173: only the mode 9, Loading, holds the tick back; every other mode lets it start the object.
    #[test]
    fn the_sound_object_tick_starts_an_active_object_in_the_world_outside_a_load() {
        let (inactive, away) = (flags(false, false, true, true), flags(true, false, false, true));
        assert!(!inactive.ai_update_plays(GameMode::Explore));
        assert!(!inactive.ai_update_plays(GameMode::Combat));
        assert!(!away.ai_update_plays(GameMode::Explore));
        let s = startable();
        assert!(!s.ai_update_plays(GameMode::Loading));
        for mode in [
            GameMode::Invalid,
            GameMode::Explore,
            GameMode::Combat,
            GameMode::Dead,
            GameMode::Gui,
            GameMode::Dialog,
            GameMode::Cutscene,
            GameMode::FlyCam,
            GameMode::Fixed,
            GameMode::Pregame,
            GameMode::Movie,
            GameMode::CharGen,
            GameMode::PartyPicker,
        ] {
            assert!(s.ai_update_plays(mode), "{mode:?}");
        }
    }

    // 0x007C217B calls PlaySoundObject 0x007C20F0: with an instance the playing flag is set, so the next tick starts
    // nothing; without one nothing changes and the next tick tries again. Active and in-world stay.
    #[test]
    fn the_sound_object_ticks_start_is_the_scripts_play() {
        let mut s = startable();
        assert!(s.ai_update_plays(GameMode::Explore));
        assert!(s.play_sound_object());
        assert!(s.playing && s.active && s.in_world);
        assert!(!s.ai_update_plays(GameMode::Explore));
        let mut s = flags(true, false, true, false);
        assert!(s.ai_update_plays(GameMode::Explore));
        assert!(!s.play_sound_object());
        assert!(!s.playing && s.active && s.in_world);
        assert!(s.ai_update_plays(GameMode::Explore));
    }

    // 0x007C20F3: with no event instance (+0x440 null) the play jumps to the return: the playing flag is not written,
    // whether it was clear or set, and there is no event to start. 0x007C2104 and 0x007C213E: with an instance the
    // playing flag is set and the event started, with no test of the flag first, so a second play starts the event
    // again. 0x007C20F0 writes +0x4A1 alone, never Active (+0x4A0): an inactive object stays inactive, an active one
    // active.
    #[test]
    fn play_sound_object_0x007c20f0_sets_playing_and_starts_where_there_is_an_instance() {
        for playing in [false, true] {
            let before = flags(true, playing, true, false);
            let mut s = before;
            assert!(!s.play_sound_object(), "nothing to start");
            assert_eq!(s, before);
        }
        for active in [false, true] {
            let mut s = flags(active, false, true, true);
            assert!(s.play_sound_object());
            assert!(s.playing);
            assert!(s.play_sound_object(), "already playing: started again");
            assert!(s.playing);
            assert_eq!(s.active, active);
        }
    }

    /// `ForScript_StopSoundObject` (0x007C1FF0) tests the instance (+0x440, 0x007C1FFA) before it clears +0x4A1:
    /// without one the stop touches nothing, whatever the flags hold, and there is no event to stop. 0x007C1FFE: an
    /// object with an event instance has its playing flag cleared, and the host is told there is an event to stop (CALL
    /// 0x005B9330 at 0x007C2005); the instance is stopped, not deleted. The playing flag is a latch: a second stop
    /// keeps it cleared and stops the event again.
    #[test]
    fn stop_sound_object_0x007c1ff0_clears_playing_and_stops_where_there_is_an_instance() {
        for (active, playing, in_world) in [(false, false, false), (true, true, true), (false, true, false)] {
            let before = flags(active, playing, in_world, false);
            let mut s = before;
            assert!(!s.stop_sound_object());
            assert_eq!(s, before);
        }
        let mut s = flags(false, true, true, true);
        assert!(s.stop_sound_object());
        assert!(!s.playing);
        assert!(s.has_instance && s.in_world, "the instance is stopped, not deleted");
        assert!(s.stop_sound_object());
        assert!(!s.playing);
    }

    /// 0x007C1FF0 never writes Active (+0x4A0): an active object stopped stays active, and the tick (0x007C2173) starts
    /// it again; an inactive one stopped stays inactive and is not started.
    #[test]
    fn stop_sound_object_0x007c1ff0_leaves_active_so_the_tick_restarts_an_active_object() {
        for active in [true, false] {
            let mut s = flags(active, true, true, true);
            s.stop_sound_object();
            assert_eq!(s.active, active);
            assert_eq!(s.ai_update_plays(GameMode::Explore), active);
        }
    }

    // `CCSoundObject::SetActive` (0x007C2190): the value Active already holds (`CMP` / `JZ` at 0x007C219A) changes
    // nothing, plays and stops nothing, whatever the other flags.
    #[test]
    fn set_active_0x007c2190_the_same_value_does_nothing() {
        for active in [false, true] {
            for playing in [false, true] {
                let before = flags(active, playing, true, true);
                let mut s = before;
                assert_eq!(s.set_active(active), None);
                assert_eq!(s, before);
            }
        }
    }

    // 0x007C219E: a changed value is stored, with or without an instance, before the play or the stop. SetActive never
    // writes the in-world flag (+0x4A2) nor the instance: only +0x4A0 and, through the two calls, +0x4A1.
    #[test]
    fn set_active_0x007c2190_stores_a_changed_value_and_leaves_in_world_and_the_instance() {
        for (in_world, has_instance) in [(false, false), (false, true), (true, false), (true, true)] {
            let mut s = flags(false, false, in_world, has_instance);
            s.set_active(true);
            assert!(s.active, "{has_instance}");
            assert_eq!((s.in_world, s.has_instance), (in_world, has_instance));
            s.set_active(false);
            assert!(!s.active, "{has_instance}");
            assert_eq!((s.in_world, s.has_instance), (in_world, has_instance));
        }
    }

    // 0x007C21A6: going to true calls ForScript_PlaySoundObject: the playing flag set where there is an instance.
    // 0x007C21AE: going to false calls ForScript_StopSoundObject: the playing flag cleared where there is an instance.
    // Without an instance (+0x440 null) the play and the stop leave the playing flag (0x007C1FF8, and PlaySoundObject's
    // own test): Active changes, playing does not, and the order still goes to the host.
    #[test]
    fn set_active_0x007c2190_plays_or_stops_the_object() {
        let mut s = flags(false, false, true, true);
        assert_eq!(s.set_active(true), Some(ActiveOrder::Play));
        assert!(s.active && s.playing);
        assert_eq!(s.set_active(false), Some(ActiveOrder::Stop));
        assert!(!s.active && !s.playing);
        let mut s = SoundObjectState::default();
        assert_eq!(s.set_active(true), Some(ActiveOrder::Play));
        assert!(s.active && !s.playing);
        let mut s = flags(true, true, false, false);
        assert_eq!(s.set_active(false), Some(ActiveOrder::Stop));
        assert!(!s.active && s.playing);
    }
}
