//! The data tree the game's interface reads (issue #19): `Party.Members.0.Attributes.7.Current`,
//! `GUI.SelectedChar.Stats.QuickSlots.3`, ... The engine's is `SmartData::TokenManager`, a tree of named objects whose
//! attributes answer as text and as a number; a path is walked by splitting on `.`, a list's member by its number, and a
//! path that is not there answers null. This is a snapshot of what the script world holds, made once a frame, and the
//! lookup over it (lib-agent-2's `dev` notes, 2026-10-18: `gui2-paths`).

use std::collections::HashMap;
use std::collections::HashSet;

mod designer_tags;
mod full_screen;
mod get;
mod paths;
mod selected_char;
#[cfg(test)]
pub(crate) mod tests_support;

pub use super::views::{
    BookBack, ChainView, CodexGroupView, CodexView, ContainerView, ConversationView, ExternalDrag, GroupView,
    HeroEntry, Hud, Invoke, ItemView, JournalView, Member, PaperdollView, PinView, QuestView, SaveEntry, SaveView,
    Slot, StoreView, effect_icons, number,
};

/// Which full-screen screen the engine has up (`GameModeGUI`'s full-screen id): the book's scenes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Screen {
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
    /// The options (scene 0x11), pushed over the Escape menu.
    Options,
    /// A merchant's store (scene 0x20), which OpenStore opens (#148).
    Store,
    /// The party picker (scene 0x1B, game mode 12), which ShowPartyPickerGUI opens (#147).
    PartyPicker,
    /// The Chanter's board (scene 0x16), which ShowChantersGUI opens (#153).
    Chanters,
    /// The tactics screen (scene 0x17, the book's), the navbar's and the key's (gui_tactics.rs).
    Tactics,
    /// The crafting screen (scene 0x26), which ShowCraftingGUI opens (gui_crafting.rs).
    Crafting,
    /// The credits (scene 62, 0x3E), over the start menu (gui_credits.rs).
    Credits,
    /// The skills (scene 0xD) and the spells or talents (scene 0xA): two scenes on one movie, `abilities` (gui_abilities.rs).
    Skills,
    SpellsTalents,
    /// The item examined (scene 0x3A, layer 4, modal), pushed over the inventory, the store or the item upgrade by their
    /// radial menu's Inspect (gui_examine.rs).
    ItemExamine,
    /// The item upgrade (scene 0x25, the runes), which OpenItemUpgradeGUI opens (gui_upgrade.rs).
    ItemUpgrade,
    /// The Fade map (scene 0x1F), which OpenFadeMap opens (gui_fademap.rs).
    FadeMap,
    /// FadeToBlackLoading (scene 0x22, `load_fade`): the cover the party picker's exit shows before it closes (party.rs).
    FadeToBlackLoading,
}

/// `GUI.SelectedBookPage` with no book page open: `DragonAgeGUISystem`'s constructor (0x00613B40) makes the attribute
/// (+0x138) from -1 (0x00613B99).
const NO_BOOK_PAGE: i32 = -1;

/// The exe's build number: `BuildVersion::BuildVersion` (0x004DF4E0) writes 0x33CF into the object
/// `EngineServices::GetBuildVersion` (0x004BFFA0) hands out.
const BUILD_VERSION: u32 = 0x33CF;

/// `Client.VersionString`, which the start menu shows as it is (StartMenu.as, `Version_init`):
/// `CClientExoApp::Initialize` (0x005DB7F0) formats the build number into the attribute at client +0x74 with the wide
/// format "v%d" at 0x00B00968 (0x005DC0E7..0x005DC0FC).
fn version_string() -> String {
    format!("v{BUILD_VERSION}")
}

/// The menus Tab and Shift+Tab step through, in order, wrapping (the ring DragonAgeGUISystem's constructor fills at +0x1D4:
/// scenes 0, 8, 9, 0xF, 0x11, 0x14; 0x006164F8-0x0061671E).
pub const CYCLE: [Screen; 6] = [
    Screen::CharacterRecord,
    Screen::Inventory,
    Screen::Journal,
    Screen::Map,
    Screen::Options,
    Screen::MainMenu,
];

impl Screen {
    /// The menu after (`right`) or before this one in [`CYCLE`], wrapping; none for a screen not in it, which does not
    /// cycle (HandleMessage_CycleFullScreenGUIRight 0x00611890: (i + 1) mod n; Left 0x006117B0: (n + i - 1) mod n).
    pub fn cycled(self, right: bool) -> Option<Self> {
        let i = CYCLE.iter().position(|s| *s == self)?;
        let n = CYCLE.len();
        Some(CYCLE[if right { (i + 1) % n } else { (n + i - 1) % n }])
    }

    /// The scene's name as `ToggleFullScreenGUI` is given it.
    pub fn name(self) -> &'static str {
        super::scenes::def(self).name
    }

    /// The screen a name is given for.
    pub fn named(name: &str) -> Option<Self> {
        super::scenes::named(name)
    }

    /// The movie that is the screen's scene (GUI.md's table of scenes).
    pub fn movie(self) -> &'static str {
        super::scenes::def(self).movie
    }

    /// The scene class the movie registers (`GUISystem.InitMovie(<class>)`), whose `FinishScene` the engine calls on a hide.
    pub fn class(self) -> &'static str {
        super::scenes::def(self).class
    }

    /// Whether the scene is shown with the book (GUI.md: scene bit 8): the world behind it blurred, the book drawn under it.
    pub fn book(self) -> bool {
        super::scenes::def(self).book
    }
}

