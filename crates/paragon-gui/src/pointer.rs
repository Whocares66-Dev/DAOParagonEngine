//! What the interface's movies are told of the mouse, and when: the engine's `ScaleformManager` rules, with no player behind them
//! so each can be tested alone (the host, `paragon/src/ui/gui.rs`, applies the calls these give).
//!
//! What was taken from where (addresses are the GOG exe's; DAOLib dev/GUI.md for the scene flags):
//! - `MouseToViewport` 0x00510850: [`mouse_to_viewport`].
//! - `MouseOverInterface` 0x00511420: [`Pointer::over_interface`].
//! - `GuiMovie::SendMouseMove` 0x00518860: [`mouse_move_target`].
//! - `SendMouseMoves` 0x00515680: [`Pointer::send_mouse_moves`], with `GuiMovie::SyncButtons` 0x00518BD0: [`sync_buttons`].
//! - `StopMovie` 0x00511940: [`stop_movie`], with `GuiMovie::FinishSceneFromGame` 0x00518CD0: [`finish_scene`].
//! - `DeliverAllTokens` 0x00511CA0, `GuiMovie::DeliverTokens` 0x00519B00 and `MovieRecord::Step` 0x0051ADA0: [`runs_in_load`].
//! - `HasViewportChanged` 0x00523A80: [`ViewportCache::changed`], with the cache's start from `GUISystem::GUISystem`
//!   0x00524240: [`ViewportCache::gui_system`].
//! - `MessageRegistry::DeliverPosted` 0x004D8380: [`next_posted`].
//! - `GUIScene::OnNotified` 0x00A55A70: [`gui_scene_on_notified`].
//!
//! Containers: the hit list (+0x80), the drag list (+0x90) and the capture (+0xA0) are vectors of movie records in the exe; here
//! they hold the host's movie indexes. The hit list's order is seen (the walk is front to back and the front is the last), so
//! it keeps the order the host gives; the drag list's order is seen only in the order of the moves, which is kept. The exe's
//! bounds-checked accesses answer a default element for an index out of range; every index here is in range by construction.

use std::sync::Mutex;

/// The point GFx is given to let every rollover go: the constant at 0x00AF56E4 (-999.0f), on both axes.
pub const OFF_SCREEN: (i32, i32) = (-999, -999);

/// The pointer outside the viewport (`MouseToViewport`'s answer).
pub const OUTSIDE: (i32, i32) = (-1, -1);

/// The renderer record `MouseToViewport` reads through the graphics' slot 0xC8: the enabled byte (+0x24) and the rectangle
/// (+0x28 left, +0x2C top, +0x30 width, +0x34 height).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Viewport {
    pub enabled: bool,
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
}

/// `MouseToViewport` 0x00510850: the raw pointer in the viewport's coordinates, or `OUTSIDE` when it is not in the rectangle.
/// With no record, or one not enabled, the raw pair is the answer. The exe's tests, which are kept as they are: x against the
/// left side only (0x00510893), then y against left + width (0x0051089F, the width added to the left), the top (0x005108A6) and
/// top + height (0x005108B1).
pub fn mouse_to_viewport(raw: (i32, i32), viewport: Option<Viewport>) -> (i32, i32) {
    let Some(v) = viewport.filter(|v| v.enabled) else {
        return raw;
    };
    let (x, y) = raw;
    if x < v.left || y > v.width + v.left || y < v.top || y > v.height + v.top {
        return OUTSIDE;
    }
    (x - v.left, y - v.top)
}

/// `GuiMovie+0x38` when the scene has been told to finish (set by `FinishSceneFromGame` 0x00518CD0).
pub const STATE_FINISHED: u8 = 1;
/// `GuiMovie+0x38` when the movie is shown (`IsShown` 0x005184D0).
pub const STATE_SHOWN: u8 = 2;
/// The scene flag (`GuiMovie+0x24`) that makes the movies behind it get a leave.
pub const FLAG_MODAL: u8 = 0x20;
/// The scene flag that keeps a movie running while the loading task runs.
pub const FLAG_LOADING: u8 = 0x10;

/// The flags the scenes are built with (`GUIScene`'s last argument, the movie record's +0x24; DAOLib dev/GUI.md, the scene table),
/// by the scene's movie. Scenes with none, and movies that are not a scene's, are 0.
pub fn scene_flags(movie: &str) -> u8 {
    match movie {
        "load_town" | "worldmap" | "load_light" | "load_custom" => FLAG_LOADING,
        "guiscreenshots" | "guicommunityfeatures" => 0x22,
        // GUISkills (0x0072FD10, the PUSH 0x4 at 0x0072FD60) and GUISpellsTalents (0x00730080, 0x007300D0): their show gives
        // both scenes the movie `abilities` (0x0072FBB0, 0x0072FF10).
        "abilities" => 0x04,
        "mainmenu" | "popuplayer" | "savescreen" | "login" | "loginconnecting" | "purchaseconfirm"
        | "loginnewaccount" | "prccontentmanager" | "loginviewtos" | "contentinstalling" | "itemexamine"
        | "purchasingcontent" | "credits" | "newgame" => FLAG_MODAL,
        _ => 0,
    }
}

/// `GUIScene::OnShow` (0x00A55820) tests the scene's `b` (+0xA0) against this bit to switch the 3D world off
/// (`IGraphicsInternal::SetWorldVisible(0)` at 0x00A55869, behind the test at 0x00A55857): the loading screens.
pub const SCENE_B_WORLD_OFF: u8 = 1;
/// The bit of `b` that plays the interface sound row 2, "Click" (`GUIManager::PlayGUISound` after the test at 0x00A55883).
pub const SCENE_B_CLICK: u8 = 2;
/// The bit of `b` that puts the book's backing up (`SetShowBookBack(true)`, then `ShowScene(0x3B)`, behind the test at 0x00A558D4).
pub const SCENE_B_BOOK: u8 = 8;

/// A scene's `b` (`GUIScene(name, filename, layer, b, flags)`, +0xA0, which the scene's show reads, constants above; DAOLib
/// dev/GUI.md "Table of the 61 scenes"), by the scene's movie: the character record, journal, map and store 0xA (book and click), as
/// are the skills' and the spells' scenes on their shared movie `abilities` (GUISkills 0x0072FD10, the PUSH 0xA at 0x0072FD62;
/// GUISpellsTalents 0x00730080, 0x007300D2),
/// the saving screen 6 (click and outro), the achievement popup 2, the inventory, level-up, crafting, tactics and the world map 8,
/// the loading screens 5 (`load_town`), 1 (`load_light`, `load_custom`) and 4 (`load_fade`). Every other movie is 0.
pub fn scene_b(movie: &str) -> u8 {
    match movie {
        "characterrecord" | "journal" | "map" | "store" | "abilities" => SCENE_B_CLICK | SCENE_B_BOOK,
        "savescreen" => SCENE_B_CLICK | SCENE_B_OUTRO,
        "guiachievementunlocked" => SCENE_B_CLICK,
        "inventory" | "levelup" | "crafting" | "tactics" | "worldmap" => SCENE_B_BOOK,
        "load_town" => SCENE_B_WORLD_OFF | SCENE_B_OUTRO,
        "load_light" | "load_custom" => SCENE_B_WORLD_OFF,
        "load_fade" => SCENE_B_OUTRO,
        _ => 0,
    }
}

/// The bit of `b` that plays the outro on hide (`GUIScene::Close`/`Hide`, 0x00A55910; the Saving and Loading scenes).
pub const SCENE_B_OUTRO: u8 = 4;

/// The HUD's layer: `GUIArmyControl::GUIArmyControl` 0x0072B1C0 builds its scene with layer 1 (the minimap's and the portraits'
/// too, DAOLib dev/GUI.md's scene table).
pub const LAYER_HUD: u8 = 1;
/// The book's backing: `GUIBookback::GUIBookback` 0x007178B0 builds scene 0x3B with layer 2.
pub const LAYER_BOOK_BACK: u8 = 2;
/// The full-screen screens: `GUIInventory::GUIInventory` 0x007329E0 builds its scene with layer 3 (the record's, the journal's,
/// the map's and the rest of the book's screens too).
pub const LAYER_SCREEN: u8 = 3;
/// Over the screens: `GUIItemExamine::GUIItemExamine` 0x00720460 builds its scene with layer 4 (the navbar's, the quickbar's and
/// the book's front too).
pub const LAYER_OVER_SCREEN: u8 = 4;
/// `GUIConversation::GUIConversation` 0x007336E0 builds its scene with layer 5 (the death screen's, the Escape menu's and the
/// save and load screen's too).
pub const LAYER_CONVERSATION: u8 = 5;
/// `GUIOptions::GUIOptions` 0x0072EA80 builds its scene with layer 6 (the credits' and the login's too).
pub const LAYER_OPTIONS: u8 = 6;
/// `GUIPopupLayer::GUIPopupLayer` 0x00709C30 builds its scene with layer 7 (the alerts' too).
pub const LAYER_POPUP: u8 = 7;
/// `GUITooltips::GUITooltips` 0x00725410 builds its scene with layer 8 (the loading screens' and the saving screen's too).
pub const LAYER_TOP: u8 = 8;

/// A scene's layer (`GUIScene(name, filename, layer, b, flags)`'s third argument, the movie record's +0x2C; DAOLib dev/GUI.md
/// "Table of the 61 scenes", checked from the constructors), by the scene's movie. `abilities` is the skills' and the spells'
/// movie (scenes 0x0D and 0x0A, both the screens' layer). The floaty layer is 0 (`GUIFloatyLayer` 0x00724FE0), as are movies
/// that are not a scene's.
pub fn scene_layer(movie: &str) -> u8 {
    match movie {
        "minimap" | "portraits" | "armycontrol" | "mainui" => LAYER_HUD,
        "bookback" => LAYER_BOOK_BACK,
        "characterrecord" | "chargen" | "inventory" | "journal" | "abilities" | "spellstalents" | "skills" | "map"
        | "worldmap" | "startmenu2" | "chanters" | "tactics" | "partypicker" | "fademap" | "store" | "itemupgrade"
        | "crafting" | "levelup" => LAYER_SCREEN,
        "navbar" | "quickbar" | "itemexamine" | "bookfront" => LAYER_OVER_SCREEN,
        "conversation" | "cutscene" | "deathscreen" | "mainmenu" | "saveload" | "slideshow" | "prccontentmanager"
        | "guiscreenshots" => LAYER_CONVERSATION,
        "optionsmenu"
        | "login"
        | "purchaseconfirm"
        | "loginnewaccount"
        | "guicommunityfeatures"
        | "credits"
        | "newgame" => LAYER_OPTIONS,
        "contextmenu"
        | "popuplayer"
        | "notifications"
        | "loginconnecting"
        | "loginviewtos"
        | "guiachievementunlocked"
        | "contentinstalling"
        | "purchasingcontent" => LAYER_POPUP,
        "debug" | "debugoptions" | "load_town" | "load_light" | "load_fade" | "load_custom" | "savescreen"
        | "tooltips" => LAYER_TOP,
        _ => 0,
    }
}

/// The movies in the manager's set's order (`GuiMovieSet`, sorted by `LayerLess` 0x00510900: the layer compared with `<`), which
/// is the order they are drawn in and the hit list's (front last). `GuiMovieSet::Insert` (0x005145C0) puts a movie after those
/// of its layer already in the set, so within a layer the one opened last is in front: the sort is stable, and the host's
/// list gives each layer's movies in the order they open (the HUD's at the game's start, a screen's when it is shown, and of
/// two screens of a layer the one pushed over the other later: the load screen after the Escape menu).
pub fn in_layer_order(movies: &mut [String]) {
    movies.sort_by_key(|m| scene_layer(m));
}

