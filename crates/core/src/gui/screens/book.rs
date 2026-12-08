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

    /// The book's show and hide on `GUIBookback`'s switches: going away, or going up on a back not shown, it starts
    /// with its contents hidden (`SetShowBookBack(false)` 0x0060B1CD, OnShow 0x007169D0, Close 0x00717090), until its
    /// frame 2 asks for them ([`Self::book_message`]). The world map serving as the loading screen
    /// (`GameModeLoading::UseWorldMapAsScreen` 0x006C60D5) turns the black backing on, its close (0x0072EF61) off.
    /// `was_up` and `was_map` are the book's and the world map's state at the last call, kept by the caller.
    pub fn book_scene(&mut self, was_up: &mut bool, was_map: &mut bool) {
        let t = self;
        let up = t.book_up();
        if up != *was_up {
            *was_up = up;
            // `SetShowBookBack` (0x0060B1A0): the book's scenes shown with the screen, its contents hidden when it
            // goes.
            if up {
                // OnShow (0x007169D0) hides the contents only on a back not yet shown (+0xBC, JNZ 0x007169DA);
                // `SetShowBookBack(true)` itself leaves them (JNZ 0x0060B1BC).
                if !t.bookback.back_up {
                    t.bookback.show_contents = false;
                }
                t.bookback.book_shown();
            } else {
                t.bookback.book_hidden();
            }
        }
        let map = t.up(Screen::WorldMap);
        if t.loading_map && t.loading_up && map {
            t.bookback.show_black = true;
        }
        if *was_map && !map {
            t.bookback.show_black = false;
        }
        *was_map = map;
    }
}
