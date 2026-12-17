//! `GameModeMovie::Finish`.

use crate::world::World;

impl World {
    /// `GameModeMovie::Finish` (0x006DC040) with its queue empty: the movie's ducking event is stopped
    /// (`ForScript_StopSound("audio_categories/ducking/OnMovie")`, the CALL at 0x006DC0DC), the not-finished byte
    /// cleared (+0x84, 0x006DC0F9), so the controller's update takes the request waiting, and when the start-up list
    /// asked for it (+0x98), that flag is cleared and the start menu asked for, once (`ReturnToStartMenu(0)`, the CALL
    /// at 0x006DC111). `GameModeMovie::Update` (0x006DC200) calls it each frame the queue is empty, so the stop is
    /// asked again until the mode is taken; the start menu is asked once. The player's stop (slot +0x18 of the
    /// graphics' movie player, 0x006DC091) and the queue that gates all of it are the host's.
    pub fn finish_movie(&mut self) {
        self.tell(crate::gui::sound::SoundRequest::Stop {
            event: crate::audio::ducking::ON_MOVIE.into(),
        }); // CALL 0x005BA100 at 0x006DC0DC
        self.interface_mut().movie.active = false; // MOV byte ptr [ESI + 0x84], 0x0 at 0x006DC0F9
        if std::mem::take(&mut self.interface_mut().movie.return_to_start_menu) {
            self.return_to_start_menu(false); // CALL 0x005DD310 at 0x006DC111
        }
    }
}
