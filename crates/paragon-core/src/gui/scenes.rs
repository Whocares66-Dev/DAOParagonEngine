//! The game's scenes: every screen the interface can put up, as `DragonAgeGUISystem`'s constructor (0x00613B40) makes
//! them, sixty-one `GUIScene`s filed by id (`GUISystem::AddScene` 0x005240D0). A scene is a name (what the messages
//! that open and close screens give), the movie it plays, the layer its movie is drawn and hit-tested in, what its show
//! and close do besides (its behaviour mask), and the flags its movie's record is opened with.
//!
//! This table is the one place those facts are kept: the full-screen stack names its scenes by them
//! ([`super::full_screen`]), the scripts are told a scene's id as it is shown ([`super::system::gui_opened`]), and the
//! movies' host draws, steps and routes the pointer by a movie's layer and flags (paragon-gui's pointer rules ask
//! [`by_movie`]).
//!
//! What a scene's show and close do, in the exe's order (`GUIScene::OnShow` 0x00A55820, `GUIScene::Close` 0x00A55910;
//! every panel's own show and close ends in these):
//! 1. show: the world's drawing off for a scene with [`Behaviour::world_off`]; its movie opened on its layer; the
//!    "Click" sound for [`Behaviour::click`]; the scene marked shown; the book's back raised for [`Behaviour::book`];
//! 2. close: the world's drawing back; the movie played out (`PlayScene("Outro")`) for [`Behaviour::outro`], else
//!    closed at once; the scene marked not shown either way; the book's back let go.

/// What a scene's show and close also do: its `b` (`GUIScene` +0xA0, the constructor's fourth argument), whose bits the
/// show and the close each test on their own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Behaviour(u8);

/// The bit of a scene's behaviour that has the world not drawn while it is up: `GUIScene::OnShow` tests it at
/// 0x00A55850, `GUIScene::Close` at 0x00A55919.
pub const SCENE_B_WORLD_OFF: u8 = 1;
/// The bit whose scene plays the interface sound row 2, "Click", as it is shown: tested at 0x00A5587C.
pub const SCENE_B_CLICK: u8 = 2;
/// The bit whose scene goes by its movie's Outro: tested at 0x00A55934.
pub const SCENE_B_OUTRO: u8 = 4;
/// The bit of the book's screens: tested at 0x00A558BF as the scene is shown, at 0x00A5595E as it closes.
pub const SCENE_B_BOOK: u8 = 8;

impl Behaviour {
    pub const fn bits(self) -> u8 {
        self.0
    }

    /// The world is not drawn while the scene is up (the loading screens).
    pub const fn world_off(self) -> bool {
        self.0 & SCENE_B_WORLD_OFF != 0
    }

    /// The book's sound plays as the scene is shown.
    pub const fn click(self) -> bool {
        self.0 & SCENE_B_CLICK != 0
    }

    /// The scene goes by its movie's Outro, not at once.
    pub const fn outro(self) -> bool {
        self.0 & SCENE_B_OUTRO != 0
    }

    /// The book is drawn behind the scene and the world blurred.
    pub const fn book(self) -> bool {
        self.0 & SCENE_B_BOOK != 0
    }
}

/// The flags a scene's movie record is opened with (`GUIScene` +0xA4, copied to the record's +0x24 by `OpenScreen`
/// 0x00523BF0).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MovieFlags(u8);

/// A record flag: the scene is started again on every open (`GuiMovie::Rewind` 0x00518E00).
pub const FLAG_RESTART: u8 = 0x04;
/// A record flag: the movie runs while the loading task runs (`GuiMovie::Step` 0x0051ADA0, `DeliverTokens` 0x00519B00).
pub const FLAG_LOADING: u8 = 0x10;
/// A record flag: the movies under it get the mouse disabled (`SendMouseMoves` 0x00515680).
pub const FLAG_MODAL: u8 = 0x20;

impl MovieFlags {
    pub const fn bits(self) -> u8 {
        self.0
    }
}

/// One of the constructor's scenes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scene {
    /// Its id (script.ldf's `GUI_*`, what EVENT_TYPE_GUI_OPENED gives the scripts).
    pub id: i32,
    /// Its name (+0x58), what `SceneIdByName` (0x00523ED0) matches a message's argument against.
    pub name: &'static str,
    /// Its movie's file, without `.gfx` (`Filename`, +0x74), as Paragon's host names the movie.
    pub movie: &'static str,
    /// The layer its movie is drawn and hit in (+0x9C; the movie record's +0x2C).
    pub layer: u8,
    pub behaviour: Behaviour,
    pub flags: MovieFlags,
}