#[derive(Default)]
pub struct Tree {
    /// The last menu of the ring shown ([`Tree::remember_ring`]).
    pub last_ring: Option<Screen>,
    /// The save and load screens' data.
    pub saves: SaveView,
    /// The floaty layer's lists not yet given to its movie (floaty.rs), whether the movie is there to take them, and the
    /// stage size it told (`GUI.UpdateFloatyLayerStageSize`).
    pub floaty: super::floaty::Batch,
    pub floaty_ready: bool,
    pub floaty_stage: Option<(f32, f32)>,
    /// The area map's and the world map's data (gui_map.rs).
    pub mapview: super::panels::map::MapView,
    /// The scale the minimap told the area (`Area.OnMinimapScaleChanged`, CCArea +0x574, 0x0067A370): the distance a creature is
    /// from the centre is multiplied by it before the rim's test. 0 until told.
    pub minimap_scale: f32,
    pub worldmap: super::panels::world_map::WorldMapView,
    /// The world map's movie is among those played (else the screen's travel is done without it, gui_map.rs's `travel`).
    pub map_movie: bool,
    /// A travel's leg on the world map (gui_map.rs): where it is, the movie's last `GetTravelling` and `GetAnimating`, and
    /// whether the movie has been told the area is loaded (`AreaLoadedNotify`).
    pub map_leg: super::panels::world_map::Leg,
    /// The main interface hidden by `ToggleMainInterfaceMessage` (the GUI system's +0x1F8, 0x00606720).
    pub interface_hidden: bool,
    pub map_motion: Option<(bool, bool)>,
    pub map_notified: bool,
    /// The journal screen's data.
    pub journal: JournalView,
    /// The full-screen screen up (the book's), apart from the loot panel's container.
    pub screen: Screen,
    /// Screens pushed over it (`PushGUIScreen`: the save and load screens over the Escape menu), the last on top.
    pub pushed: Vec<Screen>,
    /// A message box is up (`GUI.ShowDialogBox`): the popup movie has the pointer and the keys.
    pub popup: bool,
    /// Exit Game was chosen: the application quits.
    pub quit: bool,
    /// Calls the engine makes into movies, taken by the player of the movie each names.
    pub invokes: Vec<Invoke>,
    /// Interface sounds the engine's own handlers play (`PlayGUISound(row, "Click")`, as the equip messages' do), taken by the
    /// player of the first movie that turns.
    pub gui_sounds: Vec<i32>,
    /// The creature the level-up screen works on (`CharGenCreature`, as the engine publishes it for `StartCharGen`'s creature).
    pub levelup: u32,
    /// A hide of the full-screen screen was asked: the screen gets its `FinishScene` before it is gone.
    pub closing: bool,
    /// The level-up's ability lists by type (1 talents, 2 spells, 3 skills), as `FindAbilityChains` made them.
    pub chains: HashMap<i32, Vec<ChainView>>,
    /// How many times `FindAbilityChains` has made the lists: each making is a new list, whose members' observers are told.
    pub chains_made: u32,
    /// The screen has been told (`FinishScene`) and its messages are to be taken before it is gone.
    pub finished: bool,
    /// Screens a mode's leave popped at once (the host's pop of the full screens), each still to be told its `FinishScene` by its
    /// movie before the movie is dropped, as every hide of a scene does (the scene's Close, `GUIScene` slot 6 0x00A55910 → `GUISystem::CloseScreen`).
    pub finishing: Vec<Screen>,
    /// `GUIInventory.SetItemListFilter`: the category tab (0 all), and the party's `Party.BackpackSort` (0 type, 1 name, 2
    /// newest) as the world holds it (`PartyData::backpack_sort`).
    pub category: i32,
    pub sort: i32,
    /// The loot panel's container, while one is open (the world's `OpenInventory`).
    pub container: Option<ContainerView>,
    /// The store the store screen is up over.
    pub store: Option<StoreView>,
    /// The party picker while it is up, and the scripts' PP_GUI_STATUS (SetPartyPickerGUIStatus).
    pub picker: Option<super::panels::party::PickerView>,
    pub picker_status: i32,
    /// The picker's closing (`GameModePartyPicker` +0xA1, +0xD4: [`crate::gui::mode_effects::PartyPickerPhase`]) and the cover's byte
    /// (`GUIFadeToBlackLoading` +0xC0, which its `FadeCompleteMessage` sets and its OnShow clears).
    pub picker_phase: crate::gui::mode_effects::PartyPickerPhase,
    pub fade_complete: bool,
    /// The Chanter's board while its screen is up (`Journal.ChanterBoard`), the world's as ShowChantersGUI built it.
    pub chanters: Option<crate::game::chanters::ChanterBoard>,
    /// The crafting screen's `GUICrafting` while it is up (gui_crafting.rs).
    pub crafting: Option<super::panels::crafting::CraftingView>,
    /// The item upgrade's backpack and other weapon sets while it is up (gui_upgrade.rs).
    pub upgrade: Option<super::panels::upgrade::UpgradeView>,
    /// The Fade map's pins while it is up (gui_fademap.rs).
    pub fademap: Option<super::panels::fademap::FadeMapView>,
    /// The plot-action bar's buttons (gui_army.rs).
    pub army: Option<super::panels::army::ArmyView>,
    /// The death screen's hint (`GUIDeath.DeathHint`) and the party's CapturedOnDeath.
    pub death_hint: String,
    /// The game's completion, 0 to 100 (script command 844), the character record's `GameCompletionPercentage` (a float
    /// attribute at GUICharacterRecord +0xC4).
    pub completion: f32,
    pub captured: bool,
    /// `Party.BackpackSize` and `Party.BackpackMaxSize`.
    pub backpack: (usize, usize),
    /// The party's backpack as the inventory's right page lists it (`GUIInventory.PartyBackpackView`), while the panel is up.
    pub backpack_items: Vec<ItemView>,
    /// Each of `backpack_items`' entries' `AbilityInstance` in `GUIInventory.PartyBackpackView`, none for null: the instance
    /// of the selected character (the view's creature, `SetCreatureId` 0x007FBBF0 from GUIInventory's
    /// `SelectedGUICharacterChangedMessage` 0x007319E0) for the entry's `instance_key` (`Refresh` 0x007FB9CB). The store's
    /// and the container's views have no creature, so their entries' instance is null (0x007FBA35).
    pub backpack_instances: Vec<Option<Slot>>,
    /// `Party.Money.Total`, in copper.
    pub money: i32,
    /// `ClientOptions.GameOptions.SubtitlesLevel`, DragonAge.ini's: 0 shows a voiced line's text only once its voice is over.
    pub subtitles: i32,
    /// The game's options and Paragon's changes (options.rs).
    pub options: super::panels::options::Options,
    /// Each action's keys as bound now, by its name: the primary's and the secondary's text (`PrimaryMappedKey` +0xA0,
    /// `SecondaryMappedKey` +0xC8, each `InputWord::ToDisplayText` 0x00881090 of the slot's word as `GroupedInputs::SetKey`
    /// 0x00893A40 sets it; the host writes them from its keys as they change, as it has the talk table).
    pub keys: std::collections::HashMap<String, [String; 2]>,
    /// Each action's `Description` (+0x78) by its name: its description's talk-table text (`AddAction`'s string,
    /// `GroupedInputs::GroupedInputs` 0x00894140), written by the host, which has the talk table.
    pub key_descriptions: std::collections::HashMap<String, String>,
    /// The Controls tab's remapping as the host's input last left it (`RemappingPrimary`, `RemappingSecondary`).
    pub remapping: crate::input::bindings::Remapping,
    /// `InputMappings.RemappingError` (+0x94): the last remap's report as text, written by the host.
    pub remapping_error: String,
    /// The Controls tab's remapping messages the movie sent, for the host's input to handle.
    pub remap_messages: Vec<crate::input::bindings::RemapMessage>,
    /// What the Options screen asks of `KeyBindings.ini`, in order, for the host to do.
    pub key_file_asks: Vec<KeyFileAsk>,
    /// The front end: 0 the start menu, 1 character creation, 2 the game, 3 a new game's opening (the menu's New Game loaded
    /// the module, whose start plays the intro and then StartCharGen opens creation; creation's end is the game).
    pub front_end: u8,
    /// New Game's `LoadModule` asked for the module's load (gui::front_end takes it).
    pub module_asked: bool,
    /// Back to the start menu was asked (the Escape menu's Quit, creation's exit): gui_saves::run_jobs takes it.
    pub to_start_menu: bool,
    /// The scene ShowStartMenu's pregame data has the pregame mode push (62, the credits; -1 or 0 none), kept over the
    /// start over (gui_credits.rs).
    pub pregame_scene: i32,
    /// The module's name ShowStartMenu's `ReturnToStartMenu` (0x005DD310) looks for credits under
    /// (`Interface::pregame_credits_module`), kept over the start over with the scene (gui_credits.rs).
    pub pregame_credits_module: Option<String>,
    /// The music object's +0x94, "end-of-game credits" (ShowStartMenu's bShowCredits), and +0x95, the start menu's
    /// credits entry other than the first (gui_credits.rs).
    pub end_credits: bool,
    pub credits_chargen: bool,
    /// The credits' entries (`GameModePregame` +0x9C and +0xB8, `RefreshCreditEntries` 0x0064D7A0; empty until the start menu's
    /// enter makes them), the credits file the scene is shown with (`GUICredits` +0xF8), and their text and CR LF pairs while they are up (`GUICredits.CreditsText`,
    /// `CreditsNewlines`).
    pub credit_entries: Vec<crate::gui::mode_effects::CreditEntry>,
    pub credits_name: String,
    pub credits_text: Option<(String, usize)>,
    /// A pre-rendered movie plays or waits to (video.rs): the start menu waits on the start-up list.
    pub movie_playing: bool,
    /// The paperdoll of character creation (`Paperdoll.*`).
    pub paperdoll: PaperdollView,
    /// Character creation's appearance page: its slider groups and sliders (`GUICharGen.AppearanceSlider*`).
    pub appearance: super::panels::appearance::AppearanceView,
    /// What character creation has chosen so far (`CharGenCreature.*`).
    pub chargen_race: i32,
    pub chargen_class: i32,
    pub chargen_background: i32,
    /// `GUICharGen.ImportEnabled`: StartCharGen's bImportEnabled (core `interface.chargen_import_enabled`), which shows the
    /// movie's import button.
    pub chargen_import: bool,
    /// The creature being made, as `CharGenCreature` (the hero, read from the world while creation is up).
    pub chargen_creature: Option<Member>,
    /// What `GetCurrentModuleName` answers (gui.rs): the module's name (module +0x230), none with no module (core's
    /// `gui_external_get_current_module_name`).
    pub module_name: Option<String>,
    /// `GameModeController.CurrentGameMode`: the game's mode, which the movies read as its `GM_*` number.
    pub game_mode: crate::gui::GameMode,
    /// `SaveLoad.SavingEnabled` (the proxy's attribute +0x5C, `screens::saving_enabled`): the main menu greys Save without it.
    pub saving_enabled: bool,
    /// The loading screen (loadscreen.rs): its scene is up, `GUILoading.LoadingText`, the area is ready (the movie plays its
    /// Outro) and the movie's outro has ended.
    pub loading_up: bool,
    pub loading_text: String,
    /// The scene is LightLoading (`load_light`), not Loading (`load_town`).
    pub loading_light: bool,
    /// The scene is the world map, a travel's (loadscreen.rs), and neither of the two is shown.
    pub loading_map: bool,
    pub loading_outro: bool,
    pub loading_closed: bool,
    /// The Saving scene (saving.rs): up, playing its Outro (the save's mode left), its movie has closed it (it set
    /// `_root.WaitingToBeStopped`), and the movie sent its key frame (`SaveLoad.SaveKeyFrame`).
    pub saving_up: bool,
    pub saving_outro: bool,
    pub saving_closed: bool,
    pub saving_key_frame: bool,
    pub conversation: Option<ConversationView>,
    /// `Cutscene.SubtitleText`: what a script's cutscene says now.
    pub subtitle: String,
    pub members: Vec<Member>,
    /// `Party.SelectableMemberCount` and `Party.SelectedCount` (`CCParty::RebuildBar` 0x00635B60; `crate::game::party::party_bar::PartyBar`).
    pub selectable_members: usize,
    pub selected_count: usize,
    /// The member whose screen it is (`GUI.SelectedChar`), an index into `members`.
    pub selected: usize,
    pub selection: Vec<u32>,
    /// The party's HoldPositions (party +0xA4), as the portraits' hold toggle shows it.
    pub hold: bool,
    /// The party's `QuickbarLocked` and `QuickbarExpandValue`, the quickbar movie's settings, as the world holds them
    /// (`PartyData::quickbar_locked`, `quickbar_expand`).
    pub quickbar_locked: bool,
    pub quickbar_expand: f32,
    /// The player's `MapZoom` and `LegendVisible` (`CCPlayer` +0x64, +0x74), as the world holds them.
    pub map_zoom: f32,
    pub legend_visible: bool,
    pub hero: u32,
    /// The party's names (`CCParty` +0x454, +0x470, +0x48C, set by `SetHero` 0x00630240), for the name tokens.
    pub names: crate::game::party::names::PartyNames,
    /// The world has no party (`CClientExoApp::GetParty` 0x005D57C0 null): `ExpandDesignerTag` (0x0051D620) then gives
    /// every tag back as it is (0x0051D667).
    pub partyless: bool,
    /// The party object whose alerts [`Tree::alerts`] are (`World::party`), as [`Tree::set_party`] last saw it.
    pub party: u32,
    /// The area's name, for the minimap.
    pub area: String,
    pub slots: Vec<Slot>,
    /// What the interface itself wrote (`SetValue`), by path.
    pub written: HashMap<String, String>,
    /// Each movie's cursor, as its `SetCursor` fscommand last wrote it (`GuiFSCommand::SetCursor` 0x0051C420: the movie's
    /// +0xE4); a movie not yet heard from has the constructor's "standard" (0x0051A040).
    pub cursors: HashMap<String, String>,
    /// The window's size, which the game's video options hold.
    pub resolution: (u32, u32),
    /// The characters a text field takes none of, as `FilterKeyboardInput` set them.
    pub illegal: String,
    /// Paths asked and not found, for the log.
    pub missing: HashSet<String>,
    /// The party's approval records (`Party.Approval`) and alerts (`Party.Alerts`), gui_approval.rs's.
    pub approvals: Vec<super::panels::approval::ApprovalView>,
    /// The engine's tutorial control as the popup layer reads it (gui_tutorials.rs).
    pub tutorials: super::panels::tutorials::View,
    pub alerts: super::panels::approval::Alerts,
    /// `GUIJournal`: what the journal is to open at and what it last had selected (journal.rs).
    pub journal_scene: super::panels::journal::Scene,
    /// `GUIBookback`'s two switches ([`BookBack`]).
    pub bookback: BookBack,
    /// The cursor names `SetCursorMessage`s asked for, till the frame's cursor takes them (`PointerOverGui::asked`).
    pub cursor_asks: Vec<String>,
    /// The interface's external drag (`StartDragging`/`StopDragging`), `GUI.Dragging`.
    pub drag: ExternalDrag,
    /// A `SetFullScreenGUI` asked during a conversation or a cutscene, kept until the mode is over (the controller keeps the
    /// `SetGameMode(3)` request it makes).
    pub pending_screen: Option<String>,
    /// `MeetsItemPropertyCondition`'s answers (0x006ACF60) by creature, item and property, while a screen is up
    /// (requirements.rs: a script's, which the movie's synchronous question cannot run).
    pub item_conditions: HashMap<(u32, u32, i32), bool>,
    /// `GUI.SelectedChar` (+0x15C) where it is not the controlled creature: the character arrows' or an alert's follower
    /// (`SetSelectedChar` 0x0060C830, which leaves the controlled creature be). Any selection change makes it the controlled
    /// one again (`CCParty::OnSelectionChanged` 0x00637220).
    pub selected_char: Option<u32>,
    /// The creatures `SetSelectedChar` (0x0060C830) was called with since the frame's quickbar pass last took them, in
    /// order: each call refreshes its creature's quickbar (`crate::interface::quickbar::set_selected_char`), which needs
    /// the world's functions the tree does not have.
    pub selected_asks: Vec<u32>,
    /// The screens' creature where it is none of the party: in camp the arrows walk the party's pool (`SelectAdjacentCharacter`
    /// 0x0060EE60), whose record shows each follower as the party's.
    pub outsider: Option<Member>,
    /// The creature controlled when the tree was last made, for that change.
    pub last_controlled: u32,
    /// `CCParty::IsInCamp` (0x0062F250): the controlled area is the party's camp (`crate::game::party::membership::in_camp`).
    pub in_camp: bool,
    /// The follower the next GUI mode opens on (`SetFollowerForGui` 0x00606C60, +0x1F4; taken by `SelectDefaultCharacter`
    /// 0x0060C890 as the mode enters).
    pub gui_follower: Option<u32>,
    /// A script's box switched to the GUI mode to be shown (`ShowPendingDialogBox` 0x0060BA80: PopupLayer the mode's
    /// screen), until the box closes.
    pub popup_gui: bool,
    /// The HUD's scenes, as the last mode change or the Escape menu's show left them.
    pub hud: Hud,
    /// A tutorial's training mode is under way (the tutorial control's +0x88, `SetTrainingMode` 0x00692E90): the mode change's
    /// HUD in explore and combat hides the alerts (scene 0x2C).
    pub training: bool,
    /// The creature whose tactics the interface has written since the world was last read (gui_tactics.rs).
    pub tactics_written: Option<u32>,
    /// Tutorial events the tactics screen's messages sent (`TutorialControl::SendEvent`), queued on the world at the next sync.
    pub training_events: Vec<i32>,
    /// The party's pool (the hero first, then every follower with a state) and their names.
    pub pool: Vec<(u32, String)>,
    /// The names `GetObjectNameByID` answers: the pool's, and any other object a pool member's tactics name.
    pub object_names: Vec<(u32, String)>,
    /// The party's inventory for the tactics screen's item list (`crate::gui::panels::tactics::party_items`).
    pub party_items: Vec<(u32, i32)>,
    /// The item refresh's `ItemName` and `ItemIcon` of each Use Item row of the tactics (0x007ACDF0), by the row's resref in
    /// lower case: what the host last found for it in the item's template.
    pub tactic_items: HashMap<String, (String, String)>,
    /// The world's GUI highlights (`crate::interface::Interface::gui_highlights`), the movie's `GUI.GuiHighlights`: each
    /// slot's argument where `HighlightGuiElement` turned it on.
    pub gui_highlights: [Option<i32>; crate::gui::GUI_HIGHLIGHTS],
}