/// `GuiMovie::SendMouseMove` 0x00518860: where the move goes (the off-screen point is sent at 0x005188FD).
/// The pointer's own point when `inside` is set, the movie's state is
/// not 1 (finished) and neither coordinate is -1 (0x00518890, 0x00518895, 0x005188A0, 0x005188A8); otherwise `OFF_SCREEN`.
pub fn mouse_move_target(point: (i32, i32), inside: bool, state: u8) -> (i32, i32) {
    if !inside || state == STATE_FINISHED || point.0 == -1 || point.1 == -1 {
        OFF_SCREEN
    } else {
        point
    }
}

/// A button's call on a movie that `GuiMovie::SyncButtons` 0x00518BD0 makes (the numbers are the engine's: 0 left, 1 right,
/// 2 middle).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonCall {
    Down(u8),
    Up(u8),
}

/// `GuiMovie::SyncButtons` 0x00518BD0, for the buttons left, middle and right in turn: a button that is down and has neither its
/// plain bit nor its double-click bit in the movie's held mask (+0x34: bit n for button n, bit n+4 for its double click; masks
/// 0x11, 0x44, 0x22) is pressed; one that is up and has either is released.
pub fn sync_buttons(held_mask: u8, down: [bool; 3]) -> Vec<ButtonCall> {
    let [left, middle, right] = down;
    let mut calls = Vec::new();
    // Each button's number and its bits in the held mask: left 0 and 0x11, middle 2 and 0x44, right 1 and 0x22 (0x00518BD0).
    const BUTTONS: [(u8, u8); 3] = [(0, 0x11), (2, 0x44), (1, 0x22)];
    for (is_down, (button, bits)) in [left, middle, right].into_iter().zip(BUTTONS) {
        let held = held_mask & bits != 0;
        if is_down && !held {
            calls.push(ButtonCall::Down(button));
        } else if !is_down && held {
            calls.push(ButtonCall::Up(button));
        }
    }
    calls
}

/// `StopMovie` 0x00511940 on a movie it has found: the buttons it holds are released (`SyncButtons` with all three up), then
/// `FinishSceneFromGame` 0x00518CD0 sends the move at (0, 0) with `inside` false, so to `OFF_SCREEN`, before it invokes
/// `_root.FinishSceneFromGame` and sets the state to `STATE_FINISHED`.
///
/// The buttons are released at 0x0051196E, before the move, and of several held only the first in `SyncButtons`' order
/// (left, middle, right) is: `SyncButtons` reads the held mask (+0x34) anew for each button (0x00518BF1, 0x00518C1A,
/// 0x00518C48) and `GuiMovie::MouseUp` 0x00518A50 clears the whole mask, the other buttons' bits too (0x00518B24,
/// 0x00518BAC), so after one release no other button is held.
pub fn finish_scene(held_mask: u8) -> (Vec<ButtonCall>, (i32, i32)) {
    (
        sync_buttons(held_mask, [false; 3]).into_iter().take(1).collect(),
        mouse_move_target((0, 0), false, STATE_SHOWN),
    )
}

/// `GuiMovie::FinishSceneFromGame` 0x00518CD0's last writes, [`StopCall::Finished`] applied to a movie: its outro byte (+0x101)
/// cleared (0x00518D00) and its state set to `STATE_FINISHED` (0x00518D06), whatever either was. `finished` is the host's
/// flag for the state being `STATE_FINISHED`.
pub fn finish_scene_from_game(outro_played: &mut bool, finished: &mut bool) {
    *outro_played = false;
    *finished = true;
}

/// A call `ScaleformManager::StopMovie` 0x00511940 makes on the movie it stops.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopCall {
    /// The release of a held button at this point (`GuiMovie::MouseUp` 0x00518A50, from `SyncButtons` 0x00518BD0).
    Up { button: u8, at: (i32, i32) },
    /// A mouse move to this point (`SendMouseMove` 0x00518860, from `FinishSceneFromGame` 0x00518CD0).
    Move((i32, i32)),
    /// `_root.FinishSceneFromGame`, with no argument, invoked on the movie.
    Invoke,
    /// The movie's outro byte (+0x101, which `PlayOutro` 0x005119F0 sets) is cleared (0x00518D00) and its state set to
    /// `STATE_FINISHED` (0x00518D06): a later outro is played anew.
    Finished,
}

/// `GUI::ScaleformManager::StopMovie` 0x00511940: the calls it makes, in its order. `found` is whether `FindMovie`
/// 0x00511730 answered a movie for the name; with none nothing is done (0x00511952). `at` is the pointer in the viewport,
/// `MouseToViewport` 0x00510850's answer (0x00511959), `OUTSIDE` too.
///
/// On a movie found: the first held button, in the order left, middle, right, is released at `at` (`SyncButtons` with all
/// three up, 0x0051196E: the point's address is the PUSH EDX at 0x00511965) and that release clears the movie's whole held
/// mask, so no second button is released ([`finish_scene`]); then `FinishSceneFromGame` (0x00511975): the move off the
/// movie, the invoke and the state set to finished.
///
/// Not here: the name on the stack and `RET 0x4` (0x0051197E), the 8-byte local `MouseToViewport` writes (0x00511944),
/// its cdecl pop (0x0051195E) and the saved ESI (0x00511947) are the exe's calling convention; the host gives the point
/// and the movie.
pub fn stop_movie(found: bool, held_mask: u8, at: (i32, i32)) -> Vec<StopCall> {
    if !found {
        return Vec::new();
    }
    let (ups, leave) = finish_scene(held_mask);
    ups.into_iter()
        .filter_map(|call| match call {
            ButtonCall::Up(button) => Some(StopCall::Up { button, at }),
            ButtonCall::Down(_) => None,
        })
        .chain([StopCall::Move(leave), StopCall::Invoke, StopCall::Finished])
        .collect()
}

/// A call `ScaleformManager::HideMovie` 0x00511990 makes on the movie it hides.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HideCall {
    /// A mouse move to this point (`GuiMovie::SendMouseMove` 0x00518860, the call at 0x005119BD).
    Move((i32, i32)),
    /// One step of this many seconds (`MovieRecord::Step` 0x0051ADA0, the call at 0x005119D2).
    Step(f32),
    /// The movie is made inactive (`GuiMovie::SetActive(false)` 0x00518CB0, the call at 0x005119DB): from here it is
    /// neither stepped (0x0051ADC9) nor under the pointer (0x005155D7), and it stays loaded.
    Inactive,
}

/// The point `HideMovie` gives `SendMouseMove`: both coordinates 0 (0x005119AD, 0x005119B5).
pub const HIDE_POINT: (i32, i32) = (0, 0);
/// The `inside` flag `HideMovie` gives `SendMouseMove`: 0 (the PUSH at 0x005119A4).
pub const HIDE_INSIDE: bool = false;
/// The time `HideMovie` gives `Step`, as both of its candidates: 0 (the FLDZ at 0x005119C2, stored at 0x005119C9 and
/// 0x005119CF).
pub const HIDE_STEP: f32 = 0.0;

/// `GUI::ScaleformManager::HideMovie` 0x00511990: the calls it makes, in its order. `found` is whether `FindMovie`
/// 0x00511730 answered a movie for the name; with none nothing is done (0x005119A2).
///
/// On a movie found: the move at `HIDE_POINT` with `HIDE_INSIDE`, which `SendMouseMove` sends to `OFF_SCREEN` so every
/// rollover lets go; one step of `HIDE_STEP` seconds for the roll-outs to land; then the movie is made inactive. The step
/// is given 0 for the loading task's flag (the PUSH at 0x005119C4), so it is made for every scene, a load running or not
/// (the gate at 0x0051ADD3 passes).
///
/// Not here: `RemoveFromRenderer` 0x005187F0, which `SetActive(false)` calls at 0x00518CBB (the byte +0x29 and the call
/// through `g_graphics`' slot +0xD0 take the view out of the renderer's list). Paragon has no such list: the host gives an
/// inactive movie no frame.
pub fn hide_movie(found: bool) -> Vec<HideCall> {
    if !found {
        return Vec::new();
    }
    vec![
        HideCall::Move(mouse_move_target(HIDE_POINT, HIDE_INSIDE, STATE_SHOWN)),
        HideCall::Step(HIDE_STEP),
        HideCall::Inactive,
    ]
}

/// A double click is the button's number plus this, as the engine numbers the events (`DispatchMouseDown` 0x00512340).
pub const DOUBLE_CLICK: u8 = 4;

/// `GuiMovie::MouseUp` 0x00518A50: the button numbers of the up events (type 3) it sends the movie for `button`'s release,
/// in its order, given the movie's held mask (+0x34). With the button's double-click bit (1 << (button + `DOUBLE_CLICK`))
/// set, the double click's up, numbered button + `DOUBLE_CLICK`, goes first (the test at 0x00518A98, the number stored at
/// 0x00518ABB); the plain up follows whatever the mask holds (0x00518B27). Both are at the pointer the caller gives.
/// The mask after it is [`after_mouse_up`]'s.
pub fn mouse_up(button: u8, held_mask: u8) -> Vec<u8> {
    let double = button + DOUBLE_CLICK;
    let mut ups = Vec::with_capacity(2);
    if held_mask & 1 << double != 0 {
        ups.push(double);
    }
    ups.push(button);
    ups
}

/// `GuiMovie::MouseUp` 0x00518A50: the up is sent whatever the mask says (0x00518B27) and the whole mask is cleared, the other
/// buttons' bits too (0x00518B24, 0x00518BAC): the held and double-click flags after one button's release.
pub fn after_mouse_up(_held: [bool; 3], _double: [bool; 3]) -> ([bool; 3], [bool; 3]) {
    ([false; 3], [false; 3])
}

/// A movie's held-button mask (+0x34, 0x00518BD0): bit n for button n held, bit n + 4 for its double click.
pub fn held_mask(held: [bool; 3], double: [bool; 3]) -> u8 {
    // The double-click bits are the plain bits shifted up by the double click's number (`DispatchMouseDown` 0x00512340).
    const DOUBLE_SHIFT: usize = DOUBLE_CLICK as usize;
    (0..held.len()).fold(0, |mask, b| {
        mask | u8::from(held[b]) << b | u8::from(double[b]) << (b + DOUBLE_SHIFT)
    })
}

/// What the manager reads of a movie record when it sends the moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MovieInfo {
    pub flags: u8,
    pub state: u8,
}

/// A call `SendMouseMoves` makes on a movie (by the host's index).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Call {
    /// A mouse move to this point (`OFF_SCREEN` lets the rollovers go).
    Move { movie: usize, to: (i32, i32) },
    /// `SyncButtons` with the input's buttons (left, middle, right).
    Sync { movie: usize, down: [bool; 3] },
}

/// The manager's pointer state: the movies under the pointer (+0x80, back to front in the set's order: the last is the front),
/// the movies being dragged (+0x90) and the capture (+0xA0, the movie that took a press).
#[derive(Default, Debug)]
pub struct Pointer {
    hits: Vec<usize>,
    pub drag: Vec<usize>,
    pub capture: Option<usize>,
}

impl Pointer {
    /// The movie in front under the pointer: the hit list's last (what `SendKeysAndText` 0x00514C90, `ScaleformManager::Update`
    /// 0x00516760 and the mouse dispatches read).
    pub fn front(&self) -> Option<usize> {
        self.hits.last().copied()
    }

    /// The movies under the pointer, back to front.
    pub fn hits(&self) -> &[usize] {
        &self.hits
    }

    /// A movie destroyed (`RemoveUnshownMovies` 0x00515320, for each movie it deletes): taken out of the hit list
    /// (`VectorRemoveValue` on +0x80), out of the drag list (+0x90), and no longer the capture if it was (+0xA0 zeroed when
    /// it holds that movie). A movie made again in its place starts on none of them.
    pub fn forget(&mut self, movie: usize) {
        self.hits.retain(|&m| m != movie);
        self.drag.retain(|&m| m != movie);
        if self.capture == Some(movie) {
            self.capture = None;
        }
    }