const fn row(id: i32, name: &'static str, movie: &'static str, layer: u8, b: u8, flags: u8) -> Scene {
    Scene {
        id,
        name,
        movie,
        layer,
        behaviour: Behaviour(b),
        flags: MovieFlags(flags),
    }
}

/// The scenes' ids the rest of the interface names (script.ldf's `GUI_*`).
pub const CHARACTER_RECORD: i32 = 0x00;
pub const CHARGEN: i32 = 0x01;
pub const CONVERSATION: i32 = 0x04;
pub const INVENTORY: i32 = 0x08;
pub const LOADING: i32 = 0x0E;
pub const START_MENU: i32 = 0x12;
pub const DEATH_SCREEN: i32 = 0x13;
pub const ARMY_CONTROL: i32 = 0x1C;
pub const LIGHT_LOADING: i32 = 0x21;
pub const SAVING: i32 = 0x24;
pub const NAV_BAR: i32 = 0x28;
pub const QUICKBAR: i32 = 0x29;
pub const MINIMAP: i32 = 0x2A;
pub const PORTRAITS: i32 = 0x2B;
pub const NOTIFICATIONS: i32 = 0x2C;
pub const ACHIEVEMENT_UNLOCKED: i32 = 0x37;
pub const TOOLTIPS: i32 = 0x2D;
pub const LEVEL_UP: i32 = 0x2E;
pub const FLOATY_LAYER: i32 = 0x2F;
pub const SLIDESHOW: i32 = 0x30;
pub const BOOK_BACK: i32 = 0x3B;
pub const BOOK_FRONT: i32 = 0x3C;

/// The HUD's seven scenes, in the order `ShowHud` (0x00606CA0), `CloseHud` (0x00606CF0) and `HideHud` (0x00606D50) take
/// them.
pub const HUD: [i32; 7] = [
    FLOATY_LAYER,
    NAV_BAR,
    ARMY_CONTROL,
    MINIMAP,
    PORTRAITS,
    QUICKBAR,
    NOTIFICATIONS,
];