/// What the Options screen asks of the key bindings' file, through the client options' groups (the Controls tab is group
/// 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyFileAsk {
    /// OK: `SaveGroupToIni` (0x005DE5B0) of the Controls tab, `SaveKeyBindings` (0x006EA970).
    Save,
    /// Every close: `RevertAll` (0x005E5F60) -> `CopyTabFrom` (0x005E49C0) of the Controls tab, `LoadKeyBindings`
    /// (0x006EA8F0) over the keys as they are.
    Load,
    /// Restore Defaults on the Controls tab: `RestoreTabDefaults` (0x005E5F40) -> `ResetKeys` (0x006EA9F0).
    Reset,
}

/// What `HandleMessage_ToggleMainInterfaceMessage` (0x00606720) calls on the GUI system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HudCall {
    /// Vtable slot 0x6C, `ShowHud` (0x00606CA0): `ShowScene` (slot 0x34) of 0x2F, 0x28, 0x1C, 0x2A, 0x2B, 0x29 and 0x2C.
    Show,
    /// Vtable slot 0x74, `HideHud` (0x00606D50): the context menu closed (slot 0xA4, 0x006108D0, `CloseScene(3)`), then
    /// `HideScene` (slot 0x3C, 0x006066F0, the scene's hide-keep, 0x00A55990) of the same seven.
    Hide,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The start menu shows `Client.VersionString` as it is: the exe's build number 13263 (0x33CF, 0x004DF4E0) formatted
    /// with "v%d" (0x00B00968) by `CClientExoApp::Initialize` (0x005DB7F0).
    #[test]
    fn the_version_string_is_the_build_number_after_a_v() {
        assert_eq!(Tree::default().get("Client.VersionString").as_deref(), Some("v13263"));
    }

    /// `GameModeGUI::Enter` (0x007187D0) ends with `ShowOnlyFullScreen` (0x00611740 at 0x007188A3) of the mode's screen (+0x98):
    /// every full-screen scene up is popped first (0x00611755, until the stack +0x1E4 is empty), then that one shown, so it
    /// is the only one up, and nothing is closing.
    #[test]
    fn game_mode_gui_enter_0x007187d0_shows_only_the_modes_screen() {
        let mut t = Tree {
            screen: Screen::MainMenu,
            pushed: vec![Screen::SaveLoad, Screen::Options],
            closing: true,
            ..Default::default()
        };
        t.show_screen(Screen::Inventory);
        assert_eq!(t.screen, Screen::Inventory);
        assert!(t.pushed.is_empty(), "every scene up before it popped");
        assert_eq!(t.top(), Screen::Inventory);
        assert!(!t.closing);
    }

    /// The interface key hides the main interface on its first press (the constructor leaves +0x1F8 at 1) and shows it on the next;
    /// every press alternates, whatever the screens do.
    #[test]
    fn the_interface_key_alternates_hide_and_show_from_shown() {
        let mut tree = Tree::default();
        assert!(!tree.interface_hidden);
        assert_eq!(tree.toggle_main_interface(), HudCall::Hide);
        assert!(tree.interface_hidden);
        assert_eq!(tree.toggle_main_interface(), HudCall::Show);
        assert!(!tree.interface_hidden);
        assert_eq!(tree.toggle_main_interface(), HudCall::Hide);
    }

    /// `GetShowBookBack` (0x00610B50) reads the attribute `SetShowBookBack(true)` (0x0060B1A0) set: true while a book
    /// screen is up in game, a full-screen book screen or the loot panel's container.
    #[test]
    fn get_show_book_back_0x00610b50_is_true_while_a_book_screen_is_up() {
        for screen in [Screen::Journal, Screen::Inventory, Screen::WorldMap] {
            let tree = Tree {
                front_end: 2,
                screen,
                ..Default::default()
            };
            assert!(tree.book_up(), "{screen:?}");
            assert_eq!(tree.get("GUI.ShowBookBack").as_deref(), Some("1"), "{screen:?}");
        }
        let tree = Tree {
            front_end: 2,
            container: Some(ContainerView::default()),
            ..Default::default()
        };
        assert!(tree.book_up(), "the loot panel's container is a book screen");
        assert_eq!(tree.get("GUI.ShowBookBack").as_deref(), Some("1"));
    }

    /// With no book screen up (none at all, a screen without the book bit, or a book screen's id outside the game),
    /// `SetShowBookBack(false)` (0x0060B1CD) has cleared the attribute: 0x00610B50 reads false.
    #[test]
    fn get_show_book_back_0x00610b50_is_false_with_no_book_screen_up() {
        for (front_end, screen) in [
            (2, Screen::None),
            (2, Screen::MainMenu),
            (0, Screen::Journal),
            (0, Screen::None),
        ] {
            let tree = Tree {
                front_end,
                screen,
                ..Default::default()
            };
            assert!(!tree.book_up(), "front end {front_end}, {screen:?}");
            assert_eq!(
                tree.get("GUI.ShowBookBack").as_deref(),
                Some("0"),
                "front end {front_end}, {screen:?}"
            );
        }
        // The book going away clears it again.
        let mut tree = Tree {
            front_end: 2,
            screen: Screen::Inventory,
            ..Default::default()
        };
        assert!(tree.book_up());
        tree.screen = Screen::None;
        assert!(!tree.book_up());
        assert_eq!(tree.get("GUI.ShowBookBack").as_deref(), Some("0"));
    }

    /// 0x00610B50 only reads (a jump to the attribute's getter, no write): asking again answers the same and leaves the
    /// book's scenes as they were.
    #[test]
    fn get_show_book_back_0x00610b50_only_reads() {
        let mut tree = Tree {
            front_end: 2,
            screen: Screen::Journal,
            ..Default::default()
        };
        tree.bookback.back_up = true;
        let before = tree.bookback;
        for _ in 0..3 {
            assert!(tree.book_up());
            assert_eq!(tree.get("GUI.ShowBookBack").as_deref(), Some("1"));
        }
        assert_eq!(tree.bookback, before);
        assert_eq!(tree.screen, Screen::Journal);
    }

    /// Tab steps the ring forward and Shift+Tab back, wrapping at both ends (0x00611890, 0x006117B0); a screen not in
    /// the ring does not cycle; every ring member's name is one `named` knows.
    #[test]
    fn the_menus_cycle_in_a_ring() {
        assert_eq!(Screen::CharacterRecord.cycled(true), Some(Screen::Inventory));
        assert_eq!(Screen::MainMenu.cycled(true), Some(Screen::CharacterRecord));
        assert_eq!(Screen::CharacterRecord.cycled(false), Some(Screen::MainMenu));
        assert_eq!(Screen::Map.cycled(false), Some(Screen::Journal));
        assert_eq!(Screen::Skills.cycled(true), None);
        assert_eq!(Screen::None.cycled(true), None);
        for s in CYCLE {
            assert_eq!(Screen::named(s.name()), Some(s));
        }
    }

    /// HandleMessage_CycleFullScreenGUILeftMessage (0x006117B0): with one screen of the ring up, the one before it in the
    /// ring is shown, ring[(n + i - 1) mod n] (0x00611832-0x00611838).
    #[test]
    fn cycle_full_screen_gui_left_0x006117b0_shows_the_ring_screen_before() {
        let mut t = Tree::default();
        for i in 1..CYCLE.len() {
            t.show_screen(CYCLE[i]);
            assert_eq!(t.cycle_full_screen_gui(false), Some(CYCLE[i - 1]), "{:?}", CYCLE[i]);
        }
        t.show_screen(Screen::Map);
        assert_eq!(t.cycle_full_screen_gui(false), Some(Screen::Journal));
    }

    /// 0x006117B0: back from the ring's first screen wraps to its last (the n - 1 added before the mod, 0x00611832).
    #[test]
    fn cycle_full_screen_gui_left_0x006117b0_wraps_from_the_first_to_the_last() {
        let mut t = Tree::default();
        t.show_screen(CYCLE[0]);
        assert_eq!(t.cycle_full_screen_gui(false), Some(CYCLE[CYCLE.len() - 1]));
        assert_eq!(CYCLE[0], Screen::CharacterRecord);
        assert_eq!(CYCLE[CYCLE.len() - 1], Screen::MainMenu);
    }

    /// HandleMessage_CycleFullScreenGUIRightMessage (0x00611890): with one screen of the ring up, the one after it in the
    /// ring is shown, ring[(i + 1) mod n] (0x00611903-0x00611908).
    #[test]
    fn cycle_full_screen_gui_right_0x00611890_shows_the_ring_screen_after() {
        let mut t = Tree::default();
        for i in 0..CYCLE.len() - 1 {
            t.show_screen(CYCLE[i]);
            assert_eq!(t.cycle_full_screen_gui(true), Some(CYCLE[i + 1]), "{:?}", CYCLE[i]);
        }
        t.show_screen(Screen::Journal);
        assert_eq!(t.cycle_full_screen_gui(true), Some(Screen::Map));
    }

    /// 0x00611890: forward from the ring's last screen wraps to its first (the mod at 0x00611908).
    #[test]
    fn cycle_full_screen_gui_right_0x00611890_wraps_from_the_last_to_the_first() {
        let mut t = Tree::default();
        t.show_screen(CYCLE[CYCLE.len() - 1]);
        assert_eq!(t.cycle_full_screen_gui(true), Some(CYCLE[0]));
        assert_eq!(CYCLE[CYCLE.len() - 1], Screen::MainMenu);
        assert_eq!(CYCLE[0], Screen::CharacterRecord);
    }

    /// PushGUIScreenMessage 0x00610D20: the scene goes over the one up and stays under it on the stack; a ring menu pushed
    /// is the last one too (0x00610CE0), and a scene up already is not pushed twice.
    #[test]
    fn push_gui_screen_0x00610d20_pushes_over_the_screen_up() {
        let mut t = Tree {
            screen: Screen::MainMenu,
            ..Tree::default()
        };
        t.handle_message_push_gui_screen_message(Screen::SaveLoad);
        assert_eq!((t.screen, t.top()), (Screen::MainMenu, Screen::SaveLoad));
        t.handle_message_push_gui_screen_message(Screen::SaveLoad);
        assert_eq!(t.pushed, [Screen::SaveLoad]);
        t.handle_message_push_gui_screen_message(Screen::Options);
        assert_eq!(t.last_ring(), Screen::Options);
    }

    /// 0x0061652F-0x006166F6: the ring (+0x1D4) is scenes 0, 8, 9, 0xF, 0x11, 0x14, in that order.
    #[test]
    fn dragon_age_gui_system_0x00613b40_the_ring_is_its_six_scenes_in_order() {
        let ids: Vec<i32> = CYCLE.iter().map(|s| super::super::scenes::def(*s).id).collect();
        assert_eq!(ids, [0, 8, 9, 0xF, 0x11, 0x14]);
    }

    /// 0x00613CB8: the full-screen stack (+0x1E4) starts empty.
    #[test]
    fn dragon_age_gui_system_0x00613b40_no_screen_starts_up() {
        let t = Tree::default();
        assert!(!t.any_screen());
        assert_eq!(t.top(), Screen::None);
    }

    /// 0x00613CD6: the main interface starts shown (+0x1F8 = 1), so the first toggle hides it.
    #[test]
    fn dragon_age_gui_system_0x00613b40_the_main_interface_starts_shown() {
        let mut t = Tree::default();
        assert_eq!(t.toggle_main_interface(), HudCall::Hide);
    }

    /// 0x00613CDD and 0x00613CE4: no box waits or is up (+0x1F9, +0x1FA).
    #[test]
    fn dragon_age_gui_system_0x00613b40_no_box_starts_up() {
        let t = Tree::default();
        assert!(!t.popup && !t.popup_gui);
        let mut ui = crate::gui::Interface::default();
        t.report_screens(&mut ui);
        assert!(!ui.popup_up);
    }

    /// The AddScene calls (0x005240D0) file each scene under its id: 0 (0x00614C9F), 8 (0x00615047), 9 (0x006150B9), 0xF
    /// (0x0061519D), 0x11 (0x0061520F), 0x14 (0x006152B9), 0x15, 0x1B, 0x1F, 0x20, 0x3A, 0x3E.
    #[test]
    fn dragon_age_gui_system_0x00613b40_files_each_scene_under_its_id() {
        let id = |s| super::super::scenes::def(s).id;
        assert_eq!(id(Screen::CharacterRecord), 0);
        assert_eq!(id(Screen::Inventory), 8);
        assert_eq!(id(Screen::Journal), 9);
        assert_eq!(id(Screen::SpellsTalents), 0xA);
        assert_eq!(id(Screen::Skills), 0xD);
        assert_eq!(id(Screen::Map), 0xF);
        assert_eq!(id(Screen::WorldMap), 0x10);
        assert_eq!(id(Screen::Options), 0x11);
        assert_eq!(id(Screen::MainMenu), 0x14);
        assert_eq!(id(Screen::SaveLoad), 0x15);
        assert_eq!(id(Screen::Chanters), 0x16);
        assert_eq!(id(Screen::Tactics), 0x17);
        assert_eq!(id(Screen::PartyPicker), 0x1B);
        assert_eq!(id(Screen::FadeMap), 0x1F);
        assert_eq!(id(Screen::Store), 0x20);
        assert_eq!(id(Screen::Crafting), 0x26);
        assert_eq!(id(Screen::LevelUp), 0x2E);
        assert_eq!(id(Screen::ItemExamine), 0x3A);
        assert_eq!(id(Screen::Credits), 0x3E);
    }

    /// `ShowOnlyFullScreen` 0x00611740 (0x00611755-0x00611765): every screen of the stack is popped before the show, the base
    /// and those pushed over it; none stays up beneath the new one.
    #[test]
    fn show_only_full_screen_0x00611740_pops_every_screen_first() {
        let mut t = Tree::default();
        t.show_screen(Screen::MainMenu);
        t.handle_message_push_gui_screen_message(Screen::SaveLoad);
        t.handle_message_push_gui_screen_message(Screen::Options);
        t.show_screen(Screen::Journal);
        assert!(!t.up(Screen::MainMenu) && !t.up(Screen::SaveLoad) && !t.up(Screen::Options));
    }

    /// 0x0061176E: the scene asked is then the stack's one entry, and the screen on top.
    #[test]
    fn show_only_full_screen_0x00611740_leaves_the_scene_alone_on_top() {
        let mut t = Tree::default();
        t.show_screen(Screen::Inventory);
        t.handle_message_push_gui_screen_message(Screen::ItemExamine);
        t.show_screen(Screen::Map);
        assert_eq!(t.screen, Screen::Map);
        assert!(t.pushed.is_empty());
        assert_eq!(t.top(), Screen::Map);
    }

    /// Through ShowAndPushScene (0x00610CFB): a ring menu shown is the ring's last; a scene outside the ring leaves it.
    #[test]
    fn show_only_full_screen_0x00611740_keeps_a_ring_menu_as_the_last() {
        let mut t = Tree::default();
        t.show_screen(Screen::Map);
        assert_eq!(t.last_ring(), Screen::Map);
        t.show_screen(Screen::Store);
        assert_eq!(t.last_ring(), Screen::Map);
        assert_eq!(t.top(), Screen::Store);
    }

    /// 0x00611753 (`JNZ`): with the stack empty nothing is popped, and the scene is shown and pushed all the same.
    #[test]
    fn show_only_full_screen_0x00611740_on_an_empty_stack_shows_the_scene() {
        let mut t = Tree::default();
        assert!(!t.any_screen());
        t.show_screen(Screen::Inventory);
        assert_eq!(t.top(), Screen::Inventory);
        assert!(t.pushed.is_empty());
    }

    /// The scene alone on the stack is popped and shown again: it is still the one entry, nothing left closing.
    #[test]
    fn show_only_full_screen_0x00611740_of_the_scene_up_shows_it_again_alone() {
        let mut t = Tree::default();
        t.show_screen(Screen::Journal);
        t.closing = true;
        t.show_screen(Screen::Journal);
        assert_eq!(t.screen, Screen::Journal);
        assert!(t.pushed.is_empty());
        assert!(!t.closing);
    }

    /// `ShowAndPushScene` 0x00610CE0 (push_back at 0x00610D16): the scene goes on top of the full-screen stack, and the
    /// screens already there stay up beneath it, in their order.
    #[test]
    fn show_and_push_scene_0x00610ce0_pushes_on_top_keeping_the_screens_beneath() {
        let mut t = Tree::default();
        t.show_screen(Screen::MainMenu);
        t.handle_message_push_gui_screen_message(Screen::SaveLoad);
        t.handle_message_push_gui_screen_message(Screen::Options);
        assert_eq!(t.screen, Screen::MainMenu);
        assert_eq!(t.pushed, [Screen::SaveLoad, Screen::Options]);
        assert!(t.up(Screen::MainMenu) && t.up(Screen::SaveLoad));
    }

    /// 0x00610CF9 (`JZ`): a scene outside the ring leaves the ring's last as it was, the push made all the same.
    #[test]
    fn show_and_push_scene_0x00610ce0_leaves_the_last_for_a_scene_outside_the_ring() {
        let mut t = Tree::default();
        t.show_screen(Screen::Journal);
        t.handle_message_push_gui_screen_message(Screen::SaveLoad);
        assert_eq!(t.last_ring(), Screen::Journal);
        assert_eq!(t.top(), Screen::SaveLoad);
        let mut t = Tree::default();
        t.handle_message_push_gui_screen_message(Screen::SaveLoad);
        assert_eq!(t.last_ring(), Screen::Inventory, "the constructor's 8 stays");
    }

    /// 0x00610D09 then 0x00610D16: the scene shown is the one pushed, so it is the screen on top afterwards.
    #[test]
    fn show_and_push_scene_0x00610ce0_the_scene_shown_is_on_top() {
        let mut t = Tree::default();
        t.show_screen(Screen::Inventory);
        t.handle_message_push_gui_screen_message(Screen::Journal);
        assert_eq!(t.top(), Screen::Journal);
        assert!(t.up(Screen::Journal));
    }
}
