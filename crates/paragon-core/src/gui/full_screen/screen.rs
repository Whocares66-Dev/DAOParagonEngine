use crate::gui::scenes;

/// The scenes that can be on the full-screen stack: the book's screens, the menus, and the popup layer a box shown
/// outside the GUI mode puts there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Screen {
    /// No scene (the id -1).
    #[default]
    None,
    Inventory,
    CharacterRecord,
    LevelUp,
    /// The Escape menu (scene 0x14), and the screens it pushes over itself.
    MainMenu,
    SaveLoad,
    Journal,
    Map,
    WorldMap,
    /// The options (scene 0x11), pushed over the Escape menu or the start menu.
    Options,
    /// A merchant's store (scene 0x20), which OpenStore opens (#148).
    Store,
    /// The party picker (scene 0x1B, game mode 12), which ShowPartyPickerGUI opens (#147).
    PartyPicker,
    /// The Chanter's board (scene 0x16), which ShowChantersGUI opens (#153).
    Chanters,
    /// The tactics screen (scene 0x17, the book's).
    Tactics,
    /// The crafting screen (scene 0x26), which ShowCraftingGUI opens.
    Crafting,
    /// The credits (scene 0x3E), over the start menu.
    Credits,
    /// The skills (scene 0xD) and the spells or talents (scene 0xA): two scenes on one movie, `abilities`.
    Skills,
    SpellsTalents,
    /// The item examined (scene 0x3A, modal), pushed over the inventory, the store or the item upgrade.
    ItemExamine,
    /// The item upgrade (scene 0x25, the runes), which OpenItemUpgradeGUI opens.
    ItemUpgrade,
    /// The Fade map (scene 0x1F), which OpenFadeMap opens.
    FadeMap,
    /// FadeToBlackLoading (scene 0x22): the cover the party picker's exit shows before it closes.
    FadeToBlackLoading,
    /// The popup layer (scene 0x1E): the GUI mode's screen while a script's box is shown outside it
    /// (`ShowPendingDialogBox` 0x0060BA80), taken off without a close as the box closes (0x0060FB50).
    PopupLayer,
    /// Downloadable Content (`PRCContentManager`, scene 0x34), pushed over the start menu.
    PrcContentManager,
    /// A notification shown without pushing onto the navigation stack.
    AchievementUnlocked,
    /// Player Profile (GUICommunityFeatures).
    CommunityFeatures,
    /// Campaign selection (`NewGame`, scene 0x3F), pushed over the start menu when Awakening is enabled.
    NewGame,
}

/// Every full-screen scene, [`Screen::None`] apart.
pub const SCREENS: [Screen; 26] = [
    Screen::Inventory,
    Screen::CharacterRecord,
    Screen::LevelUp,
    Screen::MainMenu,
    Screen::SaveLoad,
    Screen::Journal,
    Screen::Map,
    Screen::WorldMap,
    Screen::Options,
    Screen::Store,
    Screen::PartyPicker,
    Screen::Chanters,
    Screen::Tactics,
    Screen::Crafting,
    Screen::Credits,
    Screen::Skills,
    Screen::SpellsTalents,
    Screen::ItemExamine,
    Screen::ItemUpgrade,
    Screen::FadeMap,
    Screen::FadeToBlackLoading,
    Screen::PopupLayer,
    Screen::PrcContentManager,
    Screen::AchievementUnlocked,
    Screen::CommunityFeatures,
    Screen::NewGame,
];

/// The menus Tab and Shift+Tab step through on PC, in order, wrapping (the ring the constructor fills at +0x1D4:
/// scenes 0, 8, 9, 0xF, 0x11, 0x14; 0x006164F8-0x0061671E).
pub const CYCLE: [Screen; 6] = [
    Screen::CharacterRecord,
    Screen::Inventory,
    Screen::Journal,
    Screen::Map,
    Screen::Options,
    Screen::MainMenu,
];

/// The console Book menu tabs cycled with LT / RT (`gp_bookback.gfx` `NavBar.FinalizeInstance`, left-to-right).
pub const CONSOLE_CYCLE: [Screen; 6] = [
    Screen::Journal,
    Screen::Map,
    Screen::Inventory,
    Screen::CharacterRecord,
    Screen::Skills,
    Screen::SpellsTalents,
];