    /// `MouseOverInterface` 0x00511420: false while the manager is not active (+0x15); else true unless the hit list is empty
    /// and there is no capture movie.
    /// (The capture counts: 0x00511438.)
    pub fn over_interface(&self, active: bool) -> bool {
        active && (!self.hits.is_empty() || self.capture.is_some())
    }

    /// The movies a press goes to (`DispatchMouseDown` 0x00512340): the front, then each drag-list movie other than the front
    /// (0x0051243C), then the capture when it is not the front (0x0051245F); the front becomes the capture (0x0051247F). Nothing
    /// while the pointer is outside the viewport (0x00512397), or with no front, no drag-list movie and no capture (0x0051238A).
    pub fn mouse_down_targets(&mut self, outside: bool) -> Vec<usize> {
        let targets = self.mouse_targets(outside);
        if !outside && let Some(front) = self.front() {
            self.capture = Some(front);
        }
        targets
    }

    /// The movies a release goes to (`DispatchMouseUp` 0x00512480), in the order of a press's: the front, the drag list's others
    /// (0x00512573, 0x0051258A), the capture when it is not the front (0x005125AB). Nothing while the pointer is outside the
    /// viewport (0x005124E4: the buttons stay down in the movies until the manager's moves bring them to the input's).
    pub fn mouse_up_targets(&self, outside: bool) -> Vec<usize> {
        self.mouse_targets(outside)
    }

    fn mouse_targets(&self, outside: bool) -> Vec<usize> {
        // The hit list's back (`std::vector::back`, 0x00512369 and 0x005124A9).
        let front = self.hits.last().copied();
        if outside || (front.is_none() && self.drag.is_empty() && self.capture.is_none()) {
            return Vec::new();
        }
        let mut targets: Vec<usize> = front.into_iter().collect();
        targets.extend(self.drag.iter().copied().filter(|m| Some(*m) != front));
        targets.extend(self.capture.filter(|c| Some(*c) != front));
        targets
    }

    /// `StartDragging` 0x005159A0 for a movie: the capture's buttons are brought to the input's (`SyncButtons` 0x00518BD0 at
    /// 0x00515A33, whatever the drag list holds) and the movie joins the drag list unless it is on it (0x00515A4A).
    pub fn start_dragging(&mut self, movie: usize, buttons: [bool; 3]) -> Option<Call> {
        let sync = self.capture.map(|c| Call::Sync {
            movie: c,
            down: buttons,
        });
        if !self.drag.contains(&movie) {
            self.drag.push(movie);
        }
        sync
    }

    /// `SendMouseMoves` 0x00515680, once a frame, for the pointer at `cursor` (`MouseToViewport`'s answer) and the movies
    /// `under` it (`MoviesUnderPoint` 0x00515560: the active movies whose view hit-tests at the point, in set order).
    /// `buttons` is the input's left, middle and right (`Input::IsDown` 0x36, 0x37, 0x38). The calls come in the exe's order.
    pub fn send_mouse_moves(
        &mut self,
        cursor: (i32, i32),
        under: Vec<usize>,
        movies: &[MovieInfo],
        buttons: [bool; 3],
    ) -> Vec<Call> {
        let state = |m: usize| movies.get(m).map_or(0, |i| i.state);
        let mut calls = Vec::new();
        // Outside the viewport (0x005156C7, 0x005156CD): every movie in the list is let go and the list is emptied.
        if cursor == OUTSIDE {
            for &m in &self.hits {
                calls.push(Call::Move {
                    movie: m,
                    to: mouse_move_target(cursor, false, state(m)),
                });
            }
            self.hits.clear();
            return calls;
        }
        // A movie of the old list that is not in the new one is let go (0x0051579B, the move at 0x005157C5).
        for &m in &self.hits {
            if !under.contains(&m) {
                calls.push(Call::Move {
                    movie: m,
                    to: mouse_move_target(cursor, false, state(m)),
                });
            }
        }
        // The list is the hit test's answer of this frame (0x005157D6), and the moves below are sent every frame (0x0051582D),
        // to a movie whose state is 1 as a leave all the same.
        self.hits = under;
        // Front to back; once a movie with the modal flag has been passed, those behind it are let go (0x00515856).
        let mut blocked = false;
        for &m in self.hits.iter().rev() {
            calls.push(Call::Move {
                movie: m,
                to: mouse_move_target(cursor, !blocked, state(m)),
            });
            if movies.get(m).is_some_and(|i| i.flags & FLAG_MODAL != 0) {
                blocked = true;
            }
        }
        for &m in &self.drag {
            calls.push(Call::Move {
                movie: m,
                to: mouse_move_target(cursor, true, state(m)),
            });
        }
        // The capture, when it is shown (0x005158C1, 0x005158CE): moved, its buttons brought to the input's (0x00515959), and
        // dropped once none is down (0x00515960, 0x00515966, 0x0051596C).
        if let Some(c) = self.capture
            && state(c) == STATE_SHOWN
        {
            calls.push(Call::Move {
                movie: c,
                to: mouse_move_target(cursor, true, state(c)),
            });
            calls.push(Call::Sync {
                movie: c,
                down: buttons,
            });
            if !buttons.contains(&true) {
                self.capture = None;
            }
        }
        calls
    }
}

/// `GuiMovie::DeliverTokens` 0x00519B00 (called for each movie by `DeliverAllTokens` 0x00511CA0) and `MovieRecord::Step`
/// 0x0051ADA0: while the loading task runs (the flag the update is given: 1 from `UpdateAndRenderLoadingGUITask::Execute`
/// 0x00528940, 0 from `UpdateGUI` 0x005D5460) only a movie whose scene has the loading flag (+0x24 bit 0x10) is stepped and
/// given its tokens; the others keep theirs pending.
///
/// (The call is made for every movie at 0x00511CF7 with the flag; the gate is at 0x00519B38.)
pub fn runs_in_load(loading_task: bool, scene_flags: u8) -> bool {
    !loading_task || scene_flags & FLAG_LOADING != 0
}

/// The graphics' rectangle and fullscreen byte `GUISystem::HasViewportChanged` 0x00523A80 keeps (+0xF0..+0xFC, +0x100).
#[derive(Debug)]
pub struct ViewportCache {
    rect: [i32; 4],
    fullscreen: bool,
}

impl ViewportCache {
    /// `GUI::GUISystem::GUISystem` 0x00524240: the cache as the system's constructor leaves it, the screen's rectangle the
    /// GUI manager gives then (`GUIManager::GetScreenRect` 0x00522BB0 into +0xF0, the call at 0x00524374) and the
    /// fullscreen byte +0x100 clear (0x00524384), whatever the window's mode. So the first `changed` reports a change only
    /// when the screen has changed since, or the window is fullscreen.
    pub fn gui_system(screen_rect: [i32; 4]) -> Self {
        Self {
            rect: screen_rect,
            fullscreen: false,
        }
    }

    /// Whether the screen rectangle or the fullscreen flag differs from the last call's (0x00523AAF to 0x00523ADB); both are
    /// stored as they are now.
    pub fn changed(&mut self, rect: [i32; 4], fullscreen: bool) -> bool {
        let changed = self.rect != rect || self.fullscreen != fullscreen;
        self.rect = rect;
        self.fullscreen = fullscreen;
        changed
    }
}

/// `MessageRegistry::DeliverPosted` 0x004D8380: the next posted message, the oldest first, taken from the queue; none when it is
/// empty. The exe tests the count again after each delivery, so a message posted while one is delivered is delivered in the
/// same pass: the caller loops until this answers none. (The ring buffer's blocks, head and wrap are its own layout: only the
/// order is seen.)
pub fn next_posted<T>(queue: &Mutex<Vec<T>>) -> Option<T> {
    let mut queue = queue.lock().unwrap();
    if queue.is_empty() { None } else { Some(queue.remove(0)) }
}

/// What `GUIScene::OnNotified` 0x00A55A70 asks of the scene's GUI system (scene +0xB8) with the scene's id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneCache {
    /// `GUISystem::CacheScene` 0x00524140, the system's slot 0x50 (the call at 0x00A55AAB).
    Cache(i32),
    /// `GUISystem::UncacheScene` 0x00524070, the system's slot 0x54 (the call at 0x00A55AB6).
    Uncache(i32),
}

/// `GUI::GUIScene::OnNotified` 0x00A55A70: a scene told that one of the attributes it observes changed. `own_cached` is
/// whether the attribute is the scene's own "Cached" (scene +0xA8, the compare at 0x00A55A7A): any other is left alone,
/// with no lookup. For "Cached" the scene's id is asked of the GUI system by the scene's name (`scene_id_by_name`: slot
/// 0x30, `SceneIdByName` 0x00523ED0, the call at 0x00A55A90), once and before the attribute is read (`cached`: its byte
/// at +0xC, 0x00A55A96), and the system is to cache the scene when the attribute is set and to uncache it when it is
/// clear. The id goes on as the lookup gave it, the -1 of a name the system does not know with the rest (the callee
/// tests it, not this).
///
/// The host applies neither call: both decide only when a movie's definition is read and let go, and the host holds
/// every definition for the run (`CONVERTED` in `paragon/src/ui/gui.rs`, whose doc gives the reason).
pub fn gui_scene_on_notified(
    own_cached: bool,
    cached: impl FnOnce() -> bool,
    scene_id_by_name: impl FnOnce() -> i32,
) -> Option<SceneCache> {
    if !own_cached {
        return None;
    }
    let id = scene_id_by_name();
    Some(if cached() {
        SceneCache::Cache(id)
    } else {
        SceneCache::Uncache(id)
    })
}

/// A call `GUISystem::CloseScreen` 0x00523FF0 makes on the closed scene's movie.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseCall {
    /// `ScaleformManager::StopMovie` 0x00511940 by the scene's movie name (scene +0x74), the call at 0x0052402D.
    Stop,
    /// `ScaleformManager::RemoveMovie` 0x005151C0, the call at 0x00524059: the movie's view goes, and its definition too
    /// when `erase_definition`.
    Remove { erase_definition: bool },
}