/// The constructor's sixty-one scenes (DAOLib dev/GUI.md "Table of the 61 scenes", checked from the constructor calls):
/// id, name, movie, layer, behaviour, flags. The skills' and the spells' scenes play `abilities`, the file their shows
/// give them (`GUISkills::OnShow` 0x0072FBB0, `GUISpellsTalents::OnShow` 0x0072FF10), not their constructors'
/// (`skills`, which the install has not, and none).
pub static SCENES: [Scene; 61] = [
    row(0x00, "CharacterRecord", "characterrecord", 3, 10, 0),
    row(0x01, "CharGen", "chargen", 3, 0, 0),
    row(0x03, "ContextMenu", "contextmenu", 7, 0, 0),
    row(0x04, "Conversation", "conversation", 5, 0, 0),
    row(0x05, "Cutscene", "cutscene", 5, 0, 0),
    row(0x06, "Debug", "debug", 8, 0, 0),
    row(0x07, "Main", "mainui", 1, 0, 0),
    row(0x08, "Inventory", "inventory", 3, 8, 0),
    row(0x09, "Journal", "journal", 3, 10, 0),
    row(0x0A, "SpellsTalents", "abilities", 3, 10, 4),
    row(0x0D, "Skills", "abilities", 3, 10, 4),
    row(0x0E, "Loading", "load_town", 8, 5, 0x10),
    row(0x0F, "Map", "map", 3, 10, 0),
    row(0x10, "WorldMap", "worldmap", 3, 8, 0x10),
    row(0x11, "Options", "optionsmenu", 6, 0, 0),
    row(0x12, "StartMenu", "startmenu2", 3, 0, 0),
    row(0x13, "DeathScreen", "deathscreen", 5, 0, 0),
    row(0x14, "MainMenu", "mainmenu", 5, 0, 0x20),
    row(0x15, "SaveLoad", "saveload", 5, 0, 0),
    row(0x16, "Chanters", "chanters", 3, 0, 0),
    row(0x17, "Tactics", "tactics", 3, 8, 0),
    row(0x18, "GeneralScoreboard", "generalscoreboard", 5, 0, 0),
    row(0x19, "ChampionshipScoreboard", "championshipscoreboard", 5, 0, 0),
    row(0x1A, "TournamentScoreboard", "tournamentscoreboard", 5, 0, 0),
    row(0x1B, "PartyPicker", "partypicker", 3, 0, 0),
    row(0x1C, "ArmyControl", "armycontrol", 1, 0, 0),
    row(0x1D, "DebugOptions", "debugoptions", 8, 0, 0),
    row(0x1E, "PopupLayer", "popuplayer", 7, 0, 0x20),
    row(0x1F, "FadeMap", "fademap", 3, 0, 0),
    row(0x20, "Store", "store", 3, 10, 0),
    row(0x21, "LightLoading", "load_light", 8, 1, 0x10),
    // The constructor passes 0 and then adds 4 (`add [esi+0xA0], ebx` with ebx 4, 0x00728F4E and 0x00728F60).
    row(0x22, "FadeToBlackLoading", "load_fade", 8, 4, 0),
    row(0x23, "CustomLoading", "load_custom", 8, 1, 0x10),
    row(0x24, "Saving", "savescreen", 8, 6, 0x20),
    row(0x25, "ItemUpgrade", "itemupgrade", 3, 0, 0),
    row(0x26, "Crafting", "crafting", 3, 8, 0),
    row(0x27, "Login", "login", 6, 0, 0x20),
    row(0x28, "NavBar", "navbar", 4, 0, 0),
    row(0x29, "Quickbar", "quickbar", 4, 0, 0),
    row(0x2A, "Minimap", "minimap", 1, 0, 0),
    row(0x2B, "Portraits", "portraits", 1, 0, 0),
    row(0x2C, "Notifications", "notifications", 7, 0, 0),
    row(0x2D, "Tooltips", "tooltips", 8, 0, 0),
    row(0x2E, "LevelUp", "levelup", 3, 8, 0),
    row(0x2F, "FloatyLayer", "floatylayer", 0, 0, 0),
    row(0x30, "Slideshow", "slideshow", 5, 0, 0),
    row(0x31, "LoginConnecting", "loginconnecting", 7, 0, 0x20),
    row(0x32, "PurchaseConfirm", "purchaseconfirm", 6, 0, 0x20),
    row(0x33, "LoginNewAccount", "loginnewaccount", 6, 0, 0x20),
    row(0x34, "PRCContentManager", "prccontentmanager", 5, 0, 0x20),
    row(0x35, "LoginViewTOS", "loginviewtos", 7, 0, 0x20),
    row(0x36, "GUIScreenshots", "guiscreenshots", 5, 0, 0x22),
    row(
        ACHIEVEMENT_UNLOCKED,
        "GUIAchievementUnlocked",
        "guiachievementunlocked",
        7,
        2,
        0,
    ),
    row(0x38, "GUICommunityFeatures", "guicommunityfeatures", 6, 0, 0x22),
    row(0x39, "ContentInstalling", "contentinstalling", 7, 0, 0x20),
    row(0x3A, "ItemExamine", "itemexamine", 4, 0, 0x20),
    row(0x3B, "BookBack", "bookback", 2, 0, 0),
    row(0x3C, "BookFront", "bookfront", 4, 0, 0),
    row(0x3D, "PurchasingContent", "purchasingcontent", 7, 0, 0x20),
    row(0x3E, "Credits", "credits", 6, 0, 0x20),
    row(0x3F, "NewGame", "newgame", 6, 0, 0x20),
];

#[derive(Clone, Copy)]
enum SceneText {
    Name,
    Movie,
}

impl SceneText {
    const fn get(self, scene: &Scene) -> &'static str {
        match self {
            Self::Name => scene.name,
            Self::Movie => scene.movie,
        }
    }

    /// Build a stable index at compile time, retaining table order for movies shared by two scenes.
    const fn index(self) -> [usize; SCENES.len()] {
        let mut order = [0; SCENES.len()];
        let mut row = 1;
        while row < order.len() {
            let text = self.get(&SCENES[row]);
            let mut at = row;
            while at > 0 && text_before(text, self.get(&SCENES[order[at - 1]])) {
                order[at] = order[at - 1];
                at -= 1;
            }
            order[at] = row;
            row += 1;
        }
        order
    }

    fn lookup(self, order: &[usize], text: &str) -> Option<&'static Scene> {
        let at = order.partition_point(|&row| self.get(&SCENES[row]) < text);
        let scene = &SCENES[*order.get(at)?];
        (self.get(scene) == text).then_some(scene)
    }
}

