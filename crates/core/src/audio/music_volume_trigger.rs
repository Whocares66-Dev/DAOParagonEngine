//! The music-state regions (`CCTriggerAudioMusicVolume`, trigger Type 5): the controlled creature entering one sets the
//! music's `music_state` to the region's enter state after its delay, leaving it to its exit state.
//!
//! What happens, in order, each time the controlled creature moves ([`MusicRegions::cross`]): the regions it has left
//! are left (their exit states asked, not while loading), then the regions it has entered are entered (their enter
//! states asked), each in the area's order of its triggers, the last asked standing (the controller keeps one pending
//! state). A change of the controlled creature leaves every region the old one held and enters every region the new one
//! holds ([`MusicRegions::change_controlled`]). A script's `SetMusicVolumeStateByTag` changes a region's enter state and,
//! with the controlled creature inside, asks it at once ([`MusicRegions::set_state_by_tag`]).

use crate::audio::music_controller::MusicController;
use crate::gui::GameMode;
use crate::math::Vec2;

/// A music state to set after a delay: the two arguments of `SoundManager::SetMusicIntensity` (0x005B6E80), which the
/// music controller keeps ([`MusicController::set_intensity`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MusicStateOrder {
    pub state: i32,
    pub delay_s: f32,
}

/// The music-volume trigger (0x510 to 0x520): its states, its delays in seconds and the byte that the controlled
/// creature is inside. The four values are what a save keeps of it (16113 to 16116, 0x00799FA0); the byte is not saved.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MusicVolumeTrigger {
    pub enter_state: i32,
    pub exit_state: i32,
    pub enter_delay_s: f32,
    pub exit_delay_s: f32,
    /// +0x520.
    pub inside: bool,
}

impl MusicVolumeTrigger {
    /// A trigger as its `.are` gives it (`CCTriggerAudioMusicVolume::ReadFields` 0x00799AD0): the delays are milliseconds
    /// there and seconds once loaded, the integer times the double 0.001 ([`SECONDS_PER_MS`](crate::ai::ai_slice::SECONDS_PER_MS),
    /// 0x00AE7118) rounded to a float (`FILD`, `FMUL double`, `FSTP float` at 0x00799B29 and 0x00799B56).
    pub fn from_file(enter_state: i32, exit_state: i32, enter_delay_ms: i32, exit_delay_ms: i32) -> Self {
        let seconds = |ms: i32| (f64::from(ms) * crate::ai::ai_slice::SECONDS_PER_MS) as f32;
        Self {
            enter_state,
            exit_state,
            enter_delay_s: seconds(enter_delay_ms),
            exit_delay_s: seconds(exit_delay_ms),
            inside: false,
        }
    }

    /// The enter slot (+0x1E4, 0x00799380): for the controlled creature only, the enter state after its delay, and the
    /// inside byte set.
    pub fn enter(&mut self, controlled: bool) -> Option<MusicStateOrder> {
        if !controlled {
            return None;
        }
        self.inside = true;
        Some(MusicStateOrder {
            state: self.enter_state,
            delay_s: self.enter_delay_s,
        })
    }

    /// The leave slot (+0x1E8, 0x00799A80): for the controlled creature only, and not while the game is loading (the
    /// exit state is then lost and the inside byte stays set), the exit state after its delay and the byte cleared.
    pub fn leave(&mut self, controlled: bool, mode: GameMode) -> Option<MusicStateOrder> {
        if !controlled || mode == GameMode::Loading {
            return None;
        }
        self.inside = false;
        Some(MusicStateOrder {
            state: self.exit_state,
            delay_s: self.exit_delay_s,
        })
    }

    /// `SetMusicVolumeStateByTag` on one trigger (0x00799350 under 0x0067C380): the new state becomes the enter state,
    /// and with the creature inside, the enter slot runs at once with the new state (and the enter delay).
    pub fn set_state(&mut self, state: i32) -> Option<MusicStateOrder> {
        self.enter_state = state;
        if self.inside { self.enter(true) } else { None }
    }
}

/// One music-state region of an area: its trigger's index among the area's, its tag, its outline on the ground and the
/// trigger itself.
#[derive(Clone, Debug, PartialEq)]
pub struct MusicRegion {
    pub index: usize,
    pub tag: String,
    pub outline: Vec<Vec2>,
    pub trigger: MusicVolumeTrigger,
}

