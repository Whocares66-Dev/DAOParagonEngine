//! The book front and back scenes.

/// `GUIBookback` (scene 0x3B; `SetShowBlack` 0x00716A00 and `SetShowContents` 0x00716A20 only set the two attributes
/// below; both false from the constructor 0x007178B0).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BookBack {
    /// `ShowContents` (+0xC0): 0 on a fresh show (0x007169D0), on the close (0x00717090) and when the book is hidden
    /// (`SetShowBookBack` 0x0060B1A0), 1 only on `ShowBookContents` (0x00716A40), which the book's own frame 2 sends.
    /// The pages wait on it (`BookContents.SetupShowContents`).
    pub show_contents: bool,
    /// `ShowBlack` (+0xD0): 1 while the world map is the loading screen (0x006C60D5), 0 on the world map's close
    /// (0x0072EF61).
    pub show_black: bool,
    /// `GUIBookback.DisableTriggers`: console `gp_bookback.gfx` LT/RT trigger suppression flag.
    pub disable_triggers: bool,
    /// Scene 0x3C (BookFront) shown: up with a book screen (`ShowBookFront`, 0x007170C0, which the book's movies send),
    /// down on `HideBookFront` (0x00717100), which the book's movie sends, and by `CloseInGameScenes` (0x006065C0, with
    /// the back, 0x3B); the book's going (`SetShowBookBack(false)`, 0x0060B1A0) closes neither scene.
    pub front_up: bool,
    /// Scene 0x3B (BookBack) shown: up with a book screen, down on `HideBookBack` (0x00717120, the movie's outro end)
    /// unless `ShowBookBack` is still set (what `SetShowBookBack(false)`, 0x0060B1A0, clears), and by
    /// `CloseInGameScenes` (0x006065C0).
    pub back_up: bool,
}

impl BookBack {
    /// A book screen went up (`SetShowBookBack(true)`): both scenes are shown.
    pub fn book_shown(&mut self) {
        self.front_up = true;
        self.back_up = true;
    }

    /// The book went away (`SetShowBookBack(false)`, 0x0060B1A0): it sets the attribute, the contents hidden and the
    /// blur, and closes neither scene (the movie's `HideBookBack` and `HideBookFront` do, [`Self::hide_book_back`],
    /// [`Self::hide_book_front`]).
    pub fn book_hidden(&mut self) {
        self.show_contents = false;
    }

    /// `ShowBookFrontMessage` (0x007170C0): shows scene 0x3C unless the world map is travelling to its destination
    /// (`WorldMap::GetTravelState` 2); the message is always handled.
    pub fn show_book_front(&mut self, travel_state: Option<u8>) {
        if travel_state != Some(2) {
            self.front_up = true;
        }
    }

    /// `HideBookFrontMessage` (0x00717100): hides scene 0x3C.
    pub fn hide_book_front(&mut self) {
        self.front_up = false;
    }

    /// `HideBookBackMessage` (0x00717120): hides scene 0x3B unless `GetShowBookBack` (0x00610B50) is true, as it is
    /// while a book screen is up; the hide (`DragonAgeGUISystem::CloseScene` 0x00606650) runs the scene's close
    /// ([`Self::close`]) only on a scene that is shown (+0xBC, 0x00606665), so a back already down keeps its contents
    /// as they were.
    pub fn hide_book_back(&mut self, show_book_back: bool) {
        if !show_book_back && self.back_up {
            self.close();
        }
    }

    /// `GUI::GUIBookback::Close` (0x00717090): the base close takes scene 0x3B down (`GUIScene::Close` 0x00A55910) and
    /// ShowContents (+0xC0) goes to 0 (0x007170BB). Its third step, the blur behind the book off
    /// (`ScreenFade::SetBlurState` mode 2, 0x007170A5), is the frame effects' and follows the back's going down
    /// ([`crate::rendering::frame_effects::FrameEffects::follow_book`]).
    pub fn close(&mut self) {
        self.back_up = false;
        self.show_contents = false;
    }
}
