//! `GameModeExplore::Enter`, the world's share.

use crate::gui::GameMode;
use crate::world::World;

impl World {
    /// The world's share of `GameModeExplore::Enter` (0x0070E820), which `GameModeCombat::Enter` (0x0076E5B0) runs first, once
    /// the switch has made `mode` (explore or combat) the current one: the party's members are auto levelled
    /// (`AutoLevelUpParty`, 0x0070E966) in explore only (the combat mode's +0x5C is 1, 0x0070E95E), and last, with a training
    /// under way (the tutorial control's +0x88, 0x0070EA35), the game is paused (`SetPaused(1, 0)`, 0x0070EA46).
    ///
    /// The rest of the enter is elsewhere: `GameMode::Enter` (0x0070E849) and `SetEnabled(1)` (0x0070E89C) are the switch's
    /// (`Self::switch_taken`, `Tutorials::mode_changed_by`); the input groups (0x0070E8C8, 0x0070E9B4, 0x0070EA6D) and the
    /// pre-move byte (0x0070E943) are the input's (`crate::input::explore`); the host's are the pending target (+0xBC, 0x0070E92F), the
    /// default character (0x0070E959, `Tree::select_default_character`), the glow of a key held (0x0070EA03) and the
    /// camera's retarget (0x0070E863).
    ///
    /// Left: the stores to +0x90 and +0x94 (0x0070E857), which only the mode's copy constructor (0x0070C5A0) reads; the
    /// colour fade's timer and flag (+0xC0, +0xC4, 0x0070E8DF), which stay 0 while the fade's value does and nothing raises
    /// it ([`crate::rendering::frame_effects::FrameEffects::explore_colour_fade`]); `UpdateRoom` (0x0070E8F8) and `SetFocusObject` (0x0070E916), since the host
    /// works the controlled creature's room out every frame; `ClearCursorLookTarget` (0x0070E93E), which finds nothing
    /// remembered, the leave of explore or combat having cleared it (0x00711560) and no other mode setting it; the tests
    /// for no module and no tutorial control (0x0070E872, 0x0070E885, 0x0070EA22), which explore and combat always have.
    pub(super) fn game_mode_explore_enter(&mut self, mode: GameMode) {
        if mode == GameMode::Explore {
            let members = crate::gui::explore_targeting::auto_level_up_party(self);
            self.interface.auto_level_requests.extend(members);
        }
        // The `TrainingTutorialMode` group pushed with the pause (0x0070EA6D) is the input's (`crate::input::explore`).
        if self.interface.training_mode != 0 {
            self.set_paused(true);
        }
    }
}

/// `GameModeExplore::Enter` (0x0070E820), which `GameModeCombat::Enter` (0x0076E5B0) runs too, as the mode switch makes it.
#[cfg(test)]
mod explore_enter_tests {
    use super::*;

    /// Fixture: a training session's number (the tutorial control's +0x88).
    const SESSION: i32 = 3;

    /// 0x0070EA35, 0x0070EA46: entering explore with a training under way pauses the game (`SetPaused(1, 0)`).
    #[test]
    fn game_mode_explore_enter_0x0070e820_pauses_the_game_for_a_training_under_way() {
        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Combat, false);
        assert!(!w.paused());
        w.interface.training_mode = SESSION;
        w.switch_mode_at_once(GameMode::Explore, false);
        assert!(w.paused());
    }

    /// The combat mode's enter runs the explore mode's (0x0076E5B0): its training pause too.
    #[test]
    fn game_mode_explore_enter_0x0070e820_pauses_the_combat_entry_for_a_training_too() {
        let mut w = World::default();
        w.interface.training_mode = SESSION;
        w.switch_mode_at_once(GameMode::Combat, false);
        assert!(w.paused());
    }

    /// With the tutorial control's +0x88 at 0 the JZ at 0x0070EA3B skips the pause: a running game stays running.
    #[test]
    fn game_mode_explore_enter_0x0070e820_leaves_the_game_running_without_a_training() {
        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Combat, false);
        w.switch_mode_at_once(GameMode::Explore, false);
        assert!(!w.paused());
    }

    /// The enter's pause is `SetPaused` with byPlayer 0: while the session lasts the host's unpause is refused (0x005D6780),
    /// so the game stays paused.
    #[test]
    fn game_mode_explore_enter_0x0070e820_training_pause_refuses_the_hosts_unpause() {
        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Combat, false);
        w.interface.training_mode = SESSION;
        w.switch_mode_at_once(GameMode::Explore, false);
        assert!(!w.set_paused(false));
        assert!(w.paused());
    }

    /// `TutorialControl::SetEnabled(1)` (0x0070E89C) on every entry into explore or combat, whatever turned it off.
    #[test]
    fn game_mode_explore_enter_0x0070e820_turns_the_tutorials_on() {
        let mut w = World::default();
        w.interface.tutorials.enabled = false;
        w.switch_mode_at_once(GameMode::Combat, false);
        assert!(w.interface.tutorials.enabled);
        w.interface.tutorials.enabled = false;
        w.switch_mode_at_once(GameMode::Explore, false);
        assert!(w.interface.tutorials.enabled);
    }

    /// `AutoLevelUpParty` (0x0070D760) runs where +0x5C is not 1 (0x0070E95E): the explore mode's enter, not the combat mode's.
    #[test]
    fn game_mode_explore_enter_0x0070e820_auto_levels_the_party_in_explore_only() {
        let mut w = World::default();
        let hero = w.hero();
        w.interface.can_level_up.insert(hero);
        w.interface.auto_level_up.insert(hero, 1);
        w.switch_mode_at_once(GameMode::Combat, false);
        assert!(w.interface.auto_level_requests.is_empty());
        w.switch_mode_at_once(GameMode::Explore, false);
        assert_eq!(w.interface.auto_level_requests, vec![hero]);
    }
}