/// Byte ordering matches `str` comparison in the lookup.
const fn text_before(left: &str, right: &str) -> bool {
    let (left, right) = (left.as_bytes(), right.as_bytes());
    let mut at = 0;
    while at < left.len() && at < right.len() {
        if left[at] != right[at] {
            return left[at] < right[at];
        }
        at += 1;
    }
    left.len() < right.len()
}

static BY_NAME: [usize; SCENES.len()] = SceneText::Name.index();
static BY_MOVIE: [usize; SCENES.len()] = SceneText::Movie.index();

/// The scene filed under an id (`GUISystem::Scene` 0x00523FD0); none for an id no scene has.
pub fn by_id(id: i32) -> Option<&'static Scene> {
    SCENES.binary_search_by_key(&id, |s| s.id).ok().map(|row| &SCENES[row])
}

/// The scene a name is (`SceneIdByName` 0x00523ED0: the scenes' names compared whole).
pub fn by_name(name: &str) -> Option<&'static Scene> {
    SceneText::Name.lookup(&BY_NAME, name)
}

/// The scene whose movie this is: the first of the two that share `abilities` (the skills' scene comes after the
/// spells' in the table, so the spells' row is the one answered). None for a movie no scene plays.
pub fn by_movie(movie: &str) -> Option<&'static Scene> {
    SceneText::Movie.lookup(&BY_MOVIE, movie)
}

/// The row of the interface sounds a scene with [`Behaviour::click`] plays as it is shown (the `PUSH 0x2` at
/// 0x00A55898, `GUIManager::PlayGUISound`'s row).
pub const SCENE_SHOW_SOUND_ROW: i32 = 2;
/// The sound's name in that row (the wide string at 0xB05DAC, pushed at 0x00A55885).
pub const SCENE_SHOW_SOUND: &str = "Click";

/// What `GUIScene::OnShow` does besides showing the scene's movie, in the exe's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SceneShow {
    /// The world is not drawn (the graphics' slot 0x98 with 0, 0x00A55869), before the movie is shown.
    pub world_off: bool,
    /// The interface sound [`SCENE_SHOW_SOUND_ROW`], [`SCENE_SHOW_SOUND`] is played (0x00A558A9), after the movie is
    /// shown.
    pub click: bool,
    /// `SetShowBookBack(true)` (0x00A558E9), then `ShowScene` of the book's back (0x00A558FB), after the scene is
    /// marked shown.
    pub book_back_up: bool,
}

/// `GUI::GUIScene::OnShow` 0x00A55820 by the scene's behaviour mask: each bit read on its own.
pub fn gui_scene_on_show(b: u8) -> SceneShow {
    let b = Behaviour(b);
    SceneShow {
        world_off: b.world_off(),
        click: b.click(),
        book_back_up: b.book(),
    }
}

/// How `GUIScene::Close` takes a scene's movie down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneLeave {
    /// `GUISystem::CloseScreen` (0x00A5595C): the movie is finished and dropped at once.
    CloseScreen,
    /// `PlayOutro` (0x00A5594F): the movie plays its Outro and is dropped when it names itself to be stopped.
    PlayOutro,
}

/// What `GUIScene::Close` does, in the exe's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SceneClose {
    /// The world is drawn again (the graphics' slot 0x98 with 1, 0x00A55932), before the movie is touched.
    pub world_on: bool,
    pub leave: SceneLeave,
    /// `SetShowBookBack(false)` follows (0x00A55987).
    pub book_back_off: bool,
}