impl Screen {
    /// The scene's id (script.ldf's `GUI_*`); -1 for none.
    pub const fn id(self) -> i32 {
        match self {
            Self::None => -1,
            Self::CharacterRecord => 0x00,
            Self::Inventory => 0x08,
            Self::Journal => 0x09,
            Self::SpellsTalents => 0x0A,
            Self::Skills => 0x0D,
            Self::Map => 0x0F,
            Self::WorldMap => 0x10,
            Self::Options => 0x11,
            Self::MainMenu => 0x14,
            Self::SaveLoad => 0x15,
            Self::Chanters => 0x16,
            Self::Tactics => 0x17,
            Self::PartyPicker => 0x1B,
            Self::PopupLayer => 0x1E,
            Self::FadeMap => 0x1F,
            Self::Store => 0x20,
            Self::FadeToBlackLoading => 0x22,
            Self::ItemUpgrade => 0x25,
            Self::Crafting => 0x26,
            Self::LevelUp => 0x2E,
            Self::PrcContentManager => 0x34,
            Self::AchievementUnlocked => scenes::ACHIEVEMENT_UNLOCKED,
            Self::CommunityFeatures => 0x38,
            Self::ItemExamine => 0x3A,
            Self::Credits => 0x3E,
            Self::NewGame => 0x3F,
        }
    }

    /// The scene of that id, none for one no full-screen scene has.
    pub fn of_id(id: i32) -> Self {
        SCREENS.into_iter().find(|s| s.id() == id).unwrap_or_default()
    }

    /// The scene's row in the constructor's table.
    pub fn scene(self) -> Option<&'static scenes::Scene> {
        scenes::by_id(self.id())
    }

    /// The scene's name, as the messages give it.
    pub fn name(self) -> &'static str {
        self.scene().map_or("", |s| s.name)
    }

    /// The scene's movie.
    pub fn movie(self) -> &'static str {
        self.scene().map_or("", |s| s.movie)
    }

    /// A book screen (its behaviour's book bit): the world blurred, the book drawn under it.
    pub fn book(self) -> bool {
        self.scene().is_some_and(|s| s.behaviour.book())
    }

    /// The name a scene's own movie gives it when it hides itself (`HideGUIScreen <class>`): the options' movie names
    /// its scene by its class, `OptionsMenu`; every other by the scene's name.
    pub fn class(self) -> &'static str {
        match self {
            Self::Options => OPTIONS_CLASS,
            other => other.name(),
        }
    }

    /// The scene a name is (`SceneIdByName` 0x00523ED0), or the options' class name, which its movie sends.
    pub fn named(name: &str) -> Option<Self> {
        let name = name.trim();
        if name == OPTIONS_CLASS {
            return Some(Self::Options);
        }
        let id = scenes::by_name(name)?.id;
        Some(Self::of_id(id)).filter(|s| *s != Self::None)
    }

    /// The scene a movie is (the skills' and the spells' share `abilities`: the skills' is answered); none for a movie
    /// that is no full-screen scene's.
    pub fn of_movie(movie: &str) -> Self {
        if movie == Self::Skills.movie() {
            return Self::Skills;
        }
        scenes::by_movie(movie).map_or(Self::None, |s| Self::of_id(s.id))
    }

    /// The menu after (`right`) or before this one in `cycle`, wrapping; none for a screen not in `cycle`.
    pub fn cycled_in(self, cycle: &[Self], right: bool) -> Option<Self> {
        let i = cycle.iter().position(|s| *s == self)?;
        let n = cycle.len();
        Some(cycle[if right { (i + 1) % n } else { (n + i - 1) % n }])
    }

    /// The menu after (`right`) or before this one in [`CYCLE`], wrapping; none for a screen not in it
    /// (`CycleFullScreenGUIRight` 0x00611890: (i + 1) mod n; Left 0x006117B0: (n + i - 1) mod n).
    pub fn cycled(self, right: bool) -> Option<Self> {
        self.cycled_in(&CYCLE, right)
    }
}

/// The class name the options' movie gives its scene (`OptionsMenu`).
const OPTIONS_CLASS: &str = "OptionsMenu";