/// An area's music-state regions and which of them the controlled creature stands in.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MusicRegions {
    regions: Vec<MusicRegion>,
    /// The regions holding the controlled creature, by place in `regions`, in the area's order.
    holding: Vec<usize>,
}

impl MusicRegions {
    /// An area's regions as its load made them; the controlled creature is in none yet.
    pub fn new(regions: Vec<MusicRegion>) -> Self {
        Self {
            regions,
            holding: Vec::new(),
        }
    }

    /// Whether the area has any.
    pub fn is_empty(&self) -> bool {
        self.regions.is_empty()
    }

    /// Each region's trigger by the trigger's index among the area's, for a save (`CCTriggerAudioMusicVolume`'s writer
    /// 0x00799FA0: both states and both delays, in seconds).
    pub fn saved(&self) -> Vec<(usize, MusicVolumeTrigger)> {
        self.regions.iter().map(|r| (r.index, r.trigger)).collect()
    }

    /// The controlled creature at `at` (`CCCreature::UpdateTriggerSet` 0x006AE100 over the set `RefreshTriggerMembership`
    /// 0x006B2F70 makes by `CCTrigger::ContainsPoint` 0x00799130): every region it held and holds no more is left, then
    /// every region it holds and did not is entered, each order handed to the controller as it comes.
    pub fn cross(&mut self, at: Vec2, mode: GameMode, music: &mut MusicController) {
        let now = self.holding_at(at);
        for &i in self.holding.iter().filter(|i| !now.contains(i)) {
            if let Some(order) = self.regions[i].trigger.leave(true, mode) {
                music.set_intensity(order);
            }
        }
        for &i in now.iter().filter(|i| !self.holding.contains(i)) {
            if let Some(order) = self.regions[i].trigger.enter(true) {
                music.set_intensity(order);
            }
        }
        self.holding = now;
    }

    /// A new controlled creature at `at` (`CCParty::SetSelection` 0x006368F0): every region the old one held is left
    /// (0x00636A1B), then every region the new one holds is entered (0x00636B05), the ones they share too.
    pub fn change_controlled(&mut self, at: Vec2, mode: GameMode, music: &mut MusicController) {
        for i in std::mem::take(&mut self.holding) {
            if let Some(order) = self.regions[i].trigger.leave(true, mode) {
                music.set_intensity(order);
            }
        }
        self.cross(at, mode, music);
    }

    /// `CCArea::SetMusicVolumeStateByTag` (0x0067C2E0): every region whose tag is exactly `tag` takes `state` as its enter
    /// state, and one holding the controlled creature asks it at once ([`MusicVolumeTrigger::set_state`]).
    pub fn set_state_by_tag(&mut self, tag: &str, state: i32, music: &mut MusicController) {
        for region in self.regions.iter_mut().filter(|r| r.tag == tag) {
            if let Some(order) = region.trigger.set_state(state) {
                music.set_intensity(order);
            }
        }
    }