/// `GUI::GUIScene::Close` 0x00A55910 by the scene's behaviour mask: each bit read on its own; the scene is not shown
/// after it whichever way its movie goes.
pub fn gui_scene_close(b: u8) -> SceneClose {
    let b = Behaviour(b);
    SceneClose {
        world_on: b.world_off(),
        leave: if b.outro() {
            SceneLeave::PlayOutro
        } else {
            SceneLeave::CloseScreen
        },
        book_back_off: b.book(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The constructor files sixty-one scenes, each under its own id (`AddScene` 0x005240D0 refuses an id taken), and
    /// each name is found back by `SceneIdByName`.
    #[test]
    fn dragon_age_gui_system_files_sixty_one_scenes_each_under_its_own_id() {
        let mut ids: Vec<i32> = SCENES.iter().map(|s| s.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 61);
        for s in &SCENES {
            assert_eq!(by_name(s.name).map(|f| f.id), Some(s.id), "{}", s.name);
            assert_eq!(by_id(s.id).map(|f| f.name), Some(s.name));
            assert_eq!(by_movie(s.movie), SCENES.iter().find(|scene| scene.movie == s.movie));
        }
        for id in [-1, 0x02, 0x0B, 0x0C, 0x40] {
            assert_eq!(by_id(id), None);
        }
        assert_eq!(by_name("NoSuch"), None);
        assert_eq!(by_name("inventory"), None, "names are matched whole, as written");
        assert_eq!(by_movie("Abilities"), None);
    }

    /// The scenes' behaviour masks, as their constructors give them: the book's screens 8 or 10, the saving screen 6,
    /// the achievement's 2, Loading 5, LightLoading 1, FadeToBlackLoading 4.
    #[test]
    fn the_behaviour_masks_are_the_constructors() {
        let b = |id| by_id(id).unwrap().behaviour;
        assert!(b(INVENTORY).book() && !b(INVENTORY).click());
        assert!(b(CHARACTER_RECORD).book() && b(CHARACTER_RECORD).click());
        assert!(b(SAVING).outro() && b(SAVING).click() && !b(SAVING).world_off());
        assert!(b(LOADING).world_off() && b(LOADING).outro());
        assert!(b(LIGHT_LOADING).world_off() && !b(LIGHT_LOADING).outro());
        assert_eq!(b(0x22).bits(), SCENE_B_OUTRO);
        assert_eq!(b(0x37).bits(), SCENE_B_CLICK);
        assert_eq!(b(START_MENU).bits(), 0);
    }

    /// The flags of the movie records: the loading screens and the world map run while loading, the menus and the popup
    /// layer are modal, the skills' and the spells' scenes restart on each open.
    #[test]
    fn the_movie_flags_are_the_constructors() {
        let f = |movie| by_movie(movie).unwrap().flags.bits();
        for movie in ["load_town", "worldmap", "load_light", "load_custom"] {
            assert_ne!(f(movie) & FLAG_LOADING, 0, "{movie}");
        }
        for movie in ["mainmenu", "popuplayer", "savescreen", "itemexamine", "credits"] {
            assert_ne!(f(movie) & FLAG_MODAL, 0, "{movie}");
        }
        assert_eq!(f("abilities"), FLAG_RESTART);
        assert_eq!(f("guiscreenshots"), 0x22);
        assert_eq!(f("quickbar"), 0);
    }

    /// Each bit of the show and the close is read on its own (0x00A55850, 0x00A5587C, 0x00A558BF; 0x00A55919,
    /// 0x00A55934, 0x00A5595E), and what the show switches off the close of the same mask gives back.
    #[test]
    fn the_show_and_the_close_follow_each_bit_on_its_own() {
        for b in 0..16u8 {
            let (show, close) = (gui_scene_on_show(b), gui_scene_close(b));
            assert_eq!(show.world_off, b & 1 != 0, "b {b}");
            assert_eq!(show.click, b & 2 != 0, "b {b}");
            assert_eq!(show.book_back_up, b & 8 != 0, "b {b}");
            assert_eq!(close.world_on, b & 1 != 0, "b {b}");
            assert_eq!(close.leave == SceneLeave::PlayOutro, b & 4 != 0, "b {b}");
            assert_eq!(close.book_back_off, b & 8 != 0, "b {b}");
        }
    }

    /// The HUD's seven are plain scenes of the HUD's layers, the floaty layer under them all.
    #[test]
    fn the_huds_seven_scenes() {
        let movies: Vec<&str> = HUD.iter().map(|id| by_id(*id).unwrap().movie).collect();
        assert_eq!(
            movies,
            [
                "floatylayer",
                "navbar",
                "armycontrol",
                "minimap",
                "portraits",
                "quickbar",
                "notifications"
            ]
        );
        assert_eq!(by_id(FLOATY_LAYER).unwrap().layer, 0);
    }
}