/// `GUI::GUISystem::CloseScreen` 0x00523FF0: the calls it makes on a scene's movie. `scene_found` is whether `Scene`
/// (slot 0x60, 0x00523FD0) answered a scene for the id `SceneIdByName` (slot 0x30, 0x00523ED0) gave the name;
/// `has_manager` whether the system has its `ScaleformManager` (+0x120); with either missing nothing is done (0x00524012,
/// 0x0052401D). `cached` is whether that id is in the system's cached scenes (+0x6C, `VectorContains` 0x008663A0 at
/// 0x0052403F), read only once the movie is stopped: a cached scene keeps its definition (0x00524048).
///
/// The host holds every definition for the run, as though every scene were cached (`CONVERTED` in
/// `paragon/src/ui/gui.rs`, whose doc gives the reason).
pub fn close_screen(scene_found: bool, has_manager: bool, cached: impl FnOnce() -> bool) -> Vec<CloseCall> {
    if !scene_found || !has_manager {
        return Vec::new();
    }
    vec![
        CloseCall::Stop,
        CloseCall::Remove {
            erase_definition: !cached(),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `ScaleformManager::Update` 0x00516760: the keys and text (`SendKeysAndText` 0x00514C90 at 0x00516789) are sent before
    /// the moves (`SendMouseMoves` 0x00515680 at 0x0051679A), so they go to the front movie of the last update's hit list; the
    /// moves then make this frame's list.
    #[test]
    fn update_0x00516760_sends_keys_to_the_last_updates_front_then_moves() {
        let shown = MovieInfo {
            flags: 0,
            state: STATE_SHOWN,
        };
        let movies = [shown, shown];
        let mut p = Pointer::default();
        p.send_mouse_moves((5, 5), vec![0, 1], &movies, [false; 3]);
        // The next frame: the pointer is now over movie 0 alone.
        let keys_to = p.front();
        p.send_mouse_moves((6, 6), vec![0], &movies, [false; 3]);
        assert_eq!(keys_to, Some(1));
        assert_eq!(p.front(), Some(0));
    }

    /// `GuiMovie::IsShown` 0x005184D0 gates the update's step (`JZ` at 0x00516808): a hidden movie (`HideMovie` 0x00511990)
    /// gets its last zero-time step and is then made inactive, so the update no longer steps it.
    #[test]
    fn update_0x00516760_steps_no_hidden_movie() {
        let calls = hide_movie(true);
        assert_eq!(calls.last(), Some(&HideCall::Inactive));
        let steps: Vec<_> = calls.iter().filter(|c| matches!(c, HideCall::Step(_))).collect();
        assert_eq!(steps, [&HideCall::Step(HIDE_STEP)]);
    }

    /// `RemoveUnshownMovies` 0x00515320 (at 0x005168FE): a destroyed movie leaves the hit list, the drag list and the
    /// capture; the others stay.
    #[test]
    fn update_0x00516760_removes_an_unshown_movie_from_the_lists() {
        let shown = MovieInfo {
            flags: 0,
            state: STATE_SHOWN,
        };
        let movies = [shown, shown, shown];
        let mut p = Pointer::default();
        p.send_mouse_moves((5, 5), vec![0, 1], &movies, [false; 3]);
        p.mouse_down_targets(false);
        p.start_dragging(1, [true, false, false]);
        assert_eq!(p.capture, Some(1));
        p.forget(1);
        assert_eq!(p.hits(), [0]);
        assert!(p.drag.is_empty());
        assert_eq!(p.capture, None);
        assert_eq!(p.front(), Some(0));
    }

    /// `CloseScreen` 0x00523FF0 stops the scene's movie (0x0052402D) before it removes it (0x00524059).
    #[test]
    fn close_screen_0x00523ff0_stops_the_movie_then_removes_it() {
        let calls = close_screen(true, true, || false);
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0], CloseCall::Stop);
        assert!(matches!(calls[1], CloseCall::Remove { .. }));
    }

    /// 0x00523FF0: the stop is `StopMovie`'s whole work on the movie found: a held button let go, the move off, the
    /// scene's `FinishSceneFromGame` and the movie finished, before the removal makes the manager let it go.
    #[test]
    fn close_screen_0x00523ff0_stop_finishes_the_scene_and_removal_lets_it_go() {
        let shown = MovieInfo {
            flags: 0,
            state: STATE_SHOWN,
        };
        let mut p = Pointer::default();
        p.send_mouse_moves((5, 5), vec![0, 1], &[shown, shown], [false; 3]);
        for call in close_screen(true, true, || false) {
            match call {
                CloseCall::Stop => assert_eq!(
                    stop_movie(true, 0x01, (5, 5)),
                    vec![
                        StopCall::Up { button: 0, at: (5, 5) },
                        StopCall::Move(OFF_SCREEN),
                        StopCall::Invoke,
                        StopCall::Finished,
                    ]
                ),
                CloseCall::Remove { .. } => p.forget(1),
            }
        }
        assert_eq!(p.hits(), [0]);
    }

    /// 0x00523FF0 does nothing for a name with no scene (0x00524012) or with no `ScaleformManager` (0x0052401D), and
    /// then never asks whether the scene is cached.
    #[test]
    fn close_screen_0x00523ff0_does_nothing_without_a_scene_or_a_manager() {
        let never = || -> bool { panic!("the cached list is read") };
        assert!(close_screen(false, true, never).is_empty());
        assert!(close_screen(true, false, never).is_empty());
        assert!(close_screen(false, false, never).is_empty());
    }

    /// 0x00523FF0: the definition is erased unless the scene's id is among the cached (the flag set to 1 at 0x0052403A and
    /// cleared at 0x00524048 when `VectorContains` finds it).
    #[test]
    fn close_screen_0x00523ff0_keeps_a_cached_scenes_definition() {
        assert_eq!(
            close_screen(true, true, || true)[1],
            CloseCall::Remove {
                erase_definition: false
            }
        );
        assert_eq!(
            close_screen(true, true, || false)[1],
            CloseCall::Remove { erase_definition: true }
        );
    }

    /// `StopMovie` 0x00511940 with no movie found: the branch at 0x00511952 skips everything, whatever is held and wherever
    /// the pointer is.
    #[test]
    fn stop_movie_does_nothing_without_a_movie() {
        assert!(stop_movie(false, 0, (5, 6)).is_empty());
        assert!(stop_movie(false, 0x11 | 0x22 | 0x44, (5, 6)).is_empty());
        assert!(stop_movie(false, 0x01, OUTSIDE).is_empty());
    }

    /// The button calls `stop_movie` gives for a held mask, on a movie found.
    fn stop_ups(mask: u8) -> Vec<u8> {
        stop_movie(true, mask, (5, 6))
            .into_iter()
            .filter_map(|c| match c {
                StopCall::Up { button, .. } => Some(button),
                _ => None,
            })
            .collect()
    }

    /// 0x00511940 with no button held: `SyncButtons` with all three up (the PUSH 0s at 0x00511966-0x0051196A) makes no
    /// call, and `FinishSceneFromGame` (0x00511975) runs all the same.
    #[test]
    fn stop_movie_with_nothing_held_makes_no_button_call() {
        assert_eq!(
            stop_movie(true, 0, (7, 8)),
            vec![StopCall::Move(OFF_SCREEN), StopCall::Invoke, StopCall::Finished]
        );
    }

    /// 0x00511940 releases a held button, by its plain bit or its double-click bit (the masks 0x11, 0x44, 0x22 of
    /// `SyncButtons` 0x00518BD0), and presses none: the one button call is a release.
    #[test]
    fn stop_movie_releases_a_held_button_and_presses_none() {
        assert_eq!(stop_ups(0x01), vec![0]);
        assert_eq!(stop_ups(0x10), vec![0]);
        assert_eq!(stop_ups(0x02), vec![1]);
        assert_eq!(stop_ups(0x20), vec![1]);
        assert_eq!(stop_ups(0x04), vec![2]);
        assert_eq!(stop_ups(0x40), vec![2]);
        // Nothing but the release comes before the scene's finish.
        assert_eq!(stop_movie(true, 0x02, (5, 6)).len(), 4);
    }

    /// 0x00511940 with several buttons held releases one only, the first in `SyncButtons`' order (left 0, middle 2,
    /// right 1): the mask is read anew for each button (0x00518BF1, 0x00518C1A, 0x00518C48) and `MouseUp` 0x00518A50 has
    /// cleared the whole of it (0x00518B24, 0x00518BAC).
    #[test]
    fn stop_movie_releases_only_the_first_of_several_held_buttons() {
        assert_eq!(stop_ups(0x01 | 0x02 | 0x04), vec![0]);
        assert_eq!(stop_ups(0x10 | 0x20 | 0x40), vec![0]);
        assert_eq!(stop_ups(0x01 | 0x20), vec![0]);
        // Middle is tested before right.
        assert_eq!(stop_ups(0x02 | 0x04), vec![2]);
        assert_eq!(stop_ups(0x20 | 0x40), vec![2]);
    }

    /// 0x00511940 releases the button at the pointer in the viewport (`MouseToViewport` 0x00510850 at 0x00511959, its
    /// point given at 0x00511965), not at the origin: inside, the raw point less the viewport's corner; outside, `OUTSIDE`.
    #[test]
    fn stop_movie_releases_at_the_pointer_in_the_viewport() {
        let view = Viewport {
            enabled: true,
            left: 100,
            top: 10,
            width: 800,
            height: 600,
        };
        let inside = mouse_to_viewport((150, 60), Some(view));
        assert_eq!(
            stop_movie(true, 0x01, inside)[0],
            StopCall::Up {
                button: 0,
                at: (50, 50)
            }
        );
        let outside = mouse_to_viewport((99, 60), Some(view));
        assert_eq!(
            stop_movie(true, 0x02, outside)[0],
            StopCall::Up { button: 1, at: OUTSIDE }
        );
    }

    /// 0x00511940: the release (0x0051196E) comes before `FinishSceneFromGame` (0x00511975), whose move to `OFF_SCREEN`
    /// (0x00518CE7) comes before the invoke (0x00518CFB), and the state set to finished (0x00518D06) is last.
    #[test]
    fn stop_movie_releases_then_finishes_the_scene() {
        assert_eq!(
            stop_movie(true, 0x01 | 0x40, (7, 8)),
            vec![
                StopCall::Up { button: 0, at: (7, 8) },
                StopCall::Move(OFF_SCREEN),
                StopCall::Invoke,
                StopCall::Finished,
            ]
        );
    }

    /// `GuiMovie::FinishSceneFromGame` 0x00518CD0 first sends the move at (0, 0) with inside false (0x00518CD7-0x00518CE7),
    /// which `SendMouseMove` 0x00518860 sends off the movie: the first of its calls is the move to `OFF_SCREEN`, whatever the
    /// pointer is.
    #[test]
    fn finish_scene_from_game_0x00518cd0_moves_off_the_movie_first() {
        assert_eq!(mouse_move_target((0, 0), false, STATE_SHOWN), OFF_SCREEN);
        assert_eq!(stop_movie(true, 0, (7, 8))[0], StopCall::Move(OFF_SCREEN));
        assert_eq!(finish_scene(0x01).1, OFF_SCREEN);
    }

    /// 0x00518CD0 invokes `_root.FinishSceneFromGame` (0x00518CFB) after the move (0x00518CE7).
    #[test]
    fn finish_scene_from_game_0x00518cd0_invokes_after_the_move() {
        let calls = stop_movie(true, 0, (7, 8));
        let moved = calls.iter().position(|c| *c == StopCall::Move(OFF_SCREEN)).unwrap();
        let invoked = calls.iter().position(|c| *c == StopCall::Invoke).unwrap();
        assert!(moved < invoked);
        assert_eq!(calls.iter().filter(|c| **c == StopCall::Invoke).count(), 1);
    }

    /// 0x00518CD0 clears the movie's outro byte (+0x101, 0x00518D00): a movie whose outro was played finds it unplayed.
    #[test]
    fn finish_scene_from_game_0x00518cd0_clears_the_outro_byte() {
        let (mut outro_played, mut finished) = (true, false);
        finish_scene_from_game(&mut outro_played, &mut finished);
        assert!(!outro_played);
    }

    /// 0x00518CD0 sets the state to `STATE_FINISHED` last (0x00518D06), after the invoke; the manager's moves then go to
    /// `OFF_SCREEN` (`SendMouseMove` 0x00518860), the pointer inside or not.
    #[test]
    fn finish_scene_from_game_0x00518cd0_sets_the_state_finished_last() {
        let calls = stop_movie(true, 0x01, (7, 8));
        assert_eq!(calls.last(), Some(&StopCall::Finished));
        assert_eq!(calls[calls.len() - 2], StopCall::Invoke);
        let (mut outro_played, mut finished) = (false, false);
        finish_scene_from_game(&mut outro_played, &mut finished);
        assert!(finished);
        assert_eq!(mouse_move_target((9, 9), true, STATE_FINISHED), OFF_SCREEN);
        assert_eq!(mouse_move_target((9, 9), false, STATE_FINISHED), OFF_SCREEN);
    }

    /// 0x00518CD0 writes the outro byte and the state with no test of what they were (0x00518D00, 0x00518D06).
    #[test]
    fn finish_scene_from_game_0x00518cd0_writes_whatever_was_there() {
        for outro in [false, true] {
            for done in [false, true] {
                let (mut outro_played, mut finished) = (outro, done);
                finish_scene_from_game(&mut outro_played, &mut finished);
                assert_eq!((outro_played, finished), (false, true));
            }
        }
    }

    /// `GuiMovie::MouseUp` 0x00518A50: with the button's double-click bit in the held mask (0x00518A98), the double click's
    /// up, numbered button + `DOUBLE_CLICK` (0x00518ABB), is sent first, then the plain one.
    #[test]
    fn mouse_up_0x00518a50_sends_the_double_clicks_up_first() {
        assert_eq!(mouse_up(0, 1 << DOUBLE_CLICK), vec![DOUBLE_CLICK, 0]);
        assert_eq!(mouse_up(1, 1 << (1 + DOUBLE_CLICK)), vec![1 + DOUBLE_CLICK, 1]);
        assert_eq!(
            mouse_up(2, held_mask([false; 3], [false, false, true])),
            vec![2 + DOUBLE_CLICK, 2]
        );
        assert_eq!(mouse_up(0, held_mask([true; 3], [true; 3])), vec![DOUBLE_CLICK, 0]);
    }

    /// 0x00518A50: without the button's own double-click bit the test at 0x00518A98 jumps to 0x00518B27 and no double-click
    /// up is sent; another button's double-click bit does not count.
    #[test]
    fn mouse_up_0x00518a50_sends_no_double_up_without_its_bit() {
        assert_eq!(mouse_up(0, 0x01), vec![0]);
        assert_eq!(mouse_up(0, 0x20 | 0x40), vec![0]);
        assert_eq!(mouse_up(1, 0x10 | 0x02), vec![1]);
        assert_eq!(mouse_up(2, held_mask([false; 3], [true, true, false])), vec![2]);
    }

    /// 0x00518A50: the plain up is sent whatever the mask holds (0x00518B27), the button's plain bit clear or the whole
    /// mask empty too, and it is the last call.
    #[test]
    fn mouse_up_0x00518a50_plain_up_is_unconditional() {
        for button in 0..3 {
            assert_eq!(mouse_up(button, 0), vec![button]);
            assert_eq!(mouse_up(button, 0x77).last(), Some(&button));
        }
    }

    /// 0x00518A50 sends its ups at the point the caller gives (0x00518AA1, 0x00518B27): `StopMovie` 0x00511940's release of a
    /// held double click is at the pointer in the viewport, not at the origin.
    #[test]
    fn mouse_up_0x00518a50_is_at_the_callers_point() {
        assert_eq!(
            stop_movie(true, 0x10, (12, 34))[0],
            StopCall::Up {
                button: 0,
                at: (12, 34)
            }
        );
        assert_eq!(
            stop_movie(true, 0x04, (-3, 9))[0],
            StopCall::Up { button: 2, at: (-3, 9) }
        );
    }

    /// 0x00518A50 clears the whole held mask, every button's plain and double-click bits (0x00518B24, 0x00518BAC), whichever
    /// button is released and whatever was held.
    #[test]
    fn mouse_up_0x00518a50_clears_the_whole_mask() {
        let (held, double) = after_mouse_up([true, true, true], [true, true, true]);
        assert_eq!(held_mask(held, double), 0);
        let (held, double) = after_mouse_up([false, true, false], [false, false, true]);
        assert_eq!(held_mask(held, double), 0);
        // After the release, a second release finds no double-click bit.
        assert_eq!(mouse_up(0, held_mask(held, double)), vec![0]);
    }

    /// `SyncButtons` 0x00518BD0 releases a button held by its double-click bit alone (its masks 0x11, 0x44, 0x22 hold
    /// both bits), and 0x00518A50 then sends that button's double-click up before the plain one (0x00518A98).
    #[test]
    fn mouse_up_0x00518a50_from_sync_buttons_releases_a_double_click_hold() {
        let mask = held_mask([false; 3], [false, true, false]);
        assert_eq!(sync_buttons(mask, [false; 3]), vec![ButtonCall::Up(1)]);
        assert_eq!(mouse_up(1, mask), vec![1 + DOUBLE_CLICK, 1]);
    }

    /// `RemoveUnshownMovies` 0x00515320: a movie destroyed after it took a press is no longer the capture, nor in the hit
    /// list, so the next press goes to the movie in front alone and the pointer over the world is not over the interface
    /// (`MouseOverInterface` 0x00511420 counts the capture). Without it the capture held a movie no longer there.
    #[test]
    fn a_destroyed_movie_is_let_go_by_the_hit_list_the_drag_list_and_the_capture() {
        let shown = MovieInfo {
            flags: 0,
            state: STATE_SHOWN,
        };
        let movies = [shown; 3];
        let mut p = Pointer::default();
        p.send_mouse_moves((10, 10), vec![0, 2], &movies, [true, false, false]);
        p.mouse_down_targets(false);
        assert_eq!(p.capture, Some(2));
        p.drag.push(2);
        p.forget(2);
        assert_eq!(p.capture, None);
        assert_eq!(p.hits(), &[0]);
        assert!(p.drag.is_empty());
        // Another movie's state is left alone.
        p.forget(1);
        assert_eq!(p.hits(), &[0]);
        let mut over_world = Pointer {
            capture: Some(2),
            ..Default::default()
        };
        over_world.forget(2);
        assert!(!over_world.over_interface(true));
    }

    /// A pointer with movies under it, from a frame's moves (`SendMouseMoves` 0x00515680 sets the hit list at 0x005157D6).
    fn pointer_over(under: Vec<usize>) -> Pointer {
        let shown = MovieInfo {
            flags: 0,
            state: STATE_SHOWN,
        };
        let mut p = Pointer::default();
        p.send_mouse_moves((10, 10), under, &[shown; 3], [false; 3]);
        p
    }

    /// `MouseOverInterface` 0x00511420: with the manager's active byte (+0x15) clear, the answer is false (0x00511427 to
    /// 0x0051144C), whatever the hit list and the capture hold.
    #[test]
    fn mouse_over_interface_0x00511420_is_false_while_the_manager_is_inactive() {
        for under in [vec![], vec![1], vec![0, 2]] {
            for capture in [None, Some(1)] {
                let mut p = pointer_over(under.clone());
                p.capture = capture;
                assert!(!p.over_interface(false));
            }
        }
    }

    /// `MouseOverInterface` 0x00511420: while active, a movie in the hit list (+0x80 not empty, 0x00511436) is the pointer over
    /// the interface, with a capture or without.
    #[test]
    fn mouse_over_interface_0x00511420_is_true_with_a_movie_under_the_pointer() {
        for under in [vec![1], vec![0, 2]] {
            let mut p = pointer_over(under);
            assert!(p.over_interface(true));
            p.capture = Some(0);
            assert!(p.over_interface(true));
        }
    }

    /// `MouseOverInterface` 0x00511420: while active with an empty hit list, the capture (+0xA0, 0x00511438) alone makes it
    /// true; with neither it is false (0x00511441).
    #[test]
    fn mouse_over_interface_0x00511420_counts_the_capture_alone_and_is_false_with_neither() {
        let mut p = pointer_over(vec![]);
        assert!(!p.over_interface(true));
        p.capture = Some(2);
        assert!(p.over_interface(true));
    }

    /// The hit list `MouseOverInterface` 0x00511420 reads is the one `SendMouseMoves` 0x00515680 last set: a frame with nothing
    /// under the pointer takes the pointer off the interface, and the pointer leaving the viewport (`OUTSIDE`, 0x005156CD)
    /// empties the list.
    #[test]
    fn mouse_over_interface_0x00511420_follows_the_last_frames_hit_list() {
        let shown = MovieInfo {
            flags: 0,
            state: STATE_SHOWN,
        };
        let movies = [shown; 3];
        let mut p = pointer_over(vec![1]);
        assert!(p.over_interface(true));
        p.send_mouse_moves((20, 20), vec![], &movies, [false; 3]);
        assert!(!p.over_interface(true));
        p.send_mouse_moves((20, 20), vec![2], &movies, [false; 3]);
        assert!(p.over_interface(true));
        p.send_mouse_moves(OUTSIDE, vec![2], &movies, [false; 3]);
        assert!(!p.over_interface(true));
    }

    /// `DispatchMouseDown` 0x00512340: with no front, an empty drag list and no capture, the press goes nowhere (0x0051238A) and
    /// there is still no capture.
    #[test]
    fn dispatch_mouse_down_0x00512340_with_nothing_held_or_under_goes_nowhere() {
        let mut p = pointer_over(vec![]);
        assert!(p.mouse_down_targets(false).is_empty());
        assert_eq!(p.capture, None);
    }

    /// `DispatchMouseDown` 0x00512340: outside the viewport (`MouseToViewport` 0x00510850 answers `OUTSIDE`, 0x005123AA) the press
    /// goes to no movie, not even the front, the drag list or the capture, and the capture is left as it was.
    #[test]
    fn dispatch_mouse_down_0x00512340_outside_the_viewport_goes_nowhere_and_keeps_the_capture() {
        let view = Viewport {
            enabled: true,
            left: 0,
            top: 0,
            width: 100,
            height: 100,
        };
        assert_eq!(mouse_to_viewport((50, 150), Some(view)), OUTSIDE);
        let mut p = pointer_over(vec![0]);
        p.drag = vec![1];
        p.capture = Some(2);
        assert!(p.mouse_down_targets(true).is_empty());
        assert_eq!(p.capture, Some(2));
    }

    /// `DispatchMouseDown` 0x00512340: the front (the hit list's last) is pressed first (0x005123C6) and becomes the capture
    /// (0x00512469).
    #[test]
    fn dispatch_mouse_down_0x00512340_presses_the_front_first_and_makes_it_the_capture() {
        let mut p = pointer_over(vec![0, 2]);
        assert_eq!(p.mouse_down_targets(false), vec![2]);
        assert_eq!(p.capture, Some(2));
    }

    /// `DispatchMouseDown` 0x00512340: after the front, each drag-list movie in the list's order (0x0051243C), the front skipped
    /// where it is on the list (0x00512408).
    #[test]
    fn dispatch_mouse_down_0x00512340_presses_the_drag_list_in_order_but_the_front() {
        let mut p = pointer_over(vec![1]);
        p.drag = vec![2, 1, 0];
        assert_eq!(p.mouse_down_targets(false), vec![1, 2, 0]);
    }

    /// `DispatchMouseDown` 0x00512340: the capture is pressed last when it is not the front (0x0051245F), not at all when it is
    /// (0x00512452), and a second time when it is on the drag list as well.
    #[test]
    fn dispatch_mouse_down_0x00512340_presses_the_capture_last_unless_it_is_the_front() {
        let mut p = pointer_over(vec![0]);
        p.drag = vec![1];
        p.capture = Some(2);
        assert_eq!(p.mouse_down_targets(false), vec![0, 1, 2]);
        // The front is now the capture: pressed once.
        assert_eq!(p.mouse_down_targets(false), vec![0, 1]);
        let mut p = pointer_over(vec![0]);
        p.drag = vec![1];
        p.capture = Some(1);
        assert_eq!(p.mouse_down_targets(false), vec![0, 1, 1]);
    }

    /// `DispatchMouseDown` 0x00512340: with no front, the drag list and then the capture are pressed and the capture is kept
    /// (0x00512467 skips the store).
    #[test]
    fn dispatch_mouse_down_0x00512340_without_a_front_keeps_the_capture() {
        let mut p = pointer_over(vec![]);
        p.drag = vec![0];
        p.capture = Some(2);
        assert_eq!(p.mouse_down_targets(false), vec![0, 2]);
        assert_eq!(p.capture, Some(2));
        let mut p = pointer_over(vec![]);
        p.capture = Some(1);
        assert_eq!(p.mouse_down_targets(false), vec![1]);
        assert_eq!(p.capture, Some(1));
    }

    /// The capture a press makes is what the next events see: the release (`DispatchMouseUp` 0x00512480) reaches the pressed movie
    /// after the pointer has left it, and a press on another movie goes to it, then to the old capture, and takes the capture.
    #[test]
    fn dispatch_mouse_down_0x00512340_capture_is_seen_by_the_next_release_and_press() {
        let shown = MovieInfo {
            flags: 0,
            state: STATE_SHOWN,
        };
        let movies = [shown; 3];
        let mut p = pointer_over(vec![1]);
        assert_eq!(p.mouse_down_targets(false), vec![1]);
        // A button still down keeps the capture through the frame's moves (0x00515960).
        p.send_mouse_moves((30, 30), vec![], &movies, [true, false, false]);
        assert_eq!(p.mouse_up_targets(false), vec![1]);
        p.send_mouse_moves((30, 30), vec![2], &movies, [true, false, false]);
        assert_eq!(p.mouse_down_targets(false), vec![2, 1]);
        assert_eq!(p.capture, Some(2));
    }

    /// `DispatchMouseUp` 0x00512480: with no front, an empty drag list and no capture, the release goes nowhere (0x005124CA).
    #[test]
    fn dispatch_mouse_up_0x00512480_with_nothing_held_or_under_goes_nowhere() {
        let p = pointer_over(vec![]);
        assert!(p.mouse_up_targets(false).is_empty());
    }

    /// `DispatchMouseUp` 0x00512480: outside the viewport (`MouseToViewport` 0x00510850 answers `OUTSIDE`, 0x005124EA) the release
    /// goes to no movie, and the capture is left.
    #[test]
    fn dispatch_mouse_up_0x00512480_outside_the_viewport_goes_nowhere_and_keeps_the_capture() {
        let view = Viewport {
            enabled: true,
            left: 0,
            top: 0,
            width: 100,
            height: 100,
        };
        assert_eq!(mouse_to_viewport((50, -5), Some(view)), OUTSIDE);
        let mut p = pointer_over(vec![0]);
        p.drag = vec![1];
        p.capture = Some(2);
        assert!(p.mouse_up_targets(true).is_empty());
        assert_eq!(p.capture, Some(2));
    }

    /// `DispatchMouseUp` 0x00512480: the front (the hit list's last) is released first (0x00512501).
    #[test]
    fn dispatch_mouse_up_0x00512480_releases_the_front_first() {
        let p = pointer_over(vec![0, 2]);
        assert_eq!(p.mouse_up_targets(false), vec![2]);
    }

    /// `DispatchMouseUp` 0x00512480: after the front, each drag-list movie in the list's order (0x00512573), the front skipped
    /// where it is on the list (0x00512548).
    #[test]
    fn dispatch_mouse_up_0x00512480_releases_the_drag_list_in_order_but_the_front() {
        let mut p = pointer_over(vec![1]);
        p.drag = vec![2, 1, 0];
        assert_eq!(p.mouse_up_targets(false), vec![1, 2, 0]);
    }

    /// `DispatchMouseUp` 0x00512480: the capture is released last when it is not the front (0x005125AB), not at all when it is
    /// (0x005125A3), and a second time when it is on the drag list as well.
    #[test]
    fn dispatch_mouse_up_0x00512480_releases_the_capture_last_unless_it_is_the_front() {
        let mut p = pointer_over(vec![0]);
        p.drag = vec![1];
        p.capture = Some(2);
        assert_eq!(p.mouse_up_targets(false), vec![0, 1, 2]);
        p.capture = Some(0);
        assert_eq!(p.mouse_up_targets(false), vec![0, 1]);
        p.capture = Some(1);
        assert_eq!(p.mouse_up_targets(false), vec![0, 1, 1]);
    }

    /// `DispatchMouseUp` 0x00512480 leaves the capture: `MouseUp` 0x00518A50 has just cleared its whole held mask (0x00518BAC), so
    /// `IsHoldingButton` 0x00518510 is false and the clear at 0x005125BF is not reached; the capture is in front or not alike.
    #[test]
    fn dispatch_mouse_up_0x00512480_keeps_the_capture() {
        for under in [vec![], vec![2], vec![1]] {
            let mut p = pointer_over(under);
            p.capture = Some(1);
            p.mouse_up_targets(false);
            assert_eq!(p.capture, Some(1));
        }
        let (held, double) = after_mouse_up([true, true, false], [false, true, false]);
        assert_eq!(held_mask(held, double), 0);
    }

    /// After a release the capture is let go by the frame's moves once no button is down (`SendMouseMoves` 0x00515680, 0x00515960),
    /// and kept while another is; until then a release still reaches it after the pointer has left it.
    #[test]
    fn dispatch_mouse_up_0x00512480_capture_is_dropped_by_the_next_moves_with_no_button_down() {
        let shown = MovieInfo {
            flags: 0,
            state: STATE_SHOWN,
        };
        let movies = [shown; 3];
        let mut p = pointer_over(vec![1]);
        p.mouse_down_targets(false);
        p.send_mouse_moves((30, 30), vec![], &movies, [true, false, true]);
        assert_eq!(p.mouse_up_targets(false), vec![1]);
        p.send_mouse_moves((30, 30), vec![], &movies, [false, false, true]);
        assert_eq!(p.capture, Some(1));
        assert_eq!(p.mouse_up_targets(false), vec![1]);
        p.send_mouse_moves((30, 30), vec![], &movies, [false; 3]);
        assert_eq!(p.capture, None);
        assert!(p.mouse_up_targets(false).is_empty());
    }

    const SHOWN: MovieInfo = MovieInfo {
        flags: 0,
        state: STATE_SHOWN,
    };

    fn mv(movie: usize, to: (i32, i32)) -> Call {
        Call::Move { movie, to }
    }

    /// `SendMouseMoves` 0x00515680 outside the viewport (0x005156C7, 0x005156CD): each hit-list movie is let go in the list's
    /// order (0x0051570D), the list emptied (0x0051571B), and nothing more: no drag-list move, no capture move or sync, the
    /// capture kept with every button up.
    #[test]
    fn send_mouse_moves_0x00515680_outside_lets_the_hit_list_go_and_nothing_else() {
        let movies = [SHOWN; 3];
        let mut p = pointer_over(vec![0, 1]);
        p.drag = vec![2];
        p.capture = Some(1);
        let calls = p.send_mouse_moves(OUTSIDE, vec![2], &movies, [false; 3]);
        assert_eq!(calls, vec![mv(0, OFF_SCREEN), mv(1, OFF_SCREEN)]);
        assert!(p.hits().is_empty());
        assert_eq!(p.capture, Some(1));
        assert_eq!(p.drag, vec![2]);
    }

    /// `SendMouseMoves` 0x00515680: a movie of the old hit list not under the pointer now is let go (0x005157C5) before the moves
    /// of the new list; one still under it is not let go.
    #[test]
    fn send_mouse_moves_0x00515680_lets_go_the_movies_the_pointer_left_first() {
        let movies = [SHOWN; 3];
        let mut p = pointer_over(vec![0, 1]);
        let calls = p.send_mouse_moves((7, 8), vec![1, 2], &movies, [false; 3]);
        assert_eq!(calls, vec![mv(0, OFF_SCREEN), mv(2, (7, 8)), mv(1, (7, 8))]);
    }

    /// `SendMouseMoves` 0x00515680: the hit list is this frame's movies under the pointer, in the order given (0x005157D6).
    #[test]
    fn send_mouse_moves_0x00515680_makes_the_hit_list_the_frames_answer() {
        let movies = [SHOWN; 3];
        let mut p = pointer_over(vec![0, 1]);
        p.send_mouse_moves((7, 8), vec![2, 0], &movies, [false; 3]);
        assert_eq!(p.hits(), &[2, 0]);
        assert_eq!(p.front(), Some(0));
    }

    /// `SendMouseMoves` 0x00515680: the hit list is moved front to back; the modal movie (`FLAG_MODAL`) gets the point and those
    /// behind it are let go (0x00515826, the flag read after its move at 0x00515852).
    #[test]
    fn send_mouse_moves_0x00515680_lets_go_the_movies_behind_a_modal_one() {
        let modal = MovieInfo {
            flags: FLAG_MODAL,
            state: STATE_SHOWN,
        };
        let movies = [SHOWN, modal, SHOWN];
        let mut p = Pointer::default();
        let calls = p.send_mouse_moves((7, 8), vec![0, 1, 2], &movies, [false; 3]);
        assert_eq!(calls, vec![mv(2, (7, 8)), mv(1, (7, 8)), mv(0, OFF_SCREEN)]);
        // The modal movie in front: all behind are let go.
        let mut p = Pointer::default();
        let calls = p.send_mouse_moves((7, 8), vec![0, 2, 1], &movies, [false; 3]);
        assert_eq!(calls, vec![mv(1, (7, 8)), mv(2, OFF_SCREEN), mv(0, OFF_SCREEN)]);
    }

    /// `SendMouseMoves` 0x00515680: after the hit list, each drag-list movie gets the point in the list's order (0x005158AF), a
    /// movie also under the pointer, and one behind a modal movie, all the same.
    #[test]
    fn send_mouse_moves_0x00515680_moves_the_drag_list_inside() {
        let modal = MovieInfo {
            flags: FLAG_MODAL,
            state: STATE_SHOWN,
        };
        let movies = [SHOWN, modal, SHOWN];
        let mut p = Pointer {
            drag: vec![2, 0],
            ..Default::default()
        };
        let calls = p.send_mouse_moves((7, 8), vec![0, 1], &movies, [false; 3]);
        assert_eq!(
            calls,
            vec![mv(1, (7, 8)), mv(0, OFF_SCREEN), mv(2, (7, 8)), mv(0, (7, 8))]
        );
    }

    /// `SendMouseMoves` 0x00515680: a shown capture is moved last with the point (0x005158E1), then synced to the input's left,
    /// middle and right (0x00515959).
    #[test]
    fn send_mouse_moves_0x00515680_moves_then_syncs_a_shown_capture() {
        let movies = [SHOWN; 3];
        let mut p = Pointer {
            drag: vec![1],
            capture: Some(2),
            ..Default::default()
        };
        let down = [false, true, false];
        let calls = p.send_mouse_moves((7, 8), vec![0], &movies, down);
        assert_eq!(
            calls,
            vec![
                mv(0, (7, 8)),
                mv(1, (7, 8)),
                mv(2, (7, 8)),
                Call::Sync { movie: 2, down },
            ]
        );
    }

    /// `SendMouseMoves` 0x00515680: a shown capture is kept while any of the three buttons is down and dropped when none is
    /// (0x00515960, 0x00515966, 0x0051596C).
    #[test]
    fn send_mouse_moves_0x00515680_drops_a_shown_capture_with_no_button_down() {
        let movies = [SHOWN; 3];
        for down in [[true, false, false], [false, true, false], [false, false, true]] {
            let mut p = Pointer {
                capture: Some(1),
                ..Default::default()
            };
            p.send_mouse_moves((7, 8), vec![], &movies, down);
            assert_eq!(p.capture, Some(1));
        }
        let mut p = Pointer {
            capture: Some(1),
            ..Default::default()
        };
        p.send_mouse_moves((7, 8), vec![], &movies, [false; 3]);
        assert_eq!(p.capture, None);
    }

    /// `SendMouseMoves` 0x00515680: a capture not shown (`IsShown` 0x005184D0 false at 0x005158CE) is neither moved nor synced,
    /// and kept with every button up.
    #[test]
    fn send_mouse_moves_0x00515680_leaves_a_capture_not_shown() {
        let finished = MovieInfo {
            flags: 0,
            state: STATE_FINISHED,
        };
        let movies = [SHOWN, finished];
        let mut p = Pointer {
            capture: Some(1),
            ..Default::default()
        };
        let calls = p.send_mouse_moves((7, 8), vec![0], &movies, [false; 3]);
        assert_eq!(calls, vec![mv(0, (7, 8))]);
        assert_eq!(p.capture, Some(1));
    }

    /// The moves go through `SendMouseMove` 0x00518860: a finished movie (`STATE_FINISHED`) under the pointer or on the drag list
    /// is sent `OFF_SCREEN` though inside (0x00518890), and a movie behind a finished modal one is still let go.
    #[test]
    fn send_mouse_moves_0x00515680_a_finished_movie_is_moved_off_screen() {
        let finished_modal = MovieInfo {
            flags: FLAG_MODAL,
            state: STATE_FINISHED,
        };
        let movies = [SHOWN, finished_modal];
        let mut p = Pointer {
            drag: vec![1],
            ..Default::default()
        };
        let calls = p.send_mouse_moves((7, 8), vec![0, 1], &movies, [false; 3]);
        assert_eq!(calls, vec![mv(1, OFF_SCREEN), mv(0, OFF_SCREEN), mv(1, OFF_SCREEN)]);
    }

    /// `GuiMovie::SendMouseMove` 0x00518860: inside, not finished and with neither coordinate -1, the movie gets the pointer's
    /// own point (0x005188AA to 0x005188F5), the origin and a far corner too.
    #[test]
    fn send_mouse_move_0x00518860_sends_the_point_inside() {
        for point in [(7, 8), (0, 0), (1919, 1079)] {
            assert_eq!(mouse_move_target(point, true, STATE_SHOWN), point);
        }
    }

    /// `GuiMovie::SendMouseMove` 0x00518860: with inside clear the move is to the off-screen point (-999.0f on both axes, the
    /// float at 0x00AF56E4, 0x005188FD), whatever the point and the state.
    #[test]
    fn send_mouse_move_0x00518860_sends_off_screen_when_not_inside() {
        assert_eq!(OFF_SCREEN, (-999, -999));
        for state in [0, STATE_FINISHED, STATE_SHOWN] {
            for point in [(7, 8), (0, 0), OUTSIDE] {
                assert_eq!(mouse_move_target(point, false, state), OFF_SCREEN);
            }
        }
    }

    /// `GuiMovie::SendMouseMove` 0x00518860: a finished movie (state `STATE_FINISHED`, +0x38 == 1) is sent off screen though
    /// inside (0x00518895); any other state gets the point, shown or not.
    #[test]
    fn send_mouse_move_0x00518860_a_finished_movie_goes_off_screen() {
        assert_eq!(mouse_move_target((7, 8), true, STATE_FINISHED), OFF_SCREEN);
        for state in [0, STATE_SHOWN, 3] {
            assert_eq!(mouse_move_target((7, 8), true, state), (7, 8));
        }
    }

    /// `GuiMovie::SendMouseMove` 0x00518860: a -1 on either axis alone sends the move off screen though inside (0x005188A0,
    /// 0x005188A8); another negative coordinate is passed on.
    #[test]
    fn send_mouse_move_0x00518860_a_minus_one_coordinate_goes_off_screen() {
        assert_eq!(mouse_move_target((-1, 8), true, STATE_SHOWN), OFF_SCREEN);
        assert_eq!(mouse_move_target((7, -1), true, STATE_SHOWN), OFF_SCREEN);
        assert_eq!(mouse_move_target(OUTSIDE, true, STATE_SHOWN), OFF_SCREEN);
        assert_eq!(mouse_move_target((-2, 8), true, STATE_SHOWN), (-2, 8));
        assert_eq!(mouse_move_target((7, -5), true, STATE_SHOWN), (7, -5));
    }

    /// `GuiMovie::SendMouseMove` 0x00518860 sends one move a call (0x005188F5 or 0x0051893E): through `SendMouseMoves` 0x00515680
    /// each movie under the pointer, on the drag list or holding the capture gets one move each time it is walked.
    #[test]
    fn send_mouse_move_0x00518860_sends_one_move_a_call() {
        let movies = [SHOWN; 3];
        let mut p = pointer_over(vec![0]);
        p.drag = vec![1];
        p.capture = Some(2);
        let calls = p.send_mouse_moves((7, 8), vec![0], &movies, [true, false, false]);
        for movie in 0..3 {
            let moves = calls
                .iter()
                .filter(|c| matches!(c, Call::Move { movie: m, .. } if *m == movie))
                .count();
            assert_eq!(moves, 1);
        }
    }

    /// `GuiMovieSet::LayerLess` (0x00510900) orders the set by layer: the book's backing (2) under the inventory's pages (3),
    /// which multiply with it, and the navbar (4) over them, so a click on it is the navbar's; the tooltips (8) over all.
    #[test]
    fn layer_less_0x00510900_puts_the_book_under_the_pages_and_the_navbar_over_them() {
        let mut movies: Vec<String> = ["tooltips", "navbar", "inventory", "bookback", "floatylayer", "minimap"]
            .map(str::to_owned)
            .to_vec();
        in_layer_order(&mut movies);
        assert_eq!(
            movies,
            ["floatylayer", "minimap", "bookback", "inventory", "navbar", "tooltips"]
        );
    }

    /// `GuiMovieSet::Insert` (0x005145C0) puts a movie after those of its layer already there: the sort keeps the list's order
    /// within a layer (the quickbar and navbar, opened with the HUD, under the book's front and the item examine, opened later).
    #[test]
    fn insert_0x005145c0_keeps_the_open_order_within_a_layer() {
        let mut movies: Vec<String> = ["quickbar", "conversation", "navbar", "bookfront", "itemexamine"]
            .map(str::to_owned)
            .to_vec();
        in_layer_order(&mut movies);
        assert_eq!(
            movies,
            ["quickbar", "navbar", "bookfront", "itemexamine", "conversation"]
        );
    }
    use std::cell::RefCell;

    /// `GUISystem::GUISystem` 0x00524240 stores the GUI manager's screen rectangle at +0xF0 (0x00524374), so the first
    /// `HasViewportChanged` 0x00523A80 on a screen still that size, windowed, sees no change; a screen that changed since does.
    #[test]
    fn gui_system_0x00524240_starts_the_viewport_at_the_screen_rect() {
        let mut cache = ViewportCache::gui_system([0, 0, 1280, 720]);
        assert!(!cache.changed([0, 0, 1280, 720], false));
        let mut cache = ViewportCache::gui_system([0, 0, 1280, 720]);
        assert!(cache.changed([0, 0, 1920, 1080], false));
        let mut cache = ViewportCache::gui_system([0, 0, 1280, 720]);
        assert!(cache.changed([0, 0, 1280, 721], false));
    }

    /// `GUISystem::GUISystem` 0x00524240 clears the fullscreen byte +0x100 (0x00524384) whatever the window's mode: the
    /// first `HasViewportChanged` 0x00523A80 in a fullscreen window reports a change on the same rectangle, then none.
    #[test]
    fn gui_system_0x00524240_starts_the_viewport_windowed() {
        let mut cache = ViewportCache::gui_system([0, 0, 1280, 720]);
        assert!(cache.changed([0, 0, 1280, 720], true));
        assert!(!cache.changed([0, 0, 1280, 720], true));
        assert!(cache.changed([0, 0, 1280, 720], false));
    }

    /// `GUIJournal`'s constructor (0x007083F0) passes `b` 0xA (0x00708443): the click and the book's backing, nothing else.
    #[test]
    fn gui_journal_0x007083f0_scene_b_is_click_and_book() {
        assert_eq!(scene_b("journal"), SCENE_B_CLICK | SCENE_B_BOOK);
        assert_eq!(scene_b("journal") & (SCENE_B_WORLD_OFF | SCENE_B_OUTRO), 0);
    }

    /// `GUISkills::GUISkills` (0x0072FD10) passes b 0xA (0x0072FD62): the click and the book's backing, no world switch and
    /// no outro. The scene plays the movie `abilities` its show gives it (0x0072FBB0), so that movie carries the b; the file
    /// the constructor names, `skills`, is never a movie and has none.
    #[test]
    fn gui_skills_0x0072fd10_b_is_click_and_book_on_the_abilities_movie() {
        assert_eq!(scene_b("abilities"), SCENE_B_CLICK | SCENE_B_BOOK);
        assert_eq!(scene_b("abilities") & (SCENE_B_WORLD_OFF | SCENE_B_OUTRO), 0);
        assert_eq!(scene_b("skills"), 0);
    }

    /// `GUISkills::GUISkills` (0x0072FD10) passes flags 4 (0x0072FD60): not modal, and not run while the loading task runs.
    #[test]
    fn gui_skills_0x0072fd10_flags_are_4_not_modal_not_loading() {
        assert_eq!(scene_flags("abilities"), 4);
        assert_eq!(scene_flags("abilities") & (FLAG_MODAL | FLAG_LOADING), 0);
        assert!(!runs_in_load(true, scene_flags("abilities")));
        assert!(runs_in_load(false, scene_flags("abilities")));
        assert_eq!(scene_flags("skills"), 0);
    }

    /// `GUISpellsTalents::GUISpellsTalents` (0x00730080) passes b 0xA (0x007300D2), as GUISkills does (0x0072FD62): the
    /// click and the book's backing on the `abilities` movie its show gives it (0x0072FF10), no world switch, no outro.
    /// Its constructor names no file (0xADEF14, the empty string), which carries no b.
    #[test]
    fn gui_spells_talents_0x00730080_b_is_click_and_book_on_the_abilities_movie() {
        assert_eq!(scene_b("abilities"), SCENE_B_CLICK | SCENE_B_BOOK);
        assert_eq!(scene_b("abilities") & (SCENE_B_WORLD_OFF | SCENE_B_OUTRO), 0);
        assert_eq!(scene_b(""), 0);
        assert_eq!(scene_b("spellstalents"), 0);
    }

    /// `GUISpellsTalents::GUISpellsTalents` (0x00730080) passes flags 4 (0x007300D0): not modal, not run in a load.
    #[test]
    fn gui_spells_talents_0x00730080_flags_are_4_not_modal_not_loading() {
        assert_eq!(scene_flags("abilities"), 4);
        assert_eq!(scene_flags("abilities") & (FLAG_MODAL | FLAG_LOADING), 0);
        assert!(!runs_in_load(true, scene_flags("abilities")));
        assert!(runs_in_load(false, scene_flags("abilities")));
        assert_eq!(scene_flags(""), 0);
    }

    /// `GUIPopupLayer::GUIPopupLayer` (0x00709C30) builds its scene with b 0 and flags 0x20 (0x00709C82-0x00709C9B): modal,
    /// none of the show's switches.
    #[test]
    fn the_popup_layer_is_a_modal_scene_with_no_show_switches() {
        assert_eq!(scene_flags("popuplayer"), FLAG_MODAL);
        assert_eq!(scene_b("popuplayer"), 0);
    }

    /// `GUIScene::GUIScene` 0x00A55AC0 stores its 5th argument, `b`, at +0xA0 as given (0x00A55B4A): the world map's is
    /// the 8 `GUIWorldMap` pushes (0x0072ED30), the town loading screen's the 5 `GUILoading` pushes (0x00728A4C), the popup
    /// layer's the 0 of EBX (0x00709C84).
    #[test]
    fn gui_scene_0x00a55ac0_keeps_the_b_it_is_given() {
        assert_eq!(scene_b("worldmap"), SCENE_B_BOOK);
        assert_eq!(scene_b("worldmap"), 8);
        assert_eq!(scene_b("load_town"), SCENE_B_WORLD_OFF | SCENE_B_OUTRO);
        assert_eq!(scene_b("load_town"), 5);
        assert_eq!(scene_b("popuplayer"), 0);
    }

    /// `GUIScene::GUIScene` 0x00A55AC0 stores its 6th argument, the flags, at +0xA4 as given (0x00A55B59): the world map's
    /// 0x10 (0x0072ED2E), the town loading screen's 0x10 (0x00728A4A), the popup layer's 0x20 (0x00709C82).
    #[test]
    fn gui_scene_0x00a55ac0_keeps_the_flags_it_is_given() {
        assert_eq!(scene_flags("worldmap"), FLAG_LOADING);
        assert_eq!(scene_flags("load_town"), FLAG_LOADING);
        assert_eq!(scene_flags("popuplayer"), FLAG_MODAL);
        assert_eq!(FLAG_LOADING, 0x10);
        assert_eq!(FLAG_MODAL, 0x20);
    }

    /// `GUIScene::GUIScene` 0x00A55AC0 keeps `b` and the flags apart (+0xA0 and +0xA4): the world map's `b` 8 is not its
    /// flags 0x10, and the popup layer's flags 0x20 do not give it a `b`.
    #[test]
    fn gui_scene_0x00a55ac0_keeps_b_and_the_flags_apart() {
        assert_ne!(u32::from(scene_b("worldmap")), u32::from(scene_flags("worldmap")));
        assert_eq!(scene_b("popuplayer"), 0);
        assert_ne!(scene_flags("popuplayer"), 0);
    }

    /// `GUIWorldMap::GUIWorldMap` (0x0072ECE0) builds its scene from the name and file "WorldMap" (0x00B153A4, pushed at
    /// 0x0072ED0A and 0x0072ED18): the world map's movie has its own flags and b, not the 0 of a movie no scene is built from.
    #[test]
    fn gui_world_map_0x0072ece0_is_the_worldmap_movies_scene() {
        assert_ne!(scene_flags("worldmap"), 0);
        assert_ne!(scene_b("worldmap"), 0);
        assert_eq!(scene_flags("nosuchmovie"), 0);
        assert_eq!(scene_b("nosuchmovie"), 0);
    }

    /// 0x0072ECE0 passes flags 0x10 (0x0072ED2E): the loading flag alone, so the world map runs while the loading task runs
    /// (it is the screen of a travel's load) and is not modal.
    #[test]
    fn gui_world_map_0x0072ece0_flags_are_the_loading_flag_alone() {
        assert_eq!(scene_flags("worldmap"), FLAG_LOADING);
        assert_eq!(scene_flags("worldmap") & FLAG_MODAL, 0);
        assert!(runs_in_load(true, scene_flags("worldmap")));
        assert!(runs_in_load(false, scene_flags("worldmap")));
    }

    /// 0x0072ECE0 passes b 8 (0x0072ED30): the show (0x00A55820) puts the book's backing up, and neither switches the
    /// world off nor plays the click.
    #[test]
    fn gui_world_map_0x0072ece0_b_is_the_book_bit_alone() {
        assert_eq!(scene_b("worldmap"), SCENE_B_BOOK);
        assert_eq!(scene_b("worldmap") & SCENE_B_WORLD_OFF, 0);
        assert_eq!(scene_b("worldmap") & SCENE_B_CLICK, 0);
    }

    /// 0x0072ECE0's b has no outro bit, so `GUIScene`'s Close (0x00A55910, from `GUIWorldMap::Close` 0x0072EF40) closes the
    /// screen at once and the movie is finished, which sends WorldMapClosed: unlike a loading screen with an outro.
    #[test]
    fn gui_world_map_0x0072ece0_has_no_outro_so_every_close_finishes_it() {
        assert_eq!(scene_b("worldmap") & SCENE_B_OUTRO, 0);
        assert_ne!(scene_b("load_town") & SCENE_B_OUTRO, 0);
    }

    /// 0x00A55A70, the JNZ at 0x00A55A7E taken: an attribute that is not the scene's "Cached" brings no lookup, no read
    /// of the attribute and no call.
    #[test]
    fn gui_scene_on_notified_0x00a55a70_leaves_another_attribute_alone() {
        let asked = RefCell::new(Vec::new());
        let call = gui_scene_on_notified(
            false,
            || {
                asked.borrow_mut().push("cached");
                true
            },
            || {
                asked.borrow_mut().push("id");
                7
            },
        );
        assert_eq!(call, None);
        assert!(asked.borrow().is_empty());
    }

    /// 0x00A55A70: the id is asked for once (the call at 0x00A55A90) and before the attribute's value is read (the call
    /// at 0x00A55A96), which is read once.
    #[test]
    fn gui_scene_on_notified_0x00a55a70_looks_the_id_up_once_before_reading_cached() {
        for value in [true, false] {
            let asked = RefCell::new(Vec::new());
            gui_scene_on_notified(
                true,
                || {
                    asked.borrow_mut().push("cached");
                    value
                },
                || {
                    asked.borrow_mut().push("id");
                    7
                },
            );
            assert_eq!(*asked.borrow(), ["id", "cached"]);
        }
    }

    /// 0x00A55A70, the JZ at 0x00A55AA6 not taken: "Cached" set calls slot 0x50, CacheScene, with the id the lookup gave
    /// (pushed at 0x00A55AA5, which the decompile drops), the -1 of an unknown name too.
    #[test]
    fn gui_scene_on_notified_0x00a55a70_caches_a_scene_whose_cached_is_set() {
        assert_eq!(gui_scene_on_notified(true, || true, || 7), Some(SceneCache::Cache(7)));
        assert_eq!(gui_scene_on_notified(true, || true, || -1), Some(SceneCache::Cache(-1)));
    }

    /// 0x00A55A70, the JZ at 0x00A55AA6 taken: "Cached" clear calls slot 0x54, UncacheScene, with the id the lookup gave,
    /// the -1 of an unknown name too.
    #[test]
    fn gui_scene_on_notified_0x00a55a70_uncaches_a_scene_whose_cached_is_clear() {
        assert_eq!(
            gui_scene_on_notified(true, || false, || 7),
            Some(SceneCache::Uncache(7))
        );
        assert_eq!(
            gui_scene_on_notified(true, || false, || -1),
            Some(SceneCache::Uncache(-1))
        );
    }

    /// HideMovie 0x00511990: FindMovie 0x00511730 answering no movie (the branch at 0x005119A2) leaves nothing done.
    #[test]
    fn hide_movie_0x00511990_does_nothing_with_no_movie_found() {
        assert!(hide_movie(false).is_empty());
    }

    /// HideMovie 0x00511990: the move is sent with the inside flag 0 (0x005119A4), which SendMouseMove 0x00518860 sends to
    /// (-999, -999) (0x00518890 to 0x005188FD).
    #[test]
    fn hide_movie_0x00511990_moves_the_pointer_off_screen() {
        let calls = hide_movie(true);
        assert_eq!(calls.first(), Some(&HideCall::Move((-999, -999))));
        assert_eq!(OFF_SCREEN, (-999, -999));
        let moves = calls.iter().filter(|c| matches!(c, HideCall::Move(_))).count();
        assert_eq!(moves, 1);
    }

    /// HideMovie 0x00511990 with SendMouseMove 0x00518860: the flag is 0, so the move is off screen whatever the movie's
    /// state, a finished movie's too (the state test at 0x00518892 is not reached).
    #[test]
    fn hide_movie_0x00511990_move_is_the_one_send_mouse_move_makes_of_inside_false() {
        const { assert!(!HIDE_INSIDE) };
        for state in [0, STATE_FINISHED, STATE_SHOWN] {
            assert_eq!(mouse_move_target(HIDE_POINT, HIDE_INSIDE, state), OFF_SCREEN);
        }
        assert_eq!(hide_movie(true)[0], HideCall::Move(OFF_SCREEN));
    }

    /// HideMovie 0x00511990: one step of 0 seconds (the FLDZ at 0x005119C2, the call at 0x005119D2).
    #[test]
    fn hide_movie_0x00511990_steps_once_with_zero_time() {
        let steps: Vec<HideCall> = hide_movie(true)
            .into_iter()
            .filter(|c| matches!(c, HideCall::Step(_)))
            .collect();
        assert_eq!(steps, vec![HideCall::Step(0.0)]);
        assert_eq!(HIDE_STEP, 0.0);
    }

    /// HideMovie 0x00511990: Step is given 0 for the loading task's flag (0x005119C4), so its gate (0x0051ADD3) passes for a
    /// scene without the loading flag as for one with it: the step is among the calls with nothing about a load asked.
    #[test]
    fn hide_movie_0x00511990_steps_whatever_the_scene_and_the_load() {
        assert!(hide_movie(true).contains(&HideCall::Step(HIDE_STEP)));
        assert!(runs_in_load(false, 0));
        assert!(runs_in_load(false, FLAG_MODAL));
        assert!(runs_in_load(false, FLAG_LOADING));
    }

    /// DeliverTokens 0x00519B00: while the loading task runs, a movie whose scene lacks the loading flag (+0x24 bit 0x10) is
    /// given nothing (0x00519B38 jumps past the rounds and the clearing).
    #[test]
    fn deliver_tokens_0x00519b00_skips_a_scene_without_the_loading_flag_while_loading() {
        assert!(!runs_in_load(true, 0));
        assert!(!runs_in_load(true, FLAG_MODAL));
    }

    /// DeliverTokens 0x00519B00: with the loading task's flag zero, or a scene with the loading flag, the tokens are delivered.
    #[test]
    fn deliver_tokens_0x00519b00_delivers_outside_a_load_or_for_a_loading_scene() {
        assert!(runs_in_load(false, 0));
        assert!(runs_in_load(false, FLAG_MODAL));
        assert!(runs_in_load(true, FLAG_LOADING));
        assert!(runs_in_load(true, FLAG_LOADING | FLAG_MODAL));
    }

    /// HideMovie 0x00511990: the move (0x005119BD), then the step (0x005119D2), then SetActive(false) (0x005119DB), and
    /// nothing else: the movie is not finished or closed.
    #[test]
    fn hide_movie_0x00511990_moves_then_steps_then_makes_inactive() {
        assert_eq!(
            hide_movie(true),
            vec![
                HideCall::Move(OFF_SCREEN),
                HideCall::Step(HIDE_STEP),
                HideCall::Inactive
            ]
        );
    }

    /// StartDragging 0x005159A0: with a capture (+0xA0, 0x00515A17) SyncButtons is called on it with the input's left,
    /// middle and right (0x00515A2C-0x00515A32), even when the movie is already on the drag list.
    #[test]
    fn start_dragging_0x005159a0_syncs_the_capture_with_the_buttons() {
        let mut p = Pointer {
            capture: Some(1),
            ..Default::default()
        };
        assert_eq!(
            p.start_dragging(3, [true, false, true]),
            Some(Call::Sync {
                movie: 1,
                down: [true, false, true]
            })
        );
        // Already on the list: the sync still comes.
        assert_eq!(
            p.start_dragging(3, [false, true, false]),
            Some(Call::Sync {
                movie: 1,
                down: [false, true, false]
            })
        );
        assert_eq!(p.drag, vec![3]);
    }

    /// StartDragging 0x005159A0: with no capture nothing is synced (0x00515A1D), and the movie still joins the drag list.
    #[test]
    fn start_dragging_0x005159a0_without_a_capture_syncs_nothing_and_joins() {
        let mut p = Pointer::default();
        assert_eq!(p.start_dragging(2, [true, true, true]), None);
        assert_eq!(p.drag, vec![2]);
    }

    /// StartDragging 0x005159A0: the movie is pushed to the drag list's end only when VectorIndexOf answers -1
    /// (0x00515A4A, push_back 0x00515A56); the earlier entries keep their order.
    #[test]
    fn start_dragging_0x005159a0_joins_the_end_of_the_drag_list_once() {
        let mut p = Pointer {
            drag: vec![5, 2],
            ..Default::default()
        };
        p.start_dragging(7, [false; 3]);
        assert_eq!(p.drag, vec![5, 2, 7]);
        p.start_dragging(2, [false; 3]);
        assert_eq!(p.drag, vec![5, 2, 7]);
    }

    /// StartDragging 0x005159A0 -> SyncButtons 0x00518BD0: the buttons go in as left, middle, right, so a middle button
    /// down with nothing held is pressed as button 2, the engine's middle.
    #[test]
    fn start_dragging_0x005159a0_hands_sync_buttons_middle_second() {
        let mut p = Pointer {
            capture: Some(0),
            ..Default::default()
        };
        let Some(Call::Sync { down, .. }) = p.start_dragging(4, [false, true, false]) else {
            panic!("a capture is synced");
        };
        assert_eq!(sync_buttons(0, down), vec![ButtonCall::Down(2)]);
    }
}
