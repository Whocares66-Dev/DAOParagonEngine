//! The book's front and back scenes, contents, and world map loading backing.

use crate::gui::full_screen::Screen;
use crate::gui::tree::Tree;

impl Tree {
    /// The book's messages, which bookback.gfx and bookfront.gfx send: `GUIBookback.ShowBookContents` (0x00716A40: the
    /// pages may show), `ShowBookFront` (0x007170C0), `HideBookFront` (0x00717100) and `HideBookBack` (0x00717120, at
    /// the end of the book's outro). True where it was one of them. `travel_state` is the world map's travel state,
    /// which the front's show reads.
    ///
    /// `GUI::GUIBookback::RegisterHandler_ShowBookContentsMessage` (0x007172A0) is this routing for its message: the
    /// class `ShowBookContentsMessage` (its name, `GetName` 0x00716C90) is registered to GUIBookback's `HandleMessage`
    /// (0x00716A40). `RegisterHandler_ShowBookFrontMessage` (0x00717320) is the same for `ShowBookFrontMessage`
    /// (0x007170C0, [`crate::gui::views::BookBack::show_book_front`]), `RegisterHandler_HideBookFrontMessage`
    /// (0x007173A0) for `HideBookFrontMessage` (0x00717100, [`crate::gui::views::BookBack::hide_book_front`]) and
    /// `RegisterHandler_HideBookBackMessage` (0x00717420) for `HideBookBackMessage` (0x00717120,
    /// [`crate::gui::views::BookBack::hide_book_back`]).
    pub fn book_message(&mut self, message: &str, travel_state: u8) -> bool {
        let name = message.trim();
        let name = name.strip_prefix("GUIBookback.").unwrap_or(name);
        match name {
            "ShowBookContents" | "ShowBookContentsMessage" => self.bookback.show_contents = true,
            "ShowBookFront" | "ShowBookFrontMessage" => self.bookback.show_book_front(Some(travel_state)),
            "HideBookFront" | "HideBookFrontMessage" => self.bookback.hide_book_front(),
            "HideBookBack" | "HideBookBackMessage" => {
                let shown = self.book_up();
                self.bookback.hide_book_back(shown);
            }
            _ => return false,
        }
        true
    }

    /// The book's show and hide at each show and close of a scene with the book bit (8), in the order the stack made
    /// them (`changes`, [`crate::gui::full_screen::FullScreenStack::take_changes`]), in the game: a close
    /// (`GUIScene::Close` 0x00A55910, the bit tested at 0x00A5595E) calls `SetShowBookBack(false)` (0x0060B1A0), the
    /// contents hidden; a show (`GUIScene::OnShow`) `SetShowBookBack(true)`, which leaves the contents (JNZ 0x0060B1BC),
    /// then `ShowScene(0x3B)`, whose `GUIBookback::OnShow` (0x007169D0) runs only on a back not shown (+0xBC, JNZ
    /// 0x007169DA) and hides the contents. Each sets the `GUI.ShowBookBack` attribute, whose observers are told at
    /// each change ([`crate::gui::tree::lists::Lists::set_show_book_back`]). So a Tab from one book screen to another
    /// (its close, then the other's show, `ShowOnlyFullScreen` 0x00611740) hides the contents and tells bookback.gfx's
    /// observer of `GUI.ShowBookBack` twice, the text "1" at the end, on which the book asks for them again
    /// (`ShowBookContents`, [`Self::book_message`]; seen in play). The world map's close (0x0072EF61) turns the black backing off;
    /// the world map serving as the loading screen (`GameModeLoading::UseWorldMapAsScreen` 0x006C60D5) turns it on.
    pub fn book_scene(&mut self, changes: &[(Screen, bool)]) {
        let t = self;
        for &(screen, shown) in changes {
            if screen.book() && t.front_end == crate::gui::tree::IN_GAME {
                t.lists.set_show_book_back(shown);
                if shown {
                    if !t.bookback.back_up {
                        t.bookback.show_contents = false;
                    }
                    t.bookback.book_shown();
                } else {
                    t.bookback.book_hidden();
                }
            }
            if screen == Screen::WorldMap && !shown {
                t.bookback.show_black = false;
            }
        }
        if t.loading_map && t.loading_up && t.up(Screen::WorldMap) {
            t.bookback.show_black = true;
        }
    }
}
