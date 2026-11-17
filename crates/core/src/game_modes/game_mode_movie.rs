//! `GameModeMovie::Finish`.

use crate::world::World;

impl World {
    /// `GameModeMovie::Finish` (0x006DC040) with its queue empty: the movie's ducking event is stopped
    /// (`ForScript_StopSound("audio_categories/ducking/OnMovie")`, the CALL at 0x006DC0DC), the not-finished byte cleared
    /// (+0x84, 0x006DC0F9), so the controller's update takes the request waiting, and when the start-up list asked for it
    /// (+0x98), that flag is cleared and the start menu asked for, once (`ReturnToStartMenu(0)`, the CALL at 0x006DC111).
    /// `GameModeMovie::Update` (0x006DC200) calls it each frame the queue is empty, so the stop is asked again until the mode
    /// is taken; the start menu is asked once. The player's stop (slot +0x18 of the graphics' movie player, 0x006DC091) and
    /// the queue that gates all of it are the host's.
    pub fn finish_movie(&mut self) {
        self.interface.sounds.push(crate::gui::sound::SoundRequest::Stop {
            event: crate::audio::ducking::ON_MOVIE.into(),
        }); // CALL 0x005BA100 at 0x006DC0DC
        self.interface.movie.finish(); // MOV byte ptr [ESI + 0x84], 0x0 at 0x006DC0F9
        if self.game_mode_controller.mode() == crate::gui::GameMode::Movie {
            self.game_mode_controller.note_mode_finished();
        }
        if std::mem::take(&mut self.interface.movie.return_to_start_menu) {
            self.return_to_start_menu(false); // CALL 0x005DD310 at 0x006DC111
        }
    }
}

#[cfg(test)]
mod finish_movie_tests {
    use super::*;
    use crate::gui::GameMode;
    use crate::gui::sound::SoundRequest;

    fn stop_on_movie() -> SoundRequest {
        SoundRequest::Stop {
            event: crate::audio::ducking::ON_MOVIE.into(),
        }
    }

    /// A world in the movie mode, as `ForScript_PlayMovie` (0x006DC680) leaves it once the controller has taken it, its sounds
    /// heard.
    fn in_movie() -> World {
        let mut w = World::default();
        w.play_movie();
        w.tick(1.0);
        assert_eq!(
            w.game_mode_controller.mode(),
            GameMode::Movie,
            "fixture: the movie mode"
        );
        w.interface.sounds.clear();
        w
    }

    /// `GameModeMovie::Finish` (0x006DC040), queue empty: `ForScript_StopSound("audio_categories/ducking/OnMovie")` (CALL at
    /// 0x006DC0DC), the full path, at each call: `Update` (0x006DC200) calls it each frame the queue is empty.
    #[test]
    fn finish_movie_0x006dc040_stops_the_on_movie_ducking_at_each_call() {
        let mut w = in_movie();
        w.finish_movie();
        assert_eq!(w.interface.sounds, [stop_on_movie()]);
        w.finish_movie();
        assert_eq!(w.interface.sounds, [stop_on_movie(), stop_on_movie()]);
    }

    /// `GameModeMovie::Finish` (0x006DC040), queue empty: +0x84 cleared (0x006DC0F9), so `IsFinished` (0x006DC3A0) answers
    /// true and the controller's update (0x00641F9A) takes the request waiting; before it the mode takes none.
    #[test]
    fn finish_movie_0x006dc040_clears_the_not_finished_byte_and_the_update_takes_the_request() {
        let mut w = in_movie();
        w.switch_mode_at_once(GameMode::Gui, false);
        w.tick(w.now);
        assert_eq!(
            w.game_mode_controller.mode(),
            GameMode::Movie,
            "+0x84 set: the request waits"
        );
        w.finish_movie();
        assert!(!w.interface.movie.active);
        w.tick(w.now);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Gui);
    }

    /// `GameModeMovie::Finish` (0x006DC040), queue empty, +0x98 set: the flag cleared (0x006DC102) and `ReturnToStartMenu(0)`
    /// (0x006DC111): unpaused, GM_PREGAME filed unforced with the scene -1; a second Finish asks nothing more.
    #[test]
    fn finish_movie_0x006dc040_returns_to_the_start_menu_once_for_the_start_up_list() {
        let mut w = in_movie();
        w.interface.movie.return_to_start_menu = true;
        w.set_paused(true);
        w.interface.pregame_scene = 7;
        w.finish_movie();
        assert!(!w.interface.movie.return_to_start_menu);
        assert!(!w.paused());
        assert_eq!(w.interface.pregame_scene, -1);
        assert_eq!(
            w.game_mode_controller.mode(),
            GameMode::Movie,
            "filed, not switched (0x005DD51F)"
        );
        assert_eq!(w.game_mode_controller.requests().len(), 1);
        assert_eq!(w.game_mode_controller.requests()[0].mode, GameMode::Pregame);
        assert!(!w.game_mode_controller.requests()[0].force);
        w.finish_movie();
        assert_eq!(w.game_mode_controller.requests().len(), 1, "+0x98 cleared: asked once");
        w.tick(w.now);
        assert_eq!(w.game_mode_controller.mode(), GameMode::Pregame);
    }

    /// `GameModeMovie::Finish` (0x006DC040), queue empty, +0x98 clear (the JZ at 0x006DC100): no start menu, but the ducking
    /// stopped and +0x84 cleared all the same.
    #[test]
    fn finish_movie_0x006dc040_without_the_start_up_flag_asks_no_start_menu() {
        let mut w = in_movie();
        w.set_paused(true);
        w.finish_movie();
        assert!(w.game_mode_controller.requests().is_empty());
        assert!(w.paused(), "ReturnToStartMenu's unpause not run");
        assert_eq!(w.interface.sounds, [stop_on_movie()]);
        assert!(!w.interface.movie.active);
    }
}