    /// The regions whose outline holds `at`, in the area's order.
    fn holding_at(&self, at: Vec2) -> Vec<usize> {
        (0..self.regions.len())
            .filter(|&i| {
                let outline = &self.regions[i].outline;
                outline.len() >= 3 && crate::world::interact::contains_point(at, outline)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 0x00799380 and 0x00799A80: only the controlled creature moves the music; a leave during a load is lost and the
    // trigger stays held, so a later SetMusicVolumeStateByTag applies at once (0x00799350).
    #[test]
    fn a_music_trigger_obeys_only_the_controlled_creature_and_loses_a_leave_in_a_load() {
        let mut t = MusicVolumeTrigger::from_file(3, 1, 500, 0);
        assert_eq!(t.enter(false), None);
        let order = t.enter(true).unwrap();
        assert_eq!((order.state, order.delay_s), (3, 0.5));
        assert_eq!(t.leave(true, GameMode::Loading), None);
        assert!(t.inside);
        assert_eq!(t.set_state(2).map(|o| o.state), Some(2));
        let order = t.leave(true, GameMode::Explore).unwrap();
        assert_eq!(order.state, 1);
        assert!(!t.inside);
        assert_eq!(t.set_state(4), None);
        assert_eq!(t.enter_state, 4);
    }

    // 0x00799B00 and 0x00799B1A: EnterState and ExitState are stored as read, negatives too.
    #[test]
    fn a_music_trigger_read_keeps_its_states_as_they_are() {
        let t = MusicVolumeTrigger::from_file(-2, 7, 0, 0);
        assert_eq!((t.enter_state, t.exit_state), (-2, 7));
    }

    // 0x00799B29 and 0x00799B56: each delay is its milliseconds times the double 0.001 (0x00AE7118), rounded once to
    // a float.
    #[test]
    fn a_music_trigger_reads_its_delays_as_milliseconds_times_the_double_thousandth() {
        let seconds = |ms: i32| (f64::from(ms) * crate::ai::ai_slice::SECONDS_PER_MS) as f32;
        for ms in [0, 1, 3, 500, 1234, 16_777_217, i32::MAX, -250] {
            let t = MusicVolumeTrigger::from_file(0, 0, ms, ms);
            assert_eq!(t.enter_delay_s, seconds(ms), "{ms}");
            assert_eq!(t.exit_delay_s, seconds(ms), "{ms}");
        }
        let t = MusicVolumeTrigger::from_file(0, 0, 500, 0);
        assert_eq!((t.enter_delay_s, t.exit_delay_s), (0.5, 0.0));
    }

    // 0x00799B42 and 0x00799B60: each delay comes from its own field and touches nothing else.
    #[test]
    fn a_music_triggers_delays_are_read_each_from_its_own_field() {
        let t = MusicVolumeTrigger::from_file(3, 1, 500, 2000);
        assert_eq!(t.enter_delay_s, 0.5);
        assert_eq!(t.exit_delay_s, 2.0);
        assert_eq!((t.enter_state, t.exit_state), (3, 1));
    }

    // 0x00799AD0 does not write +0x520: a trigger just read is not held, so setting its state asks nothing and the
    // first controlled enter asks the enter state after the enter delay.
    #[test]
    fn a_music_trigger_just_read_is_not_held() {
        let mut t = MusicVolumeTrigger::from_file(3, 1, 500, 0);
        assert!(!t.inside);
        assert_eq!(t.set_state(4), None);
        assert_eq!(t.enter(true), Some(MusicStateOrder { state: 4, delay_s: 0.5 }));
    }

    // 0x00799350: the state is stored (+0x510) whether or not the trigger is held.
    #[test]
    fn setting_a_music_triggers_state_always_stores_the_enter_state() {
        let mut t = MusicVolumeTrigger::from_file(3, 1, 500, 250);
        t.set_state(7);
        assert_eq!(t.enter_state, 7);
        t.enter(true);
        t.set_state(9);
        assert_eq!(t.enter_state, 9);
    }

    // 0x00799361: with the inside byte clear, no music change is asked and the byte stays clear.
    #[test]
    fn setting_the_state_of_a_trigger_not_held_asks_no_music() {
        let mut t = MusicVolumeTrigger::from_file(3, 1, 500, 250);
        assert_eq!(t.set_state(7), None);
        assert!(!t.inside);
    }

    // 0x0079936B-0x00799373: with the inside byte set, the enter slot runs with controlled = 1: the new state after the
    // enter delay (+0x518), and the byte stays set.
    #[test]
    fn setting_the_state_of_a_held_trigger_asks_the_new_state_after_the_enter_delay() {
        let mut t = MusicVolumeTrigger::from_file(3, 1, 500, 250);
        t.enter(true);
        assert_eq!(t.set_state(7), Some(MusicStateOrder { state: 7, delay_s: 0.5 }));
        assert!(t.inside);
    }

    // 0x00799350 writes only +0x510 (and OnEnter +0x520): the exit state and the delays stay, so a leave still asks the
    // exit state after the exit delay and a later enter the new state.
    #[test]
    fn setting_the_state_leaves_the_exit_state_and_the_delays() {
        let mut t = MusicVolumeTrigger::from_file(3, 1, 500, 250);
        t.enter(true);
        t.set_state(7);
        assert_eq!(
            t.leave(true, GameMode::Explore),
            Some(MusicStateOrder {
                state: 1,
                delay_s: 0.25
            })
        );
        assert_eq!(t.set_state(8), None);
        assert_eq!(t.enter(true), Some(MusicStateOrder { state: 8, delay_s: 0.5 }));
        assert_eq!((t.exit_state, t.enter_delay_s, t.exit_delay_s), (1, 0.5, 0.25));
    }

    /// `CCTriggerAudioMusicVolume::OnExit` (0x00799A80): a creature not controlled returns at once (JZ at 0x00799A88):
    /// no order, and the inside byte as it was, set or clear.
    #[test]
    fn on_exit_0x00799a80_ignores_a_creature_not_controlled() {
        let mut t = MusicVolumeTrigger::from_file(3, 1, 500, 250);
        assert_eq!(t.leave(false, GameMode::Explore), None);
        assert!(!t.inside);
        t.enter(true);
        assert_eq!(t.leave(false, GameMode::Explore), None);
        assert!(t.inside);
    }

    /// 0x00799A95: in mode 9, Loading, the leave is dropped: no order, and the inside byte stays set.
    #[test]
    fn on_exit_0x00799a80_does_nothing_while_loading() {
        let mut t = MusicVolumeTrigger::from_file(3, 1, 500, 250);
        t.enter(true);
        assert_eq!(t.leave(true, GameMode::Loading), None);
        assert!(t.inside);
    }

    /// 0x00799A9A to 0x00799ABF: in every other mode, including GetGameMode's -1 with no mode object (0x005D5E7F), the
    /// order is the exit state (+0x514) after the exit delay (+0x51C), not the enter ones.
    #[test]
    fn on_exit_0x00799a80_orders_the_exit_state_and_delay_in_every_mode_but_loading() {
        let modes = [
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
        ];
        for mode in modes {
            let mut t = MusicVolumeTrigger::from_file(3, 1, 500, 250);
            t.enter(true);
            assert_eq!(
                t.leave(true, mode),
                Some(MusicStateOrder {
                    state: 1,
                    delay_s: 0.25
                }),
                "{mode:?}"
            );
        }
    }

    /// 0x00799AC4: the leave clears the inside byte, so a later SetMusicVolumeStateByTag (0x00799350) only changes the
    /// enter state and gives no order.
    #[test]
    fn on_exit_0x00799a80_clears_the_inside_byte_so_a_new_state_waits_for_the_next_enter() {
        let mut t = MusicVolumeTrigger::from_file(3, 1, 500, 250);
        t.enter(true);
        assert!(t.leave(true, GameMode::Explore).is_some());
        assert!(!t.inside);
        assert_eq!(t.set_state(7), None);
        assert_eq!(t.enter_state, 7);
        assert_eq!(t.enter(true).map(|o| o.state), Some(7));
    }

    /// `CCTriggerAudioMusicVolume::OnEnter` (0x00799380): a creature not controlled returns at once (JZ at 0x00799388):
    /// no order, and the inside byte as it was, set or clear.
    #[test]
    fn on_enter_0x00799380_ignores_a_creature_not_controlled() {
        let mut t = MusicVolumeTrigger::from_file(3, 1, 500, 250);
        assert_eq!(t.enter(false), None);
        assert!(!t.inside);
        t.enter(true);
        assert_eq!(t.enter(false), None);
        assert!(t.inside);
    }

    /// 0x00799380: the controlled creature's enter orders the enter state (+0x510) after the enter delay (+0x518), not the
    /// exit's.
    #[test]
    fn on_enter_0x00799380_orders_the_enter_state_after_the_enter_delay() {
        let mut t = MusicVolumeTrigger::from_file(7, 2, 1500, 250);
        // 1500 ms times the double at 0x00AE7118 (the float 0.001 widened), rounded to a float: one step above 1.5.
        assert_eq!(
            t.enter(true),
            Some(MusicStateOrder {
                state: 7,
                delay_s: 1.500_000_1
            })
        );
        // Entering again while inside orders the same again.
        assert_eq!(t.enter(true).map(|o| (o.state, o.delay_s)), Some((7, 1.500_000_1)));
    }

    /// 0x00799380 sets +0x520 (0x007993B4): once inside, a SetMusicVolumeStateByTag (0x00799350) runs the enter at once
    /// with the new state.
    #[test]
    fn on_enter_0x00799380_sets_the_inside_byte() {
        let mut t = MusicVolumeTrigger::from_file(3, 1, 500, 250);
        assert_eq!(t.set_state(4), None);
        t.enter(true);
        assert!(t.inside);
        assert_eq!(t.set_state(6), Some(MusicStateOrder { state: 6, delay_s: 0.5 }));
    }
}
