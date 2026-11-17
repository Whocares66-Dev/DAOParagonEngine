//! The data tree the game's interface reads (issue #19): `Party.Members.0.Attributes.7.Current`,
//! `GUI.SelectedChar.Stats.QuickSlots.3`, ... The engine's is `SmartData::TokenManager`, a tree of named objects whose
//! attributes answer as text and as a number; a path is walked by splitting on `.`, a list's member by its number, and a
//! path that is not there answers null. This is a snapshot of what the script world holds, made once a frame, and the
//! lookup over it (lib-agent-2's `dev` notes, 2026-10-18: `gui2-paths`).

use std::collections::{HashMap, HashSet};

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
    pub worldmap: super::panels::map::WorldMapView,
    /// The world map's movie is among those played (else the screen's travel is done without it, gui_map.rs's `travel`).
    pub map_movie: bool,
    /// A travel's leg on the world map (gui_map.rs): where it is, the movie's last `GetTravelling` and `GetAnimating`, and
    /// whether the movie has been told the area is loaded (`AreaLoadedNotify`).
    pub map_leg: super::panels::map::Leg,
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

impl Tree {
    /// The world's party object as the tree reads it. A party other than the one the alerts belong to is a new one, made
    /// by `CCParty::CCParty` (0x0063A3C0), whose alert container is built empty (`Notifications::Notifications`
    /// 0x00629520, the CALL at 0x0063A81E on +0x330): no alert, no uber alert, no level-up mark and nothing notified.
    pub fn set_party(&mut self, party: u32) {
        if self.party != party {
            self.party = party;
            self.alerts = Default::default();
        }
    }

    /// A tactics row's `ItemName` (or `ItemIcon`) as the refresh last set it ([`Tree::tactic_items`]): blank but for a Use
    /// Item row with an item's resref.
    fn tactic_item(&self, e: &crate::game::combat::tactics::Tactic, name: bool) -> String {
        if e.command != crate::game::combat::tactics::TACTIC_USE_ITEM || e.item_resref.is_empty() {
            return String::new();
        }
        self.tactic_items
            .get(&e.item_resref.to_ascii_lowercase())
            .map(|(n, i)| if name { n.clone() } else { i.clone() })
            .unwrap_or_default()
    }

    /// The handler's whole body: the byte at +0x1F8 (the interface is shown; set to 1 by the constructor, 0x00613CD6) picks the
    /// call, 0 `ShowHud` and 1 `HideHud`, and is then flipped. The byte is kept as its opposite, `interface_hidden`.
    pub fn toggle_main_interface(&mut self) -> HudCall {
        let call = if self.interface_hidden {
            HudCall::Show
        } else {
            HudCall::Hide
        };
        self.interface_hidden = !self.interface_hidden;
        call
    }

    /// Whether a book screen is up (the loot panel or a full-screen one): the book is drawn, the world blurred.
    pub fn book_up(&self) -> bool {
        self.front_end == 2 && (self.container.is_some() || self.screen.book())
    }

    /// Whether a screen is up, as the base or pushed over it.
    pub fn up(&self, screen: Screen) -> bool {
        self.screen == screen || self.pushed.contains(&screen)
    }

    /// The screen on top: the last pushed, else the base.
    pub fn top(&self) -> Screen {
        self.pushed.last().copied().unwrap_or(self.screen)
    }

    /// Whether the skills' or the spells' screen is up (the `abilities` movie).
    pub fn abilities_up(&self) -> bool {
        matches!(self.screen, Screen::Skills | Screen::SpellsTalents)
    }

    /// `IsFullScreenPanelShown` (0x00606DB0): any of its twelve scenes up. The rest (the Escape menu, the options, the
    /// save screen, the party picker...) don't keep the HUD.
    pub fn is_full_screen_panel_shown(&self) -> bool {
        std::iter::once(self.screen)
            .chain(self.pushed.iter().copied())
            .any(|s| super::scenes::def(s).panel)
            || self.container.is_some()
    }

    /// A full-screen screen shown: every screen up before it is closed, and nothing is closing (`ShowOnlyFullScreen`
    /// 0x00611740). The screens' own hooks run as the change is seen (`scenes::hooks`).
    pub fn show_screen(&mut self, screen: Screen) {
        self.remember_ring(screen);
        self.screen = screen;
        self.pushed.clear();
        self.closing = false;
        self.finished = false;
    }

    /// The screen Tab or Shift+Tab shows (`HandleMessage_CycleFullScreenGUIRightMessage` 0x00611890,
    /// `HandleMessage_CycleFullScreenGUILeftMessage` 0x006117B0): only while exactly one full-screen GUI is up (the stack
    /// +0x1E8 holds one id, 0x006117CC) and it is in the ring, the next or previous of [`CYCLE`]; else none, nothing to do.
    pub fn cycle_full_screen_gui(&self, right: bool) -> Option<Screen> {
        if !self.pushed.is_empty() {
            return None;
        }
        self.screen.cycled(right)
    }

    /// The last menu of the ring shown (`ShowAndPushScene`, 0x00610CE0: the id is kept at +0x1D0 when it is in the ring at
    /// +0x1D4, whether it was shown or pushed); a `DisplayLastFullScreenGUIMessage` shows it again.
    pub fn remember_ring(&mut self, screen: Screen) {
        if CYCLE.contains(&screen) {
            self.last_ring = Some(screen);
        }
    }

    /// The menu `DisplayLastFullScreenGUIMessage` shows (`HandleMessage` 0x00611780: `ShowOnlyFullScreen` of +0x1D0, which the
    /// constructor sets to 8, the inventory, 0x00613C99).
    pub fn last_ring(&self) -> Screen {
        self.last_ring.unwrap_or(Screen::Inventory)
    }

    /// `HandleMessage_PushGUIScreenMessage` (0x00610D20) for a name that is a scene (a name that is none is answered
    /// unhandled, 0x00610D3B, and does nothing): `ShowAndPushScene` (0x00610CE0), the scene kept as the ring's last where it
    /// is in the ring ([`Tree::remember_ring`]), shown (slot 0x34) and pushed on the full-screen stack.
    ///
    /// A scene up already is not pushed again here. The exe's push of it (its `ShowScene` refuses a shown scene, 0x0060AEB0,
    /// but the id is pushed all the same, 0x00610D13) leaves its id on the stack twice; the first pop closes the scene in both,
    /// and only a second pop differs, closing an already closed scene where Paragon closes the one under it.
    pub fn handle_message_push_gui_screen_message(&mut self, screen: Screen) {
        if !self.up(screen) {
            self.remember_ring(screen);
            self.pushed.push(screen);
        }
    }

    /// Every full-screen screen closed.
    pub fn hide_all(&mut self) {
        self.show_screen(Screen::None);
    }

    /// `HandleMessage_DialogBoxClosedMessage` (0x0060FB50), which every dialog result sends: the box's +0x1FA cleared, and
    /// PopupLayer off the full-screen stack, which ends the GUI mode if it was the last there.
    pub fn handle_message_dialog_box_closed_message(&mut self) {
        self.popup = false;
        self.popup_gui = false;
    }

    /// `SetSelectedChar` (0x0060C830): the screens' creature; `None` is the controlled one. The index follows at once, for a
    /// movie that reads it before the tree is next made. The creature's quickbar refresh is asked of the frame's pass
    /// ([`Self::selected_asks`]).
    pub fn set_selected_char(&mut self, creature: Option<u32>) {
        self.selected_char = creature;
        let id = creature.unwrap_or(self.last_controlled);
        self.selected = self.members.iter().position(|m| m.id == id).unwrap_or(usize::MAX);
        self.selected_asks.push(id);
    }

    /// `GUI::DragonAgeGUISystem::SelectDefaultCharacter` (0x0060C890), from the GUI mode's enter (0x007188A3) and the explore
    /// mode's (0x0070E959, the combat mode's too): the follower asked for ([`Self::gui_follower`], +0x1F4) selected and taken
    /// (0x0060C8A4), else the controlled creature or, where it is a summon in the GUI mode, `redirect`
    /// ([`crate::game::effects::holder::summon_redirect`], 0x0060C906).
    pub fn select_default_character(&mut self, redirect: Option<u32>) {
        let follower = self.gui_follower.take();
        self.set_selected_char(follower.or(redirect));
    }

    /// The screens' share of `CCParty::OnSelectionChanged` (0x00637220): every change of the selection, whether or not it
    /// moves control, ends with `SetSelectedChar(GetControlledCreatureId())` (0x00637432-0x0063743A), so the screens'
    /// creature is the controlled one again and a follower the arrows or an alert picked is dropped. The `SelectedChar`
    /// token it also sets (0x00637420) is the controlled creature, read live.
    pub fn on_selection_changed(&mut self, controlled: u32) {
        self.last_controlled = controlled;
        self.selected_char = None;
        self.selected_asks.push(controlled); // CALL 0x0060C830 at 0x0063743A
    }

    /// Whether any full-screen screen is up (not the loot panel's container).
    pub fn any_screen(&self) -> bool {
        self.screen != Screen::None || !self.pushed.is_empty()
    }

    /// A path's text, or none where the tree has nothing there.
    pub fn get(&self, path: &str) -> Option<String> {
        if let Some(v) = self.written.get(path) {
            return Some(v.clone());
        }
        // The interface's own settings, as a new profile has them.
        match path {
            // [`NO_BOOK_PAGE`], the value a book screen also writes back as it finishes (characterrecord.gfx's FinishScene).
            // 0 is the character record's scene (`GUI_CHARACTER_RECORD`): navbar.gfx's NavButton selects the button whose
            // scene is the page, so 0 lit its first button.
            "GUI.SelectedBookPage" => return Some(NO_BOOK_PAGE.to_string()),
            // Open: the constructor (0x00613B40) builds `MinimapOpen` (+0x148) from a byte set to 1 (0x00613BCD).
            "GUI.MinimapOpen" => return Some("1".into()),
            "Area.Name" => return Some(self.area.clone()),
            // The tooltip's text, a string the GUI keeps that the movies write: blank until one does (the GUI system's constructor
            // makes the attribute at +0x16C from an empty string, 0x00613C04 to 0x00613C13; the blank reaches the movie as the
            // empty string, player.rs, #162).
            "GUI.TooltipText" => return Some(String::new()),
            // `GUI::GUISystem::GUISystem` 0x00524240 files six of its attributes in the same GUI node by name (slots 0xC
            // and 0x14 of the node at +0x1C, 0x0052442E to 0x0052461D), each as it makes it: the two debug switches clear
            // (+0x124 at 0x005243A2, +0xE0 at 0x00524358), the test string "Default" (+0x84, the wide string at
            // 0x00AE75C0, 0x005242CB), the two test numbers 0 (+0xAC at 0x00524316, +0xBC at 0x0052432A) and the test
            // switch clear (+0xCC at 0x0052433E). A movie's write to one is answered above.
            "GUI.DebugDirtyTokenObservers" | "GUI.DebugMoviesUnderMouse" | "GUI.TestBool" => return Some("0".into()),
            "GUI.TestString" => return Some("Default".into()),
            "GUI.TestInt" | "GUI.TestInt2" => return Some("0".into()),
            // `Tutorials` (TrainingStep among them, 0 while no step runs: unanswered, `undefined` read as a step and the
            // training box was shown empty, issue #122) is the engine's tutorial control, below (panels/tutorials.rs, #162).
            _ => {}
        }
        // The skills' and the spells' screen: which list it shows (`GUI.AbilityScene`), and the lists, under the creature
        // selected (gui_abilities.rs).
        if let Some(v) = super::panels::abilities::get(self, path) {
            return Some(v);
        }
        // The item upgrade's backpack, other weapon sets and the items' rune slots (gui_upgrade.rs).
        if let Some(v) = super::panels::upgrade::get(self, path) {
            return v;
        }
        // The plot-action bar (gui_army.rs).
        if let Some(v) = super::panels::army::get(self.army.as_ref(), path) {
            return v;
        }
        // The Fade map's pins (gui_fademap.rs).
        if let Some(v) = super::panels::fademap::get(self, path) {
            return v;
        }
        // The creature the level-up works on, as `CharGenCreature`.
        if self.screen == Screen::LevelUp
            && let Some(tail) = path.strip_prefix("CharGenCreature.")
        {
            let at = self.members.iter().position(|m| m.id == self.levelup)?;
            let parts: Vec<&str> = tail.split('.').collect();
            return match parts.as_slice() {
                [
                    "Stats",
                    list @ ("SkillChains" | "SpellChains" | "TalentChains"),
                    n,
                    rest @ ..,
                ] => self.chain(list, n.parse().ok()?)?.field(rest),
                ["Name"] => self.member(at, &["Name"]),
                ["Portrait"] => self.member(at, &["Portrait"]),
                ["ID"] => Some(self.levelup.to_string()),
                rest => self.member(at, rest),
            };
        }
        // The creature being made, under either of its names (`CharGenCreature`, or the screen's `GUI.SelectedChar` while
        // creation is up): its race, and its class (property 27) and background (property 37) as the creation movie asks them
        // for the background defaults' row (CreatureUtils.BackgroundDefaultsIndex).
        if self.front_end == 1
            && let Some(tail) = path
                .strip_prefix("CharGenCreature.")
                .or_else(|| path.strip_prefix("GUI.SelectedChar."))
        {
            match tail {
                "Stats.Race" => return Some(self.chargen_race.to_string()),
                "Attributes.27.Total" => return Some(self.chargen_class.to_string()),
                "Attributes.37.Total" => return Some(self.chargen_background.to_string()),
                _ => {}
            }
            // The rest is the creature's own tokens, its ID the one every page's message carries (CharGen.as observes
            // `CharGenCreature.ID` for CharGen.CreatureID; the game answers the hero's, 130 in a new game, read through
            // Eluvian), so FindAbilityChains and the assignments name the hero. The ID is there before the hero's first
            // reading (the movie's CharGen.StartScene observes it on its first frame).
            if tail == "ID" {
                return Some(self.hero.to_string());
            }
            if let Some(m) = &self.chargen_creature {
                let parts: Vec<&str> = tail.split('.').collect();
                return match parts.as_slice() {
                    // The lists FindAbilityChains made for it, as the level-up's.
                    [
                        "Stats",
                        list @ ("SkillChains" | "SpellChains" | "TalentChains"),
                        n,
                        rest @ ..,
                    ] => self.chain(list, n.parse().ok()?)?.field(rest),
                    rest => self.member_fields(m, false, rest),
                };
            }
        }
        let parts: Vec<&str> = path.split('.').collect();
        let (root, rest) = parts.split_first()?;
        match *root {
            "Party" => self.party(rest),
            // The screen's creature, under either name.
            "GUI" if rest.first() == Some(&"SelectedChar") => self.selected_member(&rest[1..]),
            "GUI" => match rest {
                ["Dragging"] => Some(u8::from(self.drag.active).to_string()),
                // `GuiHighlights.<n>`: the `HighlightInfo` (ctor 0x0060E840) of slot n, its `Highlight` (bool, +0x58) and
                // `HighlightArg` (int, +0x68) as `SetGuiHighlight` (0x0060EA60) wrote them; a slot cleared by
                // `SetAllGuiHighlights` (0x0060EAE0) or never set reads false and 0. No member past the array's count.
                ["GuiHighlights", n, field] => {
                    let slot = self.gui_highlights.get(n.parse::<usize>().ok()?)?;
                    match *field {
                        "Highlight" => Some(u8::from(slot.is_some()).to_string()),
                        "HighlightArg" => Some(slot.unwrap_or(0).to_string()),
                        _ => None,
                    }
                }
                // `DragData::DragData` (0x0060DD80): the fields as the constructor leaves them.
                ["DragData", field] => crate::gui::views::drag_data_default(field).map(Into::into),
                // The book the screens are read in, drawn behind and over them while one is up.
                ["ShowBookBack"] => Some(u8::from(self.book_up()).to_string()),
                // Clear, until a movie writes them: the constructor (0x00613B40) builds `ShowRawFormattingTags` (+0x238)
                // from a byte of 0 (0x00613D16, attribute at 0x00613D1A) and `QuickbarXMax` (+0x258) from an int of 0
                // (0x00613D3E, attribute at 0x00613D42).
                ["ShowRawFormattingTags" | "QuickbarXMax"] => Some("0".into()),
                _ => None,
            },
            // An empty hint is the engine's value, which the movie ignores; its own `SetText("")` leaves Ruffle's field showing
            // "null", so a blank is given instead (the movie then writes it over, and fades it in, as it does a hint).
            "GUICrafting" => super::panels::crafting::get(self.crafting.as_ref()?, rest),
            "Journal" if rest.first() == Some(&"ChanterBoard") => {
                super::panels::chanters::get(self.chanters.as_ref()?, &rest[1..])
            }
            "Journal" => self.journal_path(rest),
            "Tutorials" => super::panels::tutorials::get(&self.tutorials, rest),
            "Area" => {
                let m = &self.mapview.map;
                match rest {
                    ["Minimap"] => Some(m.texture.clone()),
                    ["MinimapLeft"] => Some(m.left.to_string()),
                    ["MinimapRight"] => Some(m.right.to_string()),
                    ["MinimapTop"] => Some(m.top.to_string()),
                    ["MinimapBottom"] => Some(m.bottom.to_string()),
                    ["MinimapWidth"] => Some(m.width.to_string()),
                    ["MinimapHeight"] => Some(m.height.to_string()),
                    ["North"] => Some(self.mapview.north.to_string()),
                    ["ResRef"] => Some(m.resref.clone()),
                    _ => None,
                }
            }
            // `GUIMain::GUIMain` 0x00733320: the scene's one attribute, MinimapDistance, a float whose default is 36.0 (0x00B1A72C).
            "GUIMain" if rest == ["MinimapDistance"] => Some("36".into()),
            "Player" => match rest {
                ["MapZoom"] => Some(self.map_zoom.to_string()),
                ["LegendVisible"] => Some(u8::from(self.legend_visible).to_string()),
                _ => None,
            },
            "GameModeExplore" => match rest {
                ["CameraPivotPositionX"] => Some(self.mapview.pivot.0.to_string()),
                ["CameraPivotPositionY"] => Some(self.mapview.pivot.1.to_string()),
                _ => None,
            },
            // The waypoints' map notes, which the area map pins (the notice is the list's digest).
            "MapNoteList" => match rest {
                ["MapNotes"] => Some(self.mapview.digest(self.mapview.notes.iter().map(|n| &n.at))),
                ["MapNotes", n, tail @ ..] => {
                    let note = self.mapview.notes.get(n.parse::<usize>().ok()?)?;
                    match tail {
                        ["MapNote"] => Some(note.text.clone()),
                        ["Icon"] => Some(note.icon.clone()),
                        _ => note.at.field(tail),
                    }
                }
                _ => Some(String::new()),
            },
            "Objects" => match rest {
                [id, tail @ ..] => {
                    let id: u32 = id.parse().ok()?;
                    let m = self.members.iter().find(|m| m.id == id);
                    match tail {
                        ["IsInParty"] => Some(u8::from(m.is_some()).to_string()),
                        ["Name"] => Some(m.map_or_else(String::new, |m| m.name.clone())),
                        ["Rank"] => Some("0".into()),
                        ["Stats", "RaceName"] => Some(m.map_or_else(String::new, |m| m.race_name.clone())),
                        ["Attributes", _, _] => Some("0".into()),
                        _ => None,
                    }
                }
                _ => None,
            },
            "WorldMap" => {
                let w = &self.worldmap;
                match rest {
                    ["GUIStatus"] => Some("2".into()),
                    ["GUITravelStatus"] => Some(w.travel_status.to_string()),
                    ["LastClickedPinIndex"] => Some("-1".into()),
                    // A `MapObject*` attribute (WorldMap+0x78, 0x00702175). Unset it reads 0, which disables the movie's
                    // toggle button (`ToggleMapButton_mc_init`); set it is a node with no number of its own (as Eluvian
                    // reads it in Denerim), null to the movie. `inferred`: the pointer attribute's text (slot 11 of vftable 0x00B15494,
                    // the pointer as an integer, "0" unset) is not what the movie was seen to read once set.
                    ["SecondaryMap"] => w.other.is_none().then(|| "0".into()),
                    ["SecondaryMap", "Type"] => w.other.map(|k| k.to_string()),
                    ["PrimaryMap", tail @ ..] => match tail {
                        ["Type"] => Some(w.kind.to_string()),
                        ["ResourceName"] => Some(w.resource.clone()),
                        ["PlayerLocation", "AreaTag"] => Some(w.player_area.clone()),
                        ["Locations"] => Some(
                            w.pins
                                .iter()
                                .map(|p| format!("{}{}", p.tag, p.state))
                                .collect::<Vec<_>>()
                                .join(","),
                        ),
                        // The route's points, before the random encounter (its last the encounter's) and after it.
                        [
                            list @ ("TravelPathBeforeRandomEncounter" | "TravelPathAfterRandomEncounter"),
                            n,
                            f,
                        ] => {
                            let points = if *list == "TravelPathBeforeRandomEncounter" {
                                &w.before
                            } else {
                                &w.after
                            };
                            let (x, y) = points.get(n.parse::<usize>().ok()?)?;
                            match *f {
                                "X" => Some(x.to_string()),
                                "Y" => Some(y.to_string()),
                                _ => None,
                            }
                        }
                        ["Locations", n, f] => {
                            let p = w.pins.get(n.parse::<usize>().ok()?)?;
                            match *f {
                                "State" => Some(p.state.to_string()),
                                "Type" => Some(p.kind.to_string()),
                                "X" => Some(p.x.to_string()),
                                "Y" => Some(p.y.to_string()),
                                "Name" => Some(p.name.clone()),
                                "Tooltip" => Some(p.tooltip.clone()),
                                "Tag" => Some(p.tag.clone()),
                                "AreaTag" => Some(p.area.clone()),
                                "RecentlyActivated" => Some("0".into()),
                                _ => None,
                            }
                        }
                        _ => None,
                    },
                    _ => None,
                }
            }
            "GUIJournal" => self.journal_scene.get(rest),
            "ContentManager" => match rest {
                ["DlcEnabled"] | ["DirtyOfferCount"] | ["DirtyProgressCount"] => Some("0".into()),
                _ => None,
            },
            "SaveLoad" => match rest {
                ["Mode"] => Some(self.saves.mode.to_string()),
                ["OpenSlot"] => Some(self.saves.open_slot.to_string()),
                // CurrentHero (+0xBC) and CurrentHeroDir (+0xE4), the attributes `SaveLoadProxy::SaveLoadProxy` (0x006D2230)
                // registers by those names, set together (`ResetForPregame` 0x006D0720, `ImportHeroFromSave` 0x006D1850):
                // the chosen hero's Name (HeroInfo +0x70, 0x006D0824) and its folder (HeroInfo +0x98, 0x006D086F), which the
                // list here is keyed by.
                ["CurrentHero"] => Some(self.saves.current_hero().to_owned()),
                ["CurrentHeroDir"] => Some(self.saves.hero.clone()),
                ["SavingEnabled"] => Some(u8::from(self.saving_enabled).to_string()),
                ["ImportItemIssues"] => Some(u8::from(self.saves.import_item_issues).to_string()),
                // The lists' notices: their string forms (the screens rebuild when they change).
                ["SaveFileList"] => Some(
                    self.saves
                        .files
                        .iter()
                        .map(|e| format!("{}:{}:{}", e.slot, e.kind, e.name))
                        .collect::<Vec<_>>()
                        .join(","),
                ),
                ["HeroList"] => Some(
                    self.saves
                        .heroes
                        .iter()
                        .map(|h| h.name.clone())
                        .collect::<Vec<_>>()
                        .join(","),
                ),
                ["SaveFileList", n, tail @ ..] => self.saves.files.get(n.parse::<usize>().ok()?)?.field(tail),
                ["HeroList", n, tail @ ..] => self.saves.heroes.get(n.parse::<usize>().ok()?)?.field(tail),
                _ => None,
            },
            "GUILoading" if rest == ["LoadingText"] => Some(if self.loading_text.is_empty() {
                " ".into()
            } else {
                self.loading_text.clone()
            }),
            "GameMode" if rest == ["CloseSceneCompletely"] => Some("1".into()),
            "GUICharacterRecord" if rest == ["GameCompletionPercentage"] => Some(self.completion.to_string()),
            "SelectedChar" => self.selected_member(rest),
            "GameModeController" => match rest {
                ["CurrentGameMode"] => Some((self.game_mode as i32).to_string()),
                _ => None,
            },
            "GUIInventory" => match rest {
                ["ShowContainer"] => Some(u8::from(self.container.is_some()).to_string()),
                ["ContainerHasPlotItems"] => {
                    Some(u8::from(self.container.as_ref().is_some_and(|c| c.has_plot_items)).to_string())
                }
                ["CanAddItemsToContainer"] => {
                    Some(u8::from(self.container.as_ref().is_some_and(|c| c.can_add)).to_string())
                }
                // The list's notice: its string form.
                ["ContainerView"] => Some(
                    self.container
                        .as_ref()?
                        .items
                        .iter()
                        .map(|i| format!("{}x{}", i.id, i.stack))
                        .collect::<Vec<_>>()
                        .join(","),
                ),
                ["PartyBackpackView"] | ["PartyPlotItemsView"] => Some(
                    self.backpack_items
                        .iter()
                        .map(|i| format!("{}x{}", i.id, i.stack))
                        .collect::<Vec<_>>()
                        .join(","),
                ),
                ["PartyBackpackView", n, tail @ ..] | ["PartyPlotItemsView", n, tail @ ..] => {
                    let at = n.parse::<usize>().ok()?;
                    let item = self.backpack_items.get(at)?;
                    // Only the backpack's view has the creature (GUIInventory +0x1FC, 0x007319E0).
                    let instance = self
                        .backpack_instances
                        .get(at)
                        .and_then(Option::as_ref)
                        .filter(|_| rest.first() == Some(&"PartyBackpackView"));
                    match tail {
                        ["GroupSize"] => Some(item.group_size.max(1).to_string()),
                        // The pointer's text as the quickbar's `QuickSlots.<n>` answers it: the instance's ability, 0
                        // for null.
                        ["AbilityInstance"] => Some(instance.map_or(0, |s| s.ability).to_string()),
                        ["AbilityInstance", field @ ..] => self.slot(instance?, field),
                        ["Item", field @ ..] => item.field(field),
                        _ => None,
                    }
                }
                ["ContainerView", n, tail @ ..] => {
                    let item = self.container.as_ref()?.items.get(n.parse::<usize>().ok()?)?;
                    match tail {
                        ["GroupSize"] => Some(item.group_size.max(1).to_string()),
                        ["AbilityInstance"] => Some("0".into()),
                        ["Item", field @ ..] => item.field(field),
                        _ => None,
                    }
                }
                _ => None,
            },
            "PartyPicker" => self.picker.as_ref()?.get(rest),
            "GUIDeath" if rest == ["DeathHint"] => Some(self.death_hint.clone()),
            "Store" => {
                let s = self.store.as_ref()?;
                match rest {
                    [] | ["ID"] => Some(s.id.to_string()),
                    ["Name"] => Some(s.name.clone()),
                    ["MarkUp"] => Some(s.markup.to_string()),
                    ["MarkDown"] => Some(s.markdown.to_string()),
                    _ => None,
                }
            }
            "GUIStore" => {
                let digest = |items: &[ItemView]| {
                    items
                        .iter()
                        .map(|i| format!("{}x{}s{}", i.id, i.stack, i.store_flag))
                        .collect::<Vec<_>>()
                        .join(",")
                };
                let entry = |items: &[ItemView], n: &str, tail: &[&str]| {
                    let item = items.get(n.parse::<usize>().ok()?)?;
                    match tail {
                        ["GroupSize"] => Some(item.group_size.max(1).to_string()),
                        ["AbilityInstance"] => Some("0".into()),
                        ["Item", field @ ..] => item.field(field),
                        _ => None,
                    }
                };
                let store = self.store.as_ref().map_or(&[][..], |s| &s.items[..]);
                match rest {
                    ["StoreView"] => Some(digest(store)),
                    ["PartyBackpackView"] => Some(digest(&self.backpack_items)),
                    ["StoreView", n, tail @ ..] => entry(store, n, tail),
                    ["PartyBackpackView", n, tail @ ..] => entry(&self.backpack_items, n, tail),
                    _ => None,
                }
            }
            // The item split's stack (`GUIPopupLayer.ItemStack` is the item's id, which the store's Popups.ShowItemSplitDialog
            // writes): its cost, trade state and icon, for the sale's value.
            "GUIPopupLayer" => match rest {
                ["ItemStack", field @ ..] if !field.is_empty() => {
                    let id = self.written.get("GUIPopupLayer.ItemStack")?.parse().ok()?;
                    self.item(id)?.field(field)
                }
                // Not yet written: as ResetPopup (0x00708C70) leaves it (popup.rs).
                [name] => super::panels::popup::unset(name),
                _ => None,
            },
            // Not yet written: as the scene's constructor (0x00720460) makes them (examine.rs).
            "GUIItemExamine" => match rest {
                [name] => super::system::gui_item_examine(name),
                _ => None,
            },
            "GUIBookback" => match rest {
                ["ShowBlack"] => Some(u8::from(self.bookback.show_black).to_string()),
                ["ShowContents"] => Some(u8::from(self.bookback.show_contents).to_string()),
                _ => None,
            },
            "Container" => {
                let c = self.container.as_ref()?;
                match rest {
                    ["ID"] => Some(c.id.to_string()),
                    ["Name"] => Some(c.name.clone()),
                    ["Tag"] => Some(c.tag.clone()),
                    ["Inventory"] => Some(c.items.len().to_string()),
                    _ => None,
                }
            }
            "Paperdoll" => match rest {
                ["CameraMode"] => Some(self.paperdoll.camera_mode.to_string()),
                ["PaperCreature", "Portrait"] => self.paperdoll.portrait.clone(),
                ["PaperCreature", "PortraitProperties", "PortraitTint"] => Some(self.paperdoll.tint.to_string()),
                // Whether the head has a tattoo (the dwarf commoner's prompt, AppearanceSoundSetScene.as:540): the token
                // SetTattoo (0x008039B0) writes, `value != 0` (RegisterTokens 0x007BD030 gives it the paperdoll's +0x154);
                // here the Tattoo slider's value as the movie left it, which is what the setter was given. The engine's
                // value is the last call's, and the editor's reset (0x00808040) does not clear it. The origin's first tattoo
                // (the Dalish elf's, the dwarf commoner's: `SetTattoo(1.0)` at 0x0080AAF7, entry 1 of the list at +0x2C4,
                // 0x008039B0) is the slider's first value, the place 0x00805F20 reads back for the entry the head wears.
                ["HasTattoo"] => {
                    let at = self.appearance.sliders.iter().position(|s| s.id == 0x22)?;
                    let path = format!("GUICharGen.AppearanceSliders.{at}.Value");
                    let value = self.written.get(&path).and_then(|v| v.parse::<f32>().ok());
                    Some(u8::from(value.unwrap_or(self.appearance.sliders[at].value) != 0.0).to_string())
                }
                _ => None,
            },
            "GUICharGen" => match rest {
                ["ImportEnabled"] => Some(u8::from(self.chargen_import).to_string()),
                // GUICharGen's CharCreatorRunning (the bool attribute at +0xD8, registered at 0x0073B67F): made false by the
                // constructor (0x0073B50B) and written by nothing else: GUICharGen's own code reaches +0xD8 only in its
                // constructors and destructor, and no function but that constructor and DebugOptions' (0x006F8A80, its
                // `CharCreatorCharGen` option, 0x006F9304) names the token, so false in the game, as the running game answers in a new game.
                // The movie then offers Quick Play and Play, which ask the
                // difficulty and end creation (CharGen.PromptDifficulty), where true gave Done and Exit.
                ["CharCreatorRunning"] => Some("0".into()),
                _ => super::panels::appearance::get(&self.appearance, rest),
            },
            // The start menu's buttons are shown at once (the movie waits on this; nothing else is loading under it), and its
            // module list (Other Campaigns) is empty: the add-ins' campaigns are not played.
            "GameMode" if rest == ["ShowStartMenuContents"] => Some("1".into()),
            // The titles of the credits' entries (`GameModePregame`'s CreditEntryNames, the list of string attributes at +0x9C
            // registered at 0x0064D6ED), which the start menu's module list shows.
            "GameModePregame" => match rest {
                ["CreditEntryNames", n] => n
                    .parse::<usize>()
                    .ok()
                    .and_then(|n| self.credit_entries.get(n))
                    .map(|e| e.title.clone()),
                _ => None,
            },
            "GUICredits" => match rest {
                ["CreditsText"] => self.credits_text.as_ref().map(|c| c.0.clone()),
                ["CreditsNewlines"] => self.credits_text.as_ref().map(|c| c.1.to_string()),
                _ => None,
            },
            "Client" if rest == ["VersionString"] => Some(version_string()),
            "CharGenCreature" => match rest {
                ["ID"] => Some("1".into()),
                ["Stats", "Race"] => Some(self.chargen_race.to_string()),
                _ => None,
            },
            "Cutscene" => match rest {
                ["SubtitleText"] => Some(self.subtitle.clone()),
                _ => None,
            },
            "Conversation" => {
                let c = self.conversation.as_ref();
                match rest {
                    ["NPCLine"] => Some(c.map_or_else(String::new, |c| c.line.clone())),
                    ["Picture"] => Some(c.map_or_else(String::new, |c| c.picture.clone())),
                    // The container's notice: its string form (changes with what it holds).
                    ["Responses"] => Some(c.map_or_else(String::new, |c| {
                        c.responses
                            .iter()
                            .map(|(t, i)| format!("{i}:{t}"))
                            .collect::<Vec<_>>()
                            .join("\n")
                    })),
                    ["Responses", n, "Text"] => c?.responses.get(n.parse::<usize>().ok()?).map(|r| r.0.clone()),
                    ["Responses", n, "Icon"] => c?.responses.get(n.parse::<usize>().ok()?).map(|r| r.1.to_string()),
                    ["ResponsesReady"] => Some(u8::from(c.is_some_and(|c| c.ready)).to_string()),
                    ["HasVO"] => Some(u8::from(c.is_some_and(|c| c.has_voice)).to_string()),
                    _ => None,
                }
            }
            // The manager's `Scaleform` token object holds two attributes, `EnableDebugMovie` (+0x190) and `Platform` (+0x1A0,
            // L"PC" stored at 0x00517BB3; DAOLib dev/GUI.md): no `IsMac`, so `GuiExternal::GetValue` (0x0051EC60) finds
            // nothing for `Scaleform.IsMac` and answers null, false to the movies (a string "0" is true in a SWF 7 or later
            // movie, and hid the options' Full Screen box, #497).
            "Scaleform" => match rest {
                ["Platform"] => Some("PC".into()),
                _ => None,
            },
            "DebugOptions" => Some("0".into()),
            // Online features are the game's own servers': Paragon is offline, so the login widget offers the log in it shows
            // a profile that has not logged in.
            "OnlineFeatures" => match rest {
                ["LoggedIn"] => Some("0".into()),
                ["AccountName"] => Some(String::new()),
                _ => None,
            },
            // The configured resolution (DragonAge.ini's [VideoOptions]): the window's here.
            "ClientOptions" => match rest {
                ["OnlineOptions", "EnableOnlineFeatures"] => Some("0".into()),
                _ => self.options.get(rest),
            },
            // The keys the game starts with (its default mappings): the quickslots 1 to 9 and 0, and a few screens.
            "InputMappings" => match rest {
                ["Mappings", name, which @ ("PrimaryMappedKey" | "SecondaryMappedKey")] => {
                    let slot = usize::from(*which == "SecondaryMappedKey");
                    let from_table = self.keys.get(*name).map(|k| k[slot].clone());
                    Some(match (*name, slot) {
                        // Not in keymap.gda: set in code (0x006E2FD0), not remappable.
                        ("PerformPrimaryAction", 0) => "Right-click".to_owned(),
                        ("PerformSecondaryAction", 0) => "Shift + Right-click".to_owned(),
                        _ => from_table.unwrap_or_default(),
                    })
                }
                // The key list of the options' Controls tab: each action's label, whether it waits for a key in either slot,
                // and the last remap's report.
                ["Mappings", name, "Description"] => {
                    Some(self.key_descriptions.get(*name).cloned().unwrap_or_default())
                }
                ["Mappings", name, which @ ("RemappingPrimary" | "RemappingSecondary")] => {
                    let slot = usize::from(*which == "RemappingSecondary");
                    let action = crate::input::tables::Action::ALL
                        .into_iter()
                        .find(|a| a.name() == *name);
                    let waiting = action.is_some_and(|a| self.remapping.flag(a, slot));
                    Some(if waiting { "1" } else { "0" }.into())
                }
                ["RemappingError"] => Some(self.remapping_error.clone()),
                _ => None,
            },
            _ => None,
        }
    }

    /// ReplaceDesignerTags (0x0051F110, lib-agent-2's reading): first a plain replace-all of each row of `dialog_tags` (table
    /// 143: DialogTag to MarkupTag) in row order, then each `<Name/>` the engine knows (the hero's names, the keys as bound)
    /// by its text; any other tag is left. A replacement is rescanned from the next character.
    /// The scan steps one place past each `<` whatever took the tag's place (0x0051F2BD) and ends at the text's length
    /// (0x0051F2C0), so the character after a tag that became nothing is not looked at, and a tag that became nothing at
    /// the end of the text ends the scan; a `<` with no `>` after it ends it too (0x0051F252).
    /// A row whose DialogTag is empty is passed over: the game's table has none, and `ReplaceAll` (0x004C3000) is not
    /// read here.
    /// `string` is the talk table's text of a string reference (the mouse words).
    pub fn replace_designer_tags(
        &self,
        text: &str,
        rows: &[(String, String)],
        string: impl Fn(u32) -> Option<String>,
    ) -> String {
        let mut text = text.to_owned();
        for (from, to) in rows {
            if !from.is_empty() {
                text = text.replace(from.as_str(), to);
            }
        }
        let mut at = 0;
        while let Some(open) = text.get(at..).and_then(|rest| rest.find('<')).map(|i| i + at) {
            let Some(close) = text[open..].find('>').map(|i| i + open) else {
                break;
            };
            if let Some(value) = self.designer_token(&text[open..=close], &string) {
                text.replace_range(open..=close, &value);
            }
            at = open + text[open..].chars().next().map_or(1, char::len_utf8);
        }
        text
    }

    /// What one `<Name/>` stands for, if the engine knows it.
    fn designer_token(&self, tag: &str, string: &impl Fn(u32) -> Option<String>) -> Option<String> {
        // `ExpandDesignerTag` (0x0051D620): with no party every tag is copied back unchanged before the switch (0x0051D667).
        if self.partyless {
            return None;
        }
        let name = tag.strip_prefix('<')?.strip_suffix("/>")?;
        // The mouse's words (the same switch, 0x0051D620: each case a pair of talk-table strings, the second where the
        // options swap the buttons, ClientOptions +0x350 as controls.rs reads it; the cases' hashes are the CRC-32 of
        // the tag's UTF-16 text, brackets included, as 0x004CA9A0 makes them).
        let swapped = self.options.number("ControlOptions.SwapMouseButtons") != 0.0;
        let mouse = |plain: u32, other: u32| string(if swapped { other } else { plain });
        match name {
            "LeftClickDefault" => return mouse(399_132, 399_131),
            "RightClickDefault" => return mouse(399_131, 399_132),
            "LeftClickDefaultCapped" => return mouse(330_711, 330_712),
            "RightClickDefaultCapped" => return mouse(330_712, 330_711),
            "RightClickingDefault" => return mouse(399_133, 399_134),
            "LeftClickingDefault" => return mouse(399_134, 399_133),
            "RightClickingDefaultCapped" => return mouse(399_135, 399_136),
            "LeftClickingDefaultCapped" => return mouse(399_136, 399_135),
            "RightButtonDefault" => return mouse(399_137, 399_138),
            "LeftButtonDefault" => return mouse(399_138, 399_137),
            _ => {}
        }
        // GroupedInputMappings::GetKeyText (0x00894710, its 29 callers all in this switch): the primary key's text, else the
        // secondary's, else "No key mapped" (talk string 399143, pushed at 0x00894784).
        let key = |action: &str| {
            let mapped = |which: &str| {
                self.get(&format!("InputMappings.Mappings.{action}.{which}MappedKey"))
                    .filter(|text| !text.is_empty())
            };
            mapped("Primary")
                .or_else(|| mapped("Secondary"))
                .or_else(|| string(399_143))
        };
        let action = match name {
            // `GetFirstNameString` 0x0062ECA0, `GetLastNameString` 0x0062ECB0, `GetFullNameString` 0x0062ECC0,
            // `GetDogNameString` 0x0062ED50.
            "FirstName" => return Some(self.names.first.clone()),
            "LastName" => return Some(self.names.last.clone()),
            "FullName" => return Some(self.names.full()),
            "DogName" => return Some(self.names.dog.clone()),
            "InventoryKey" => "ToggleInventory",
            "JournalKey" => "ToggleJournal",
            "PauseKey" => "TogglePause",
            "TacticsKey" => "ToggleTactics",
            "AreaMapKey" => "ToggleMap",
            "MainMenuKey" => "ToggleMainMenu",
            "CharacterRecordKey" => "ToggleCharacterRecord",
            "SkillsKey" => "ToggleSkills",
            "PartySelectKey" => "ToggleFullPartySelect",
            "HoldPositionsKey" => "ToggleHoldParty",
            "SwapWeaponsKey" => "SwapWeaponSets",
            // The rest of the switch's keys (0x0051D620; DAOLib dev/GUI.md, "Stage 2 token table"): ZoomOutMouse's case pushes
            // "ZoomOut" (0x00AF5BBC, at 0x0051E103) before the binding lookup 0x00894710. A tutorial's "Zoom out
            // (<ZoomOutMouse/>)" read "Zoom out ()" without them, the movie's htmlText dropping the tag it did not know.
            "RunWalkKey" => "ToggleRunWalk",
            "QuickSaveKey" => "QuickSave",
            "QuickLoadKey" => "QuickLoad",
            "ScreenshotKey" => "Screenshot",
            "HighlightKey" => "HighlightObjects",
            "MoveForwardKey" => "RunCharacterForward",
            "MoveBackwardKey" => "RunCharacterBackward",
            "MoveLeftKey" => "RunCharacterLeft",
            "MoveRightKey" => "RunCharacterRight",
            "CameraLeft" => "MoveCameraLeft",
            "CameraRight" => "MoveCameraRight",
            "ZoomInMouse" => "ZoomIn",
            "ZoomOutMouse" => "ZoomOut",
            "SelectChar1" => "SelectPartyMember1",
            "SelectChar2" => "SelectPartyMember2",
            "SelectChar3" => "SelectPartyMember3",
            "SelectChar4" => "SelectPartyMember4",
            "SpellsTalentsKey" => "ToggleSpellsTalents",
            _ => return None,
        };
        key(action)
    }

    /// A path below `Journal`: the quests, the groups, the codex, the conversation history.
    fn journal_path(&self, rest: &[&str]) -> Option<String> {
        let j = &self.journal;
        let list = |name: &str| match name {
            "PlotList" => Some(&j.plots),
            "CompletedPlots" => Some(&j.completed),
            _ => None,
        };
        match rest {
            // A list's notice is its contents' digest: the screen rebuilds when it changes.
            [name @ ("PlotList" | "CompletedPlots")] => Some(
                list(name)?
                    .iter()
                    .map(|q| {
                        format!(
                            "{}{}{}{}",
                            q.resref,
                            u8::from(q.completed),
                            q.description.len(),
                            u8::from(q.updated)
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(","),
            ),
            [name @ ("PlotList" | "CompletedPlots"), n, tail @ ..] => {
                list(name)?.get(n.parse::<usize>().ok()?)?.field(tail)
            }
            ["PlotGroups", n, tail @ ..] => {
                let g = j.groups.get(n.parse::<usize>().ok()?)?;
                match tail {
                    ["ResRef"] => Some(g.resref.clone()),
                    ["Name"] => Some(g.name.clone()),
                    ["Priority"] => Some(g.priority.to_string()),
                    ["ExpandedInCurrentQuests"] | ["ExpandedInCompletedQuests"] => Some("0".into()),
                    _ => None,
                }
            }
            ["ActivePlot", tail @ ..] => {
                let q = j.plots.iter().find(|q| q.resref == j.active)?;
                q.field(tail)
            }
            ["CodexUpdated"] => Some(u8::from(j.codex.iter().flat_map(|g| &g.entries).any(|e| e.updated)).to_string()),
            ["CodexGroups"] => Some(j.codex.iter().map(|g| g.name.clone()).collect::<Vec<_>>().join(",")),
            ["CodexGroups", n, tail @ ..] => {
                let g = j.codex.get(n.parse::<usize>().ok()?)?;
                match tail {
                    ["CodexGroup"] => Some(g.group.to_string()),
                    ["Name"] => Some(g.name.clone()),
                    ["Updated"] => Some(u8::from(g.entries.iter().any(|e| e.updated)).to_string()),
                    ["CodexList", m, rest @ ..] => {
                        let e = g.entries.get(m.parse::<usize>().ok()?)?;
                        match rest {
                            ["ResRef"] => Some(e.resref.clone()),
                            ["Name"] => Some(e.name.clone()),
                            ["Locked"] => Some(u8::from(e.locked).to_string()),
                            ["Updated"] => Some(u8::from(e.updated).to_string()),
                            ["Index"] => Some(e.index.to_string()),
                            ["Descriptions", k] => e.descriptions.get(k.parse::<usize>().ok()?).cloned(),
                            _ => None,
                        }
                    }
                    _ => None,
                }
            }
            // The conversation history (the journal's `Conversations`, +0x188, newest first; DAOLib dev/PLOTS.md, "The
            // conversation history"): the list's notice is its contents' digest. Each line's `Speaker` and `Line` are unsigned
            // int attributes holding string ids and `Player` a bool (`ConversationLine::ConversationLine` 0x006ECFE0), which the
            // movie reads as they are and turns into text itself.
            ["Conversations"] => Some(
                j.conversations
                    .iter()
                    .map(|r| {
                        r.iter()
                            .map(|[s, l, p]| format!("{s}:{l}:{p}"))
                            .collect::<Vec<_>>()
                            .join(";")
                    })
                    .collect::<Vec<_>>()
                    .join(","),
            ),
            ["Conversations", n, "ConversationLines", m, field] => {
                let record = j.conversations.get(n.parse::<usize>().ok()?)?;
                let [speaker, line, player] = *record.get(m.parse::<usize>().ok()?)?;
                match *field {
                    "Speaker" => Some(speaker.to_string()),
                    "Line" => Some(line.to_string()),
                    "Player" => Some(u8::from(player != 0).to_string()),
                    _ => None,
                }
            }
            // The area map's plot givers and destinations (the list's notice is its digest; each member's path is read by the
            // movie as `SharedMap` reads it: a destination's name and place through its `Object`).
            ["PlotGivers"] => Some(self.mapview.digest(self.mapview.givers.iter())),
            ["PlotGivers", n, tail @ ..] => self.mapview.givers.get(n.parse::<usize>().ok()?)?.field(tail),
            ["PlotDestinations"] => Some(self.mapview.digest(self.mapview.destinations.iter().map(|d| &d.object))),
            ["PlotDestinations", n, tail @ ..] => {
                let d = self.mapview.destinations.get(n.parse::<usize>().ok()?)?;
                match tail {
                    ["Object", rest @ ..] => d.object.field(rest),
                    ["Tooltip"] => Some(d.tooltip.clone()),
                    ["ActiveQuest"] => Some(u8::from(d.active).to_string()),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// How many members a list has (`GetNumMembers`).
    pub fn count(&self, path: &str) -> usize {
        match path {
            "WorldMap.PrimaryMap.Locations" => return self.worldmap.pins.len(),
            "WorldMap.PrimaryMap.TravelPathBeforeRandomEncounter" => return self.worldmap.before.len(),
            "WorldMap.PrimaryMap.TravelPathAfterRandomEncounter" => return self.worldmap.after.len(),
            _ => {}
        }
        if path == "GameModePregame.CreditEntryNames" {
            return self.credit_entries.len();
        }
        match path {
            "Journal.PlotGivers" => return self.mapview.givers.len(),
            "Journal.PlotDestinations" => return self.mapview.destinations.len(),
            "MapNoteList.MapNotes" => return self.mapview.notes.len(),
            _ => {}
        }
        if let Some(n) = super::panels::tutorials::count(&self.tutorials, path) {
            return n;
        }
        if let Some(n) = super::panels::chanters::count(self.chanters.as_ref(), path) {
            return n;
        }
        if let Some(n) =
            super::panels::tactics::count(self.members.get(self.selected).and_then(|m| m.tactics.as_ref()), path)
        {
            return n;
        }
        if let Some(n) = super::panels::crafting::count(self.crafting.as_ref(), path) {
            return n;
        }
        if let Some(n) = super::panels::upgrade::count(self, path) {
            return n;
        }
        if let Some(n) = super::panels::fademap::count(self, path) {
            return n;
        }
        if let Some(n) = super::panels::appearance::count(&self.appearance, path) {
            return n;
        }
        if let Some(rest) = path.strip_prefix("Journal.") {
            let parts: Vec<&str> = rest.split('.').collect();
            let j = &self.journal;
            return match parts.as_slice() {
                ["PlotList"] => j.plots.len(),
                ["CompletedPlots"] => j.completed.len(),
                ["PlotGroups"] => j.groups.len(),
                ["CodexGroups"] => j.codex.len(),
                ["CodexGroups", n, "CodexList"] => n
                    .parse::<usize>()
                    .ok()
                    .and_then(|n| j.codex.get(n))
                    .map_or(0, |g| g.entries.len()),
                ["CodexGroups", n, "CodexList", m, "Descriptions"] => n
                    .parse::<usize>()
                    .ok()
                    .and_then(|n| j.codex.get(n))
                    .zip(m.parse::<usize>().ok())
                    .and_then(|(g, m)| g.entries.get(m))
                    .map_or(0, |e| e.descriptions.len()),
                ["Conversations"] => j.conversations.len(),
                ["Conversations", n, "ConversationLines"] => n
                    .parse::<usize>()
                    .ok()
                    .and_then(|n| j.conversations.get(n))
                    .map_or(0, Vec::len),
                _ => 0,
            };
        }
        if let Some(list) = path.strip_prefix("ClientOptions.") {
            return self.options.count(list).unwrap_or(0);
        }
        match path {
            "PartyPicker.LockedPartyMembers" => self.picker.as_ref().map_or(0, |p| p.locked.len()),
            "PartyPicker.SelectedPartyMember" => self.picker.as_ref().map_or(0, |p| p.chosen.len()),
            "Party.Members" => self.members.len(),
            "Party.Approval" => self.approvals.len(),
            "Party.Alerts" => self.alerts.list.len(),
            "Party.UberAlerts" => self.alerts.uber.len(),
            "Party.Summons" | "Party.PoolMembers" => 0,
            "GUIInventory.PartyBackpackView" | "GUIInventory.PartyPlotItemsView" | "GUIStore.PartyBackpackView" => {
                self.backpack_items.len()
            }
            "GUIStore.StoreView" => self.store.as_ref().map_or(0, |s| s.items.len()),
            "Container.Inventory" | "GUIInventory.ContainerView" => {
                self.container.as_ref().map_or(0, |c| c.items.len())
            }
            "CharGenCreature.Stats.TalentChains" => self.chains.get(&1).map_or(0, Vec::len),
            "CharGenCreature.Stats.SpellChains" => self.chains.get(&2).map_or(0, Vec::len),
            "CharGenCreature.Stats.SkillChains" => self.chains.get(&3).map_or(0, Vec::len),
            "GUI.SelectedChar.Stats.TalentChains" if self.abilities_up() => self.chains.get(&1).map_or(0, Vec::len),
            "GUI.SelectedChar.Stats.SpellChains" if self.abilities_up() => self.chains.get(&2).map_or(0, Vec::len),
            "GUI.SelectedChar.Stats.SkillChains" if self.abilities_up() => self.chains.get(&3).map_or(0, Vec::len),
            "SaveLoad.SaveFileList" => self.saves.files.len(),
            "SaveLoad.HeroList" => self.saves.heroes.len(),
            "Conversation.Responses" => self.conversation.as_ref().map_or(0, |c| c.responses.len()),
            "GUI.SelectedChar.EffectList" | "SelectedChar.EffectList" => self
                .members
                .get(self.selected)
                .or(self.outsider.as_ref())
                .map_or(0, |m| m.effects.len()),
            _ => 0,
        }
    }

    fn party(&self, rest: &[&str]) -> Option<String> {
        match rest {
            ["Members", n, tail @ ..] => {
                let i: usize = n.parse().ok()?;
                self.member(i, tail)
            }
            ["Hero", "ID"] => Some(self.hero.to_string()),
            ["CapturedOnDeath"] => Some(u8::from(self.captured).to_string()),
            ["BackpackSort"] => Some(self.sort.to_string()),
            ["InCamp"] => Some(u8::from(self.in_camp).to_string()),
            ["MemberSelected", n] => {
                let m = self.members.get(n.parse::<usize>().ok()?)?;
                Some(u8::from(self.selection.contains(&m.id)).to_string())
            }
            ["Money", "Total"] => Some(self.money.to_string()),
            // The coins `Money::UpdateDenominations` (0x007C9F50) keeps of the total.
            ["Money", "Gold"] => Some(
                crate::game::items::money::update_denominations(self.money)
                    .gold
                    .to_string(),
            ),
            ["Money", "Silver"] => Some(
                crate::game::items::money::update_denominations(self.money)
                    .silver
                    .to_string(),
            ),
            ["Money", "Copper"] => Some(
                crate::game::items::money::update_denominations(self.money)
                    .copper
                    .to_string(),
            ),
            ["BackpackSize"] => Some(self.backpack.0.to_string()),
            ["BackpackMaxSize"] => Some(self.backpack.1.to_string()),
            ["SelectableMemberCount"] => Some(self.selectable_members.to_string()),
            ["SelectedCount"] => Some(self.selected_count.to_string()),
            ["QuickbarLocked"] => Some(u8::from(self.quickbar_locked).to_string()),
            ["QuickbarExpandValue"] => Some(self.quickbar_expand.to_string()),
            ["HoldPositions"] => Some(u8::from(self.hold).to_string()),
            ["PartyPickerGUIStatus"] => Some(self.picker_status.to_string()),
            ["Approval", ..] | ["Alerts", ..] | ["UberAlerts", ..] => {
                super::panels::approval::get(&self.approvals, &self.alerts, rest)
            }
            _ => None,
        }
    }

    /// A path below the screens' creature, a member of the party or the one outside it.
    fn selected_member(&self, rest: &[&str]) -> Option<String> {
        match self.members.get(self.selected) {
            Some(_) => self.member(self.selected, rest),
            None => self.member_fields(self.outsider.as_ref()?, true, rest),
        }
    }

    /// A member's path below `Party.Members.<i>`: nothing for no such member (so the interface hides it).
    fn member(&self, i: usize, rest: &[&str]) -> Option<String> {
        self.member_fields(self.members.get(i)?, i == self.selected, rest)
    }

    /// A creature's path below its token; `selected` where it is the member whose quickbar `Stats.QuickSlots` gives.
    fn member_fields(&self, m: &Member, selected: bool, rest: &[&str]) -> Option<String> {
        match rest {
            [] | ["ID"] => Some(m.id.to_string()),
            ["Name"] => Some(m.name.clone()),
            ["Tactics", rest @ ..] => {
                super::panels::tactics::get(m.id, m.tactics.as_ref()?, rest, &|e, name| self.tactic_item(e, name))
            }
            ["Portrait"] => m.portrait.clone(),
            ["PortraitProperties", "PortraitTint"] => Some(m.portrait_tint.to_string()),
            // The list's own notice, as a container's is (the movie observes it and then pulls the members): its string form,
            // which changes when an icon comes or goes (`CCCreature::RefreshEffectList` 0x006B9470, run
            // when the creature's effects change, 0x006BBCB0, empties the list, makes an `EffectGUIInfo` for each ability not
            // yet in it and notifies through the list's slot 0x24; the movie reads `GetNumMembers` and the members after it).
            ["EffectList"] => Some(
                m.effects
                    .iter()
                    .map(|i| format!("{}:{}", i.ability, i.hostile))
                    .collect::<Vec<_>>()
                    .join(","),
            ),
            ["EffectList", n, field] => {
                let icon = m.effects.get(n.parse::<usize>().ok()?)?;
                match *field {
                    "AbilityID" => Some(icon.ability.to_string()),
                    "IsConsideredHostile" => Some(u8::from(icon.hostile).to_string()),
                    "RemainingPercent" => Some(number(icon.remaining_percent)),
                    "RemainingTime" => Some(icon.remaining_ms.to_string()),
                    _ => None,
                }
            }
            // Both read the stored flag in Eluvian (a point set without SetCanLevelUp shows neither; after it, both 1).
            ["PortraitLevelUp" | "CanLevelUp"] => Some(u8::from(m.portrait_level_up).to_string()),
            ["UserSelected"] => Some(u8::from(self.selection.contains(&m.id)).to_string()),
            ["CurrentAction"] => Some(m.action.0.clone()),
            ["CurrentActionIcon"] => Some(m.action.1.clone()),
            ["PendingAction"] => Some(m.pending.0.clone()),
            ["PendingActionIcon"] => Some(m.pending.1.clone()),
            ["Attributes", n, which] => {
                // An attribute the creature does not have reads 0.
                let p = n.parse::<i32>().ok()?;
                let (current, total) = m.attributes.get(&p).copied().unwrap_or((0.0, 0.0));
                let (base, modifier) = m.bases.get(&p).copied().unwrap_or((total, 0.0));
                match *which {
                    "Current" => Some(number(current)),
                    "Total" => Some(number(total)),
                    "Base" => Some(number(base)),
                    "Modifier" => Some(number(modifier)),
                    _ => None,
                }
            }
            ["Equipment", n] => m.equipment.get(&n.parse::<i32>().ok()?).map(|i| i.id.to_string()),
            ["Equipment", n, field @ ..] => m.equipment.get(&n.parse::<i32>().ok()?)?.field(field),
            // +0x634 (`LoadEquipmentLayout` 0x006A3EB0).
            ["EquipmentLayout"] => Some(m.equipment_layout.to_string()),
            // The script's switch (+0x5F4), 1 unless a script turned it off.
            ["CanChangeEquipment"] => Some(u8::from(!m.equipment_locked).to_string()),
            // +0x644: the table row's `EnableWeaponSets != 0`.
            ["CanSwitchWeaponSets"] => Some(u8::from(m.can_switch_weapon_sets).to_string()),
            ["ActiveWeaponSet"] => Some(m.weapon_set.to_string()),
            ["InCombat"] => Some(u8::from(m.in_combat).to_string()),
            ["AbilityUpkeepCost"] => Some(number(m.ability_upkeep_cost)),
            ["Stats", "AutoLevelUp"] => Some(u8::from(m.auto_level).to_string()),
            ["Stats", "Race"] => Some(m.race.to_string()),
            ["Stats", "RaceName"] => Some(m.race_name.clone()),
            ["HeroicStats", _, "Total"] | ["HeroicPartyStats", _, "Total"] => Some("0".into()),
            ["Stats", "ClassHasMana"] => Some(u8::from(m.class_has_mana).to_string()),
            ["Stats", "ClassName"] => Some(m.class_name.clone()),
            // The member's own bar lock (its party data's +0, LockQuickslotBar's flag; 0x0071AB10 registers it).
            ["Stats", "QuickbarLocked"] => Some(u8::from(m.quickbar_locked).to_string()),
            ["Stats", "QuickSlots", n] => {
                let s = self.slots.get(n.parse::<usize>().ok()?).filter(|_| selected);
                Some(s.map_or(0, |s| s.ability).to_string())
            }
            ["Stats", "QuickSlots", n, tail @ ..] if selected => {
                let s = self.slots.get(n.parse::<usize>().ok()?)?;
                self.slot(s, tail)
            }
            _ => None,
        }
    }

    /// What a quickbar slot's ability answers, below `...QuickSlots.<n>`.
    fn slot(&self, s: &Slot, rest: &[&str]) -> Option<String> {
        let column = |name: &str| s.columns.get(name).copied().map(number);
        match rest {
            ["AbilityTemplate", "ID"] => Some(s.ability.to_string()),
            ["AbilityTemplate", "Name"] => Some(s.name.clone()),
            ["AbilityTemplate", "AbilityType"] => column("AbilityType"),
            ["AbilityTemplate", "UseType"] => column("UseType"),
            ["AbilityTemplate", "NameStrRef"] => column("NameStrRef"),
            ["AbilityTemplate", "DescStrRef"] => column("DescStrRef"),
            ["AbilityTemplate", "TooltipStrRef"] => column("TooltipStrRef"),
            ["AbilityTemplate", "Cost"] => column("Cost"),
            ["AbilityTemplate", "CostUpkeep"] => column("CostUpkeep"),
            ["AbilityTemplate", "Cooldown"] => column("Cooldown"),
            ["IsWarning"] | ["PendingActivation"] => Some("0".into()),
            ["Status"] => Some(s.status.to_string()),
            ["Error"] => Some((s.error as u32).to_string()),
            ["IsError"] => Some(u8::from(s.unusable).to_string()),
            ["CooldownPercentage"] => Some(number(s.cooling)),
            ["ItemIcon"] => Some(s.icon.clone()),
            ["SourceItem"] => Some(s.source.as_ref().map_or(-1, |i| i64::from(i.id)).to_string()),
            ["SourceItem", field @ ..] => s.source.as_ref()?.field(field),
            ["SourceItemTag"] => Some(s.source.as_ref().map(|i| i.tag.clone()).unwrap_or_default()),
            ["SourceItemName"] => Some(s.source.as_ref().map(|i| i.name.clone()).unwrap_or_default()),
            ["RefTemplate"] => Some(s.ref_template.clone()),
            _ => None,
        }
    }
}

impl Tree {
    /// The level-up's list by its token name (`SkillChains` 3, `SpellChains` 2, `TalentChains` 1), a member of it.
    pub fn chain(&self, list: &str, n: usize) -> Option<&ChainView> {
        let kind = match list {
            "TalentChains" => 1,
            "SpellChains" => 2,
            _ => 3,
        };
        self.chains.get(&kind)?.get(n)
    }

    /// A path's value as an observer is told it: a creature's node (`GUI.SelectedChar`, `SelectedChar`) is notified when
    /// anything under it changes (the engine's data tree tells a parent of its children), so its text here is the creature's
    /// id and a digest of what the screens read of it (the attributes' totals, bases and modifiers, what it wears, its
    /// abilities, its name; not the bars, which change as it regenerates). `get` still answers its id alone, as the
    /// movies read it.
    pub fn observed(&self, path: &str) -> Option<String> {
        if matches!(path, "GUI.SelectedChar" | "SelectedChar") {
            use std::hash::{Hash, Hasher};
            let m = self.members.get(self.selected).or(self.outsider.as_ref())?;
            let mut h = std::collections::hash_map::DefaultHasher::new();
            m.name.hash(&mut h);
            let mut props: Vec<_> = m.attributes.iter().collect();
            props.sort_by_key(|(p, _)| **p);
            for (p, (_, total)) in props {
                p.hash(&mut h);
                total.to_bits().hash(&mut h);
                if let Some((base, modifier)) = m.bases.get(p) {
                    base.to_bits().hash(&mut h);
                    modifier.to_bits().hash(&mut h);
                }
            }
            let mut worn: Vec<_> = m.equipment.iter().map(|(s, i)| (*s, i.id)).collect();
            worn.sort_unstable();
            worn.hash(&mut h);
            m.abilities.len().hash(&mut h);
            m.weapon_set.hash(&mut h);
            m.auto_level.hash(&mut h);
            return Some(format!("{}#{:x}", m.id, h.finish()));
        }
        // A list member of the creation's and the level-up's pages (`CharGenCreature.Stats.SkillChains.<n>`, the token each
        // BookAbilityIcon observes, which then reads its `.DisplayState` and the points left again): told when the list is
        // made again, as the pages ask after each pick (AbilityScene.SendSelectionMessage's FindAbilityChains 0x00719A90). INFERRED:
        // that the list `AbilityChains::Find` 0x0062E9C0 empties and walks again (it ends with the list's own notice, slot
        // 0x24, at 0x0062EA45) tells every member's observer, as the engine's tree tells a parent of its children; `get`
        // answers nothing for the member itself.
        if let Some(tail) = path.strip_prefix("CharGenCreature.Stats.")
            && let [list @ ("SkillChains" | "SpellChains" | "TalentChains"), n] =
                tail.split('.').collect::<Vec<_>>().as_slice()
        {
            let c = self.chain(list, n.parse().ok()?)?;
            return Some(format!("{}#{}#{}", c.entry.id, c.entry.state, self.chains_made));
        }
        self.get(path)
    }

    /// An item the interface has been given, by its id: the backpack's, the container's, or a member's worn.
    pub fn item(&self, id: u32) -> Option<&ItemView> {
        self.backpack_items
            .iter()
            .chain(self.container.iter().flat_map(|c| c.items.iter()))
            .chain(self.store.iter().flat_map(|s| s.items.iter()))
            .chain(self.members.iter().flat_map(|m| m.equipment.values()))
            .find(|i| i.id == id)
    }
}

#[cfg(test)]
mod tests {
    /// Fixture: the title of a credits entry.
    const FIXTURE_CREDIT_TITLE: &str = "An add-in";

    /// The start menu shows `Client.VersionString` as it is: the exe's build number 13263 (0x33CF, 0x004DF4E0) formatted
    /// with "v%d" (0x00B00968) by `CClientExoApp::Initialize` (0x005DB7F0).
    #[test]
    fn the_version_string_is_the_build_number_after_a_v() {
        assert_eq!(Tree::default().get("Client.VersionString").as_deref(), Some("v13263"));
    }

    /// `Money::Money` (0x007CA240) files its four attributes by name, "Gold", "Silver", "Copper" and "Total" (the strings
    /// at 0xB23058, 0xB23048, 0xB23038 and 0xB0F8C4, slots 0xC and 0x14): the data path `Party.Money.<name>` reads each,
    /// the coins the split of the total; a new purse answers 0 for all four.
    #[test]
    fn money_0x007ca240_names_its_attributes_gold_silver_copper_and_total() {
        let mut tree = Tree::default();
        for name in ["Gold", "Silver", "Copper", "Total"] {
            assert_eq!(tree.get(&format!("Party.Money.{name}")).as_deref(), Some("0"), "{name}");
        }
        tree.money = 10_203;
        let read: Vec<Option<String>> = ["Gold", "Silver", "Copper", "Total"]
            .iter()
            .map(|name| tree.get(&format!("Party.Money.{name}")))
            .collect();
        assert_eq!(
            read,
            [
                Some("1".into()),
                Some("2".into()),
                Some("3".into()),
                Some("10203".into())
            ]
        );
    }

    /// `CCParty::CCParty` 0x0063A3C0 builds a new party's alert container empty (`Notifications::Notifications` 0x00629520 at
    /// 0x0063A81E): the old party's alerts, uber alerts and level-up marks are not the new one's. The same party keeps them.
    #[test]
    fn ccparty_0x0063a3c0_a_new_partys_alerts_are_empty() {
        use super::super::panels::approval::AlertView;
        let mut tree = Tree::default();
        tree.set_party(5);
        tree.alerts.list.push(AlertView::default());
        tree.alerts.uber.push_back(AlertView::default());
        tree.alerts.level_up.push(9);
        tree.set_party(5);
        assert_eq!(tree.alerts.list.len(), 1, "the same party keeps its alerts");
        tree.set_party(6);
        assert!(tree.alerts.list.is_empty());
        assert!(tree.alerts.uber.is_empty());
        assert!(tree.alerts.level_up.is_empty());
    }

    /// `CCParty::OnSelectionChanged` 0x00637220 ends with `SetSelectedChar(GetControlledCreatureId())` (0x00637432-0x0063743A)
    /// on every change: a follower the arrows picked is dropped for the controlled creature, even where control did not move.
    #[test]
    fn on_selection_changed_0x00637220_makes_the_controlled_creature_the_screens_again() {
        let mut tree = Tree::default();
        tree.on_selection_changed(1);
        tree.set_selected_char(Some(2));
        assert_eq!(tree.selected_char, Some(2));
        tree.on_selection_changed(1);
        assert_eq!(tree.selected_char, None, "the same controlled creature: still reset");
        assert_eq!(tree.last_controlled, 1);
        tree.set_selected_char(Some(2));
        tree.on_selection_changed(3);
        assert_eq!(tree.selected_char, None);
        assert_eq!(tree.last_controlled, 3);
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

    /// `SelectDefaultCharacter` (0x0060C890), from the explore mode's enter (0x0070E959): with no follower asked for (+0x1F4
    /// -1) the screens' creature goes back to the controlled one (`None`), a follower the arrows left selected dropped.
    #[test]
    fn select_default_character_0x0060c890_with_none_asked_for_selects_the_controlled_creature() {
        let mut tree = Tree::default();
        tree.on_selection_changed(1);
        tree.set_selected_char(Some(2));
        tree.select_default_character(None);
        assert_eq!(tree.selected_char, None);
    }

    /// 0x0060C89F-0x0060C8A4: a follower asked for is selected and the request taken (+0x1F4 := -1), so the next call selects
    /// the controlled creature; the follower wins over a summon's redirect (the return at 0x0060C8AF comes first).
    #[test]
    fn select_default_character_0x0060c890_selects_and_takes_the_follower_asked_for() {
        let mut tree = Tree {
            gui_follower: Some(4),
            ..Default::default()
        };
        tree.select_default_character(Some(9));
        assert_eq!(tree.selected_char, Some(4));
        assert_eq!(tree.gui_follower, None);
        tree.select_default_character(None);
        assert_eq!(tree.selected_char, None);
    }

    /// Every `SetSelectedChar` (0x0060C830) is asked of the frame's quickbar pass with the creature it was called with, in
    /// order, a repeat too: the selected one, the controlled one for `None` (`GetControlledCreatureId`, as
    /// `SelectDefaultCharacter` 0x0060C890 passes it), and the controlled one `OnSelectionChanged` passes (0x0063743A).
    #[test]
    fn set_selected_char_0x0060c830_asks_each_call_of_the_quickbar_pass() {
        let mut tree = Tree::default();
        tree.on_selection_changed(1);
        tree.set_selected_char(Some(2));
        tree.set_selected_char(Some(2));
        tree.select_default_character(None);
        tree.on_selection_changed(3);
        assert_eq!(tree.selected_asks, [1, 2, 2, 1, 3]);
    }

    /// With no follower asked for, the summon's redirect (0x0060C910) is the screens' creature.
    #[test]
    fn select_default_character_0x0060c890_selects_the_redirect_with_no_follower() {
        let mut tree = Tree::default();
        tree.select_default_character(Some(9));
        assert_eq!(tree.selected_char, Some(9));
    }

    /// `HandleMessage_DialogBoxClosedMessage` (0x0060FB50): the box's +0x1FA is cleared on every close (0x0060FB96), so the
    /// one-box gate lets the next one be shown, and `OnGameModeChanged` no longer sees a box up.
    #[test]
    fn handle_message_dialog_box_closed_message_0x0060fb50_clears_the_box_up() {
        let mut t = Tree {
            popup: true,
            ..Default::default()
        };
        t.handle_message_dialog_box_closed_message();
        assert!(!t.popup);
        let mut ui = crate::gui::Interface {
            popup_up: true,
            ..Default::default()
        };
        t.report_screens(&mut ui);
        assert!(!ui.popup_up);
    }

    /// 0x0060FB6A: PopupLayer (0x1E), which a pending box switched to the GUI mode for, is taken off the full-screen stack.
    #[test]
    fn handle_message_dialog_box_closed_message_0x0060fb50_takes_the_popup_layer_off_the_stack() {
        let mut t = Tree {
            popup: true,
            popup_gui: true,
            ..Default::default()
        };
        t.handle_message_dialog_box_closed_message();
        assert!(!t.popup_gui);
    }

    /// 0x0060FB71-0x0060FB90: with the layer the stack's one id, the close leaves it empty and the GUI mode is finished:
    /// nothing is left to hold the mode (no layer, no screen).
    #[test]
    fn handle_message_dialog_box_closed_message_0x0060fb50_with_the_stack_left_empty_ends_the_gui_mode() {
        let mut t = Tree {
            popup: true,
            popup_gui: true,
            ..Default::default()
        };
        t.handle_message_dialog_box_closed_message();
        assert!(!t.popup_gui && !t.any_screen());
    }

    /// 0x0060FB78 (`JZ`): a box shown over a screen in the GUI mode pushed no layer; the screen stays up, and with it the mode.
    #[test]
    fn handle_message_dialog_box_closed_message_0x0060fb50_keeps_the_screens_under_the_box() {
        let mut t = Tree::default();
        t.show_screen(Screen::Inventory);
        t.popup = true;
        t.handle_message_dialog_box_closed_message();
        assert!(!t.popup);
        assert!(t.any_screen());
        assert_eq!(t.top(), Screen::Inventory);
    }

    /// The start menu counts `GameModePregame.CreditEntryNames` (GetNumMembers) and reads each entry's title (the list at
    /// +0x9C, 0x0064D6ED); an index past the list reads nothing.
    #[test]
    fn the_credit_entry_names_are_the_entries_titles() {
        let mut tree = Tree::default();
        assert_eq!(tree.count("GameModePregame.CreditEntryNames"), 0);
        tree.credit_entries = vec![crate::gui::mode_effects::CreditEntry {
            title: FIXTURE_CREDIT_TITLE.into(),
            file_name: String::new(),
        }];
        assert_eq!(tree.count("GameModePregame.CreditEntryNames"), 1);
        assert_eq!(
            tree.get("GameModePregame.CreditEntryNames.0").as_deref(),
            Some(FIXTURE_CREDIT_TITLE)
        );
        assert_eq!(tree.get("GameModePregame.CreditEntryNames.1"), None);
    }

    /// The journal's conversation history page (ConversationEntry.as) counts `Journal.Conversations` and each record's
    /// `ConversationLines` (GetNumMembers) and reads each line's `Speaker`, `Line` and `Player`: the records the journal keeps,
    /// newest first (`Journal::BeginConversationRecord` 0x006F4A40), each line's two string ids as the unsigned ints they are
    /// and the player's flag as a bool (`ConversationLine::ConversationLine` 0x006ECFE0). A record or line past the list reads
    /// nothing.
    #[test]
    fn the_journals_conversation_history_is_what_the_journal_keeps() {
        let mut journal = crate::world::plots::journal::Journal::default();
        journal.begin_conversation();
        journal.add_conversation_line(100_912, 12_194);
        journal.begin_conversation();
        journal.add_conversation_line(100_913, 12_200);
        journal.add_player_line(12_233);
        let mut tree = Tree::default();
        assert_eq!(tree.count("Journal.Conversations"), 0);
        tree.journal.conversations = journal.conversations;
        assert_eq!(tree.count("Journal.Conversations"), 2);
        assert_eq!(tree.count("Journal.Conversations.0.ConversationLines"), 2);
        assert_eq!(tree.count("Journal.Conversations.1.ConversationLines"), 1);
        assert_eq!(tree.count("Journal.Conversations.2.ConversationLines"), 0);
        let line = |n: usize, m: usize, field: &str| {
            tree.get(&format!("Journal.Conversations.{n}.ConversationLines.{m}.{field}"))
        };
        // The newest conversation first: its NPC line, then the reply taken.
        assert_eq!(line(0, 0, "Speaker").as_deref(), Some("100913"));
        assert_eq!(line(0, 0, "Line").as_deref(), Some("12200"));
        assert_eq!(line(0, 0, "Player").as_deref(), Some("0"));
        assert_eq!(line(0, 1, "Speaker").as_deref(), Some("0"));
        assert_eq!(line(0, 1, "Line").as_deref(), Some("12233"));
        assert_eq!(line(0, 1, "Player").as_deref(), Some("1"));
        assert_eq!(line(1, 0, "Line").as_deref(), Some("12194"));
        assert_eq!(line(1, 1, "Line"), None);
        assert_eq!(line(2, 0, "Line"), None);
        assert_eq!(line(0, 0, "NoSuchMember"), None);
    }

    /// The list's notice changes when a line is added, so the page rebuilds with it.
    #[test]
    fn the_conversation_historys_notice_changes_with_a_line() {
        let mut tree = Tree::default();
        tree.journal.conversations = vec![vec![[1, 2, 0]]];
        let before = tree.get("Journal.Conversations");
        tree.journal.conversations[0].push([0, 3, 1]);
        assert_ne!(tree.get("Journal.Conversations"), before);
    }

    /// The manager's `Scaleform` token object has `Platform` (L"PC", 0x00517BB3) and no `IsMac`: `GuiExternal::GetValue`
    /// (0x0051EC60) finds nothing and answers null, not a string the options movie (SWF 8) would read as true and hide its
    /// Full Screen box by (#497).
    #[test]
    fn get_value_0x0051ec60_scaleform_is_mac_is_null() {
        let tree = Tree::default();
        assert_eq!(tree.get("Scaleform.IsMac"), None);
        assert_eq!(tree.get("Scaleform.Platform").as_deref(), Some("PC"));
    }

    /// `GUIBookback::SetShowBlack` (0x00716A00) sets the attribute the movie reads: `GUIBookback.ShowBlack` reads 1 after true
    /// and 0 after false, and ShowContents is not moved by it.
    #[test]
    fn set_show_black_0x00716a00_is_what_the_movie_reads() {
        let mut tree = Tree::default();
        assert_eq!(tree.get("GUIBookback.ShowBlack").as_deref(), Some("0"));
        tree.bookback.show_black = true;
        assert_eq!(tree.get("GUIBookback.ShowBlack").as_deref(), Some("1"));
        assert_eq!(tree.get("GUIBookback.ShowContents").as_deref(), Some("0"));
        tree.bookback.show_black = false;
        assert_eq!(tree.get("GUIBookback.ShowBlack").as_deref(), Some("0"));
    }

    /// `GUIBookback::GUIBookback` (0x007178B0) registers itself as the token "GUIBookback" (0x007179C8) and names its two
    /// attributes "ShowContents" (+0xC0, 0x00717A3F) and "ShowBlack" (+0xD0, 0x00717A9E): each name reads its own value,
    /// 0 or 1, and a name it did not give reads nothing.
    #[test]
    fn gui_bookback_0x007178b0_names_show_contents_and_show_black() {
        let mut tree = Tree::default();
        assert_eq!(tree.get("GUIBookback.ShowContents").as_deref(), Some("0"));
        assert_eq!(tree.get("GUIBookback.ShowBlack").as_deref(), Some("0"));
        tree.bookback.show_contents = true;
        assert_eq!(tree.get("GUIBookback.ShowContents").as_deref(), Some("1"));
        assert_eq!(tree.get("GUIBookback.ShowBlack").as_deref(), Some("0"));
        tree.bookback.show_contents = false;
        tree.bookback.show_black = true;
        assert_eq!(tree.get("GUIBookback.ShowContents").as_deref(), Some("0"));
        assert_eq!(tree.get("GUIBookback.ShowBlack").as_deref(), Some("1"));
        assert_eq!(tree.get("GUIBookback.Filename"), None);
        assert_eq!(tree.get("GUIBookback.BookBack"), None);
    }

    /// `GUIBookback::SetShowContents` (0x00716A20) sets the attribute the movie reads: `GUIBookback.ShowContents` reads 1
    /// after true and 0 after false, and ShowBlack is not moved by it.
    #[test]
    fn set_show_contents_0x00716a20_is_what_the_movie_reads() {
        let mut tree = Tree::default();
        assert_eq!(tree.get("GUIBookback.ShowContents").as_deref(), Some("0"));
        tree.bookback.show_contents = true;
        assert_eq!(tree.get("GUIBookback.ShowContents").as_deref(), Some("1"));
        assert_eq!(tree.get("GUIBookback.ShowBlack").as_deref(), Some("0"));
        tree.bookback.show_contents = false;
        assert_eq!(tree.get("GUIBookback.ShowContents").as_deref(), Some("0"));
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

    /// `GUIJournal`'s constructor (0x007083F0) registers the object as "GUIJournal" (0xB15DB8, `SetObject` 0x005C6650): its
    /// members are read under that name, the new scene's as it made them.
    #[test]
    fn gui_journal_0x007083f0_is_reached_as_gui_journal() {
        let mut tree = Tree::default();
        assert_eq!(tree.get("GUIJournal.NotificationQuest").as_deref(), Some(""));
        assert_eq!(tree.get("GUIJournal.LastSelectedCodexGroup").as_deref(), Some("0"));
        assert_eq!(tree.get("GUIJournal.NotificationOpenPRCTab").as_deref(), Some("0"));
        tree.journal_scene.go_to_codex("c".into());
        assert_eq!(tree.get("GUIJournal.NotificationCodex").as_deref(), Some("c"));
    }

    use super::*;
    use crate::gui::panels::item_list::{ItemFilter, refresh};

    /// The backpack list `Refresh` (0x007FB570) makes of `items`, each entry built by `Entry::Entry` (0x007F8800).
    /// Only GUIInventory's backpack view has a creature (`SetCreatureId` 0x007FBBF0 from 0x007319E0), so only its entries
    /// hold an instance (`Refresh` 0x007FB9CB); the store's and the plot items' views have none (0x007FBA35).
    #[test]
    fn only_the_inventorys_backpack_view_shows_the_entrys_instance() {
        let mut tree = backpack(vec![stacked(5, 0)]);
        tree.backpack_instances = vec![Some(Slot {
            ability: 7,
            status: 1,
            ..Slot::default()
        })];
        assert_eq!(
            tree.get("GUIInventory.PartyBackpackView.0.AbilityInstance").as_deref(),
            Some("7")
        );
        assert_eq!(
            tree.get("GUIInventory.PartyBackpackView.0.AbilityInstance.Status")
                .as_deref(),
            Some("1")
        );
        assert_eq!(
            tree.get("GUIInventory.PartyPlotItemsView.0.AbilityInstance").as_deref(),
            Some("0")
        );
        assert_eq!(
            tree.get("GUIInventory.PartyPlotItemsView.0.AbilityInstance.Status"),
            None
        );
        assert_eq!(
            tree.get("GUIStore.PartyBackpackView.0.AbilityInstance").as_deref(),
            Some("0")
        );
    }

    fn backpack(items: Vec<ItemView>) -> Tree {
        Tree {
            backpack_items: refresh(items, ItemFilter::All, &[], 2, false),
            ..Tree::default()
        }
    }

    fn stacked(id: u32, group: i32) -> ItemView {
        ItemView {
            id,
            stacking_group: group,
            ..Default::default()
        }
    }

    /// `Entry::Entry` (0x007F8800) builds its `Item` member (+0x58, 0x0060C110) from the item it is given and
    /// registers it under "Item" (0x007F88C2): the entry's `Item` path reads that item.
    #[test]
    fn an_entrys_item_is_the_item_it_was_built_for() {
        let tree = backpack(vec![stacked(11, 0)]);
        assert_eq!(
            tree.get("GUIInventory.PartyBackpackView.0.Item.ID").as_deref(),
            Some("11")
        );
        assert_eq!(tree.get("GUIStore.PartyBackpackView.0.Item.ID").as_deref(), Some("11"));
    }

    /// A store whose list is what `Refresh` (0x007FB570) makes of `items`.
    fn store(items: Vec<ItemView>) -> Tree {
        Tree {
            store: Some(StoreView {
                items: refresh(items, ItemFilter::All, &[], 2, false),
                ..StoreView::default()
            }),
            ..Tree::default()
        }
    }

    /// `FilteredGroupedItemView::GetEntry` (0x007F85C0): an index below the count gives the entry at that index of the
    /// list as built and sorted (base +0x64 + index * 0x88, 0x007F85E9): every index reads its own entry's item and size.
    #[test]
    fn get_entry_0x007f85c0_an_index_below_the_count_gives_that_entry() {
        let tree = store(vec![stacked(11, 0), stacked(12, 3), stacked(13, 3), stacked(14, 0)]);
        let built = &tree.store.as_ref().unwrap().items;
        assert_eq!(built.len(), 3);
        for (n, entry) in built.iter().enumerate() {
            assert_eq!(
                tree.get(&format!("GUIStore.StoreView.{n}.Item.ID")),
                Some(entry.id.to_string())
            );
            assert_eq!(
                tree.get(&format!("GUIStore.StoreView.{n}.GroupSize")),
                Some(entry.group_size.to_string())
            );
        }
        let sizes: Vec<_> = (0..3)
            .map(|n| tree.get(&format!("GUIStore.StoreView.{n}.GroupSize")).unwrap())
            .collect();
        assert!(sizes.contains(&"2".to_string()));
    }

    /// `GetEntry` (0x007F85C0) compares the index unsigned to the count (JNC at 0x007F85E7), and `FindMember`
    /// (0x00729AC0) answers the null attribute for an index at or past `GetEntryCount` before asking: no entry there.
    #[test]
    fn get_entry_0x007f85c0_an_index_at_or_past_the_count_gives_none() {
        let tree = store(vec![stacked(11, 0), stacked(12, 0)]);
        assert!(tree.get("GUIStore.StoreView.1.Item.ID").is_some());
        assert_eq!(tree.get("GUIStore.StoreView.2.Item.ID"), None);
        assert_eq!(tree.get("GUIStore.StoreView.2.GroupSize"), None);
        assert_eq!(tree.get("GUIStore.StoreView.7.Item.ID"), None);
        assert_eq!(tree.get("GUIStore.StoreView.-1.Item.ID"), None);
    }

    /// `GetEntry` (0x007F85C0): a list with no entries (no buffer, JZ at 0x007F85C9) gives no entry for any index.
    #[test]
    fn get_entry_0x007f85c0_an_empty_list_gives_none() {
        let tree = store(Vec::new());
        assert_eq!(tree.count("GUIStore.StoreView"), 0);
        assert_eq!(tree.get("GUIStore.StoreView.0.Item.ID"), None);
        assert_eq!(tree.get("GUIStore.StoreView.0.GroupSize"), None);
        assert_eq!(Tree::default().get("GUIStore.StoreView.0.Item.ID"), None);
    }

    /// `FilteredGroupedItemView::GetEntryCount` (0x007F89C0): the count is the number of entries built, (end - begin)
    /// / 0x88, so items folded into one group count once.
    #[test]
    fn get_entry_count_0x007f89c0_counts_entries_not_items() {
        let tree = store(vec![stacked(11, 0), stacked(12, 3), stacked(13, 3), stacked(14, 0)]);
        assert_eq!(tree.count("GUIStore.StoreView"), 3);
        assert!(tree.get("GUIStore.StoreView.2.Item.ID").is_some());
        assert_eq!(tree.get("GUIStore.StoreView.3.Item.ID"), None);
        let tree = store(vec![stacked(11, 0), stacked(12, 0)]);
        assert_eq!(tree.count("GUIStore.StoreView"), 2);
        let tree = backpack(vec![stacked(1, 7), stacked(2, 7), stacked(3, 7), stacked(4, 0)]);
        assert_eq!(tree.count("GUIInventory.PartyBackpackView"), 2);
        assert_eq!(tree.count("GUIStore.PartyBackpackView"), 2);
    }

    /// `GetEntryCount` (0x007F89C0): a list with no buffer (begin null, JNZ at 0x007F89C5 not taken) counts 0.
    #[test]
    fn get_entry_count_0x007f89c0_a_list_without_a_buffer_counts_zero() {
        assert_eq!(Tree::default().count("GUIStore.StoreView"), 0);
        assert_eq!(store(Vec::new()).count("GUIStore.StoreView"), 0);
        assert_eq!(backpack(Vec::new()).count("GUIInventory.PartyBackpackView"), 0);
    }

    /// `Entry::Entry` (0x007F8800) builds its `GroupSize` member (+0x68, 0x00403510) from the count `Refresh` passes:
    /// one for an item alone, one more for each item folded into its group.
    #[test]
    fn an_entrys_group_size_is_the_count_it_was_built_with() {
        let tree = backpack(vec![stacked(1, 7), stacked(2, 7), stacked(3, 7), stacked(4, 0)]);
        let sizes: Vec<_> = (0..tree.backpack_items.len())
            .map(|n| {
                let id = tree
                    .get(&format!("GUIInventory.PartyBackpackView.{n}.Item.ID"))
                    .unwrap();
                let size = tree
                    .get(&format!("GUIInventory.PartyBackpackView.{n}.GroupSize"))
                    .unwrap();
                (id, size)
            })
            .collect();
        assert_eq!(sizes.len(), 2);
        assert!(sizes.contains(&("4".into(), "1".into())));
        assert!(sizes.contains(&("3".into(), "3".into())));
        assert_eq!(
            tree.get("GUIStore.PartyBackpackView.0.GroupSize"),
            tree.get("GUIInventory.PartyBackpackView.0.GroupSize")
        );
    }

    /// `Entry::Entry` (0x007F8800) builds its `AbilityInstance` member (+0x78, 0x00498650) from the 0 stored at
    /// 0x007F8879: a null pointer, read as 0, which `Refresh` leaves null where it finds no instance.
    #[test]
    fn an_entrys_ability_instance_is_null_until_one_is_found() {
        let tree = backpack(vec![stacked(5, 0), stacked(6, 9)]);
        for n in 0..2 {
            assert_eq!(
                tree.get(&format!("GUIInventory.PartyBackpackView.{n}.AbilityInstance"))
                    .as_deref(),
                Some("0")
            );
            assert_eq!(
                tree.get(&format!("GUIStore.PartyBackpackView.{n}.AbilityInstance"))
                    .as_deref(),
                Some("0")
            );
        }
    }

    /// `Entry::Entry` (0x007F8800) registers exactly three members, Item, GroupSize and AbilityInstance (0x007F88AF,
    /// 0x007F890D, 0x007F8969): any other name below an entry, or an entry past the list, finds nothing.
    #[test]
    fn an_entry_has_only_its_three_members() {
        let tree = backpack(vec![stacked(5, 0)]);
        assert_eq!(tree.get("GUIInventory.PartyBackpackView.0.Count"), None);
        assert_eq!(tree.get("GUIStore.PartyBackpackView.0.StackSize"), None);
        assert_eq!(tree.get("GUIInventory.PartyBackpackView.1.GroupSize"), None);
        assert_eq!(tree.get("GUIInventory.PartyBackpackView.1.AbilityInstance"), None);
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

    /// `GUIInventory::OnShow` (0x00731280): ContainerHasPlotItems is the byte the show set, kept while the panel is up
    /// even after its items change; with no container up it is the 0 written at 0x00731423.
    #[test]
    fn gui_inventory_on_show_0x00731280_container_has_plot_items_is_the_shows_byte() {
        let shown = |has_plot_items, plot| Tree {
            front_end: 2,
            container: Some(ContainerView {
                items: vec![crate::gui::views::ItemView {
                    plot,
                    ..Default::default()
                }],
                has_plot_items,
                ..Default::default()
            }),
            ..Default::default()
        };
        assert_eq!(
            shown(true, false).get("GUIInventory.ContainerHasPlotItems").as_deref(),
            Some("1")
        );
        assert_eq!(
            shown(false, true).get("GUIInventory.ContainerHasPlotItems").as_deref(),
            Some("0")
        );
        assert_eq!(
            Tree::default().get("GUIInventory.ContainerHasPlotItems").as_deref(),
            Some("0")
        );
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

    /// 0x006117B0: with no full-screen GUI up, or more than one (a screen pushed over another), nothing cycles
    /// (0x006117BB, 0x006117CF).
    #[test]
    fn cycle_full_screen_gui_left_0x006117b0_needs_exactly_one_screen_up() {
        let mut t = Tree::default();
        t.hide_all();
        assert_eq!(t.cycle_full_screen_gui(false), None);
        t.show_screen(Screen::Journal);
        t.pushed.push(Screen::Inventory);
        assert_eq!(t.cycle_full_screen_gui(false), None);
        t.pushed.clear();
        assert_eq!(t.cycle_full_screen_gui(false), Some(Screen::Inventory));
    }

    /// 0x006117B0: a full-screen GUI not in the ring does not cycle (VectorIndexOf -1, 0x0061180E).
    #[test]
    fn cycle_full_screen_gui_left_0x006117b0_leaves_a_screen_not_in_the_ring() {
        let mut t = Tree::default();
        for screen in [Screen::Skills, Screen::SpellsTalents] {
            assert!(!CYCLE.contains(&screen));
            t.show_screen(screen);
            assert_eq!(t.cycle_full_screen_gui(false), None, "{screen:?}");
        }
    }

    /// 0x006117B0 shows the screen by ShowOnlyFullScreen (0x00611740): every full screen popped, then it shown, so it is
    /// the one screen up, and a second Shift+Tab steps on from it.
    #[test]
    fn cycle_full_screen_gui_left_0x006117b0_shows_the_screen_alone() {
        let mut t = Tree::default();
        t.show_screen(Screen::Inventory);
        let next = t.cycle_full_screen_gui(false).unwrap();
        t.show_screen(next);
        assert_eq!(t.screen, Screen::CharacterRecord);
        assert!(t.pushed.is_empty());
        assert_eq!(t.top(), Screen::CharacterRecord);
        assert_eq!(t.cycle_full_screen_gui(false), Some(Screen::MainMenu));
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

    /// 0x00611890: with no full-screen GUI up, or more than one (a screen pushed over another), nothing cycles
    /// (0x0061189B, 0x006118AF).
    #[test]
    fn cycle_full_screen_gui_right_0x00611890_needs_exactly_one_screen_up() {
        let mut t = Tree::default();
        t.hide_all();
        assert_eq!(t.cycle_full_screen_gui(true), None);
        t.show_screen(Screen::MainMenu);
        t.pushed.push(Screen::Options);
        assert_eq!(t.cycle_full_screen_gui(true), None);
        t.pushed.clear();
        assert_eq!(t.cycle_full_screen_gui(true), Some(Screen::CharacterRecord));
    }

    /// 0x00611890: a full-screen GUI not in the ring does not cycle (VectorIndexOf -1, 0x006118EE).
    #[test]
    fn cycle_full_screen_gui_right_0x00611890_leaves_a_screen_not_in_the_ring() {
        let mut t = Tree::default();
        for screen in [Screen::Skills, Screen::SpellsTalents] {
            assert!(!CYCLE.contains(&screen));
            t.show_screen(screen);
            assert_eq!(t.cycle_full_screen_gui(true), None, "{screen:?}");
        }
    }

    /// 0x00611890 shows the screen by ShowOnlyFullScreen (0x00611740): every full screen popped, then it shown, so it is
    /// the one screen up, and a second Tab steps on from it.
    #[test]
    fn cycle_full_screen_gui_right_0x00611890_shows_the_screen_alone() {
        let mut t = Tree::default();
        t.show_screen(Screen::Inventory);
        let next = t.cycle_full_screen_gui(true).unwrap();
        t.show_screen(next);
        assert_eq!(t.screen, Screen::Journal);
        assert!(t.pushed.is_empty());
        assert_eq!(t.top(), Screen::Journal);
        assert_eq!(t.cycle_full_screen_gui(true), Some(Screen::Map));
    }

    /// `GUIMain::GUIMain` (0x00733320) makes its one attribute, MinimapDistance, from the float s_defaultMinimapDistance
    /// (0x00B1A72C, 36.0, 0x007333D4) and files it under that name (0x00733480): read before any write, it is 36; no other
    /// name under GUIMain is made.
    #[test]
    fn gui_main_0x00733320_minimap_distance_starts_at_its_default() {
        let t = Tree::default();
        assert_eq!(t.get("GUIMain.MinimapDistance").as_deref(), Some("36"));
        assert_eq!(t.get("GUIMain.minimapdistance"), None);
        assert_eq!(t.get("GUIMain.MinimapZoom"), None);
    }

    /// 0x00733320's attribute keeps its own value (an `Attribute<float, …, InternalStorage>`, 0x005DDB90): a write to it
    /// is what is read after.
    #[test]
    fn gui_main_0x00733320_minimap_distance_reads_back_a_write() {
        let mut t = Tree::default();
        t.written.insert("GUIMain.MinimapDistance".into(), "50".into());
        assert_eq!(t.get("GUIMain.MinimapDistance").as_deref(), Some("50"));
    }

    /// `GUISystem::GUISystem` 0x00524240 files `TestString` in the GUI node (0x005244B1-0x00524500), made from "Default"
    /// (0x00AE75C0, 0x005242CB); a write to it is what is read after.
    #[test]
    fn gui_system_0x00524240_test_string_is_default() {
        let mut t = tree();
        assert_eq!(t.get("GUI.TestString").as_deref(), Some("Default"));
        t.written.insert("GUI.TestString".into(), "Other".into());
        assert_eq!(t.get("GUI.TestString").as_deref(), Some("Other"));
    }

    /// `GUISystem::GUISystem` 0x00524240 files `TestInt` (+0xAC) and `TestInt2` (+0xBC), both made from 0 (0x00524316,
    /// 0x0052432A); a write to one is what is read after, the other as it was.
    #[test]
    fn gui_system_0x00524240_test_ints_are_zero() {
        let mut t = tree();
        assert_eq!(t.get("GUI.TestInt").as_deref(), Some("0"));
        assert_eq!(t.get("GUI.TestInt2").as_deref(), Some("0"));
        t.written.insert("GUI.TestInt".into(), "7".into());
        assert_eq!(t.get("GUI.TestInt").as_deref(), Some("7"));
        assert_eq!(t.get("GUI.TestInt2").as_deref(), Some("0"));
    }

    /// `GUISystem::GUISystem` 0x00524240 files `DebugDirtyTokenObservers` (+0x124), `DebugMoviesUnderMouse` (+0xE0) and
    /// `TestBool` (+0xCC), each made from a clear byte (0x005243A2, 0x00524358, 0x0052433E); a write to one is what is
    /// read after.
    #[test]
    fn gui_system_0x00524240_switches_are_clear() {
        let mut t = tree();
        for path in [
            "GUI.DebugDirtyTokenObservers",
            "GUI.DebugMoviesUnderMouse",
            "GUI.TestBool",
        ] {
            assert_eq!(t.get(path).as_deref(), Some("0"), "{path}");
        }
        t.written.insert("GUI.TestBool".into(), "1".into());
        assert_eq!(t.get("GUI.TestBool").as_deref(), Some("1"));
        assert_eq!(t.get("GUI.DebugMoviesUnderMouse").as_deref(), Some("0"));
    }

    /// A Tattoo slider (0x22) at the given value, as the creation page lists it.
    fn tattoo_slider(value: f32) -> crate::gui::panels::appearance::Slider {
        crate::gui::panels::appearance::Slider {
            id: 0x22,
            name: String::new(),
            group: 1,
            value,
            stored: value,
            min: 0.0,
            max: 4.0,
            integral: true,
        }
    }

    /// `GUIPaperdoll::RegisterTokens` (0x007BD030) files the paperdoll as the token `Paperdoll` (SetObject at 0x007BD099):
    /// the names it gives read under that root, and a name it did not give reads nothing.
    #[test]
    fn register_tokens_0x007bd030_files_the_paperdoll_as_paperdoll() {
        let mut t = Tree::default();
        t.paperdoll.camera_mode = 1;
        assert_eq!(t.get("Paperdoll.CameraMode").as_deref(), Some("1"));
        assert_eq!(t.get("Paperdoll.Rotation"), None);
        assert_eq!(t.get("GUIPaperdoll.CameraMode"), None);
    }

    /// `Paperdoll.CameraMode` is the paperdoll's +0x144 (0x007BD15B): the preset its camera is in, 0 the body until one is
    /// set, and what was last set after.
    #[test]
    fn register_tokens_0x007bd030_camera_mode_reads_the_preset() {
        let mut t = Tree::default();
        assert_eq!(t.get("Paperdoll.CameraMode").as_deref(), Some("0"));
        t.paperdoll.camera_mode = 1;
        assert_eq!(t.get("Paperdoll.CameraMode").as_deref(), Some("1"));
        t.paperdoll.camera_mode = 0;
        assert_eq!(t.get("Paperdoll.CameraMode").as_deref(), Some("0"));
    }

    /// `Paperdoll.PaperCreature` is the paper creature (+0x5C, 0x007BD0FC): its portrait and its portrait's tint read
    /// through it; no portrait made reads nothing.
    #[test]
    fn register_tokens_0x007bd030_paper_creature_reads_its_portrait() {
        let mut t = Tree::default();
        assert_eq!(t.get("Paperdoll.PaperCreature.Portrait"), None);
        t.paperdoll.portrait = Some("head".into());
        t.paperdoll.tint = 3;
        assert_eq!(t.get("Paperdoll.PaperCreature.Portrait").as_deref(), Some("head"));
        assert_eq!(
            t.get("Paperdoll.PaperCreature.PortraitProperties.PortraitTint")
                .as_deref(),
            Some("3")
        );
    }

    /// `Paperdoll.HasTattoo` is the paperdoll's +0x154 (0x007BD21F), which SetTattoo (0x008039B0) makes `value != 0`: the
    /// Tattoo slider's value as the movie last wrote it, else as listed.
    #[test]
    fn register_tokens_0x007bd030_has_tattoo_is_the_tattoo_value_not_zero() {
        let mut t = Tree::default();
        t.appearance.sliders = vec![tattoo_slider(0.0)];
        assert_eq!(t.get("Paperdoll.HasTattoo").as_deref(), Some("0"));
        t.appearance.sliders = vec![tattoo_slider(2.0)];
        assert_eq!(t.get("Paperdoll.HasTattoo").as_deref(), Some("1"));
        t.written
            .insert("GUICharGen.AppearanceSliders.0.Value".into(), "0".into());
        assert_eq!(t.get("Paperdoll.HasTattoo").as_deref(), Some("0"));
        t.written
            .insert("GUICharGen.AppearanceSliders.0.Value".into(), "1".into());
        assert_eq!(t.get("Paperdoll.HasTattoo").as_deref(), Some("1"));
    }

    fn tree() -> Tree {
        let mut m = Member {
            id: 4,
            name: "Hero".into(),
            tag: "player".into(),
            ..Member::default()
        };
        m.attributes.insert(7, (25.0, 90.0));
        Tree {
            members: vec![m],
            hero: 4,
            selection: vec![4],
            slots: vec![Slot {
                ability: 11106,
                icon: "ab_fire".into(),
                status: 1,
                ..Slot::default()
            }],
            ..Tree::default()
        }
    }

    #[test]
    fn equipment_is_locked_by_the_scripts_switch_and_not_by_combat() {
        let mut t = tree();
        t.members[0].in_combat = true;
        assert_eq!(t.get("Party.Members.0.CanChangeEquipment").as_deref(), Some("1"));
        assert_eq!(t.get("Party.Members.0.InCombat").as_deref(), Some("1"));
        t.members[0].equipment_locked = true;
        assert_eq!(t.get("Party.Members.0.CanChangeEquipment").as_deref(), Some("0"));
    }

    #[test]
    fn the_party_is_read_by_path() {
        let t = tree();
        assert_eq!(t.get("Party.Members.0.Attributes.7.Current").as_deref(), Some("25"));
        assert_eq!(t.get("Party.Members.0.Attributes.7.Total").as_deref(), Some("90"));
        assert_eq!(t.get("Party.Members.0").as_deref(), Some("4"));
        // A member that is not there answers nothing, so the interface hides it.
        assert_eq!(t.get("Party.Members.1"), None);
        assert_eq!(t.count("Party.Members"), 1);
    }

    #[test]
    fn creation_reads_the_heros_points() {
        // The pages skip themselves on points they cannot read (#224): AttributesScene reads `Attributes.34.Total`,
        // SkillsScene 35, SpellsTalentsScene 36, and every message names `CharGenCreature.ID`.
        let mut t = tree();
        t.front_end = 1;
        let mut hero = t.members[0].clone();
        hero.attributes.insert(34, (0.0, 5.0));
        hero.attributes.insert(1, (0.0, 15.0));
        hero.bases.insert(1, (15.0, 0.0));
        t.members.clear();
        t.chargen_creature = Some(hero);
        assert_eq!(t.get("CharGenCreature.ID").as_deref(), Some("4"));
        assert_eq!(t.get("CharGenCreature.Attributes.34.Total").as_deref(), Some("5"));
        assert_eq!(t.get("CharGenCreature.Attributes.35.Total").as_deref(), Some("0"));
        assert_eq!(t.get("CharGenCreature.Attributes.1.Modifier").as_deref(), Some("0"));
        assert_eq!(t.get("GUI.SelectedChar.Attributes.1.Total").as_deref(), Some("15"));
    }

    #[test]
    fn the_secondary_map_enables_the_toggle_and_names_its_type() {
        // No secondary: 0, which disables worldmap.gfx's toggle button; a secondary: no value of its own, and its Type.
        let mut t = tree();
        t.worldmap.kind = 2;
        assert_eq!(t.get("WorldMap.SecondaryMap").as_deref(), Some("0"));
        assert_eq!(t.get("WorldMap.SecondaryMap.Type"), None);
        t.worldmap.other = Some(1);
        assert_eq!(t.get("WorldMap.SecondaryMap"), None);
        assert_eq!(t.get("WorldMap.SecondaryMap.Type").as_deref(), Some("1"));
        assert_eq!(t.get("WorldMap.PrimaryMap.Type").as_deref(), Some("2"));
    }

    #[test]
    fn a_members_action_is_blank_not_missing() {
        // The portraits movie loads the icon it reads: a missing one was undefined, a black square (#182).
        let mut t = tree();
        assert_eq!(t.get("Party.Members.0.CurrentActionIcon").as_deref(), Some(""));
        assert_eq!(t.get("Party.Members.0.PendingAction").as_deref(), Some(""));
        t.members[0].action = ("Attacking".into(), "ic_attack".into());
        assert_eq!(t.get("Party.Members.0.CurrentAction").as_deref(), Some("Attacking"));
        assert_eq!(t.get("Party.Members.0.CurrentActionIcon").as_deref(), Some("ic_attack"));
    }

    #[test]
    fn the_options_are_read_by_the_movies_paths() {
        let mut t = tree();
        t.options.set("GameOptions.DifficultyLevel", "2");
        assert_eq!(t.get("ClientOptions.GameOptions.DifficultyLevel").as_deref(), Some("2"));
        // The resolution list is counted and read by index; the index says which is the current.
        let n = t.count("ClientOptions.ScreenResList");
        assert!(n > 2);
        assert!(t.get(&format!("ClientOptions.ScreenResList.{}", n - 1)).is_some());
        assert!(t.get("ClientOptions.ScreenResIndex").is_some());
    }

    /// The Controls tab's paths (`GroupedInputs`' attributes, registered by its constructor 0x00894140): `Description`,
    /// `RemappingPrimary` and `RemappingSecondary` as the remap left them (`EnableKeyRemappingMessage` 0x008947F0), and
    /// `RemappingError`; the ini's `Shift + ` form of a key reads as keymap.gda's does.
    #[test]
    fn the_controls_tab_reads_the_remap() {
        use crate::input::bindings::{RemapMessage, Remapping};
        use crate::input::tables::Action;
        let mut t = tree();
        t.key_descriptions
            .insert("ToggleJournal".to_owned(), "Toggle Journal".to_owned());
        assert_eq!(
            t.get("InputMappings.Mappings.ToggleJournal.Description").as_deref(),
            Some("Toggle Journal")
        );
        let primary = "InputMappings.Mappings.ToggleJournal.RemappingPrimary";
        let secondary = "InputMappings.Mappings.ToggleJournal.RemappingSecondary";
        assert_eq!(t.get(secondary).as_deref(), Some("0"));
        let mut remap = Remapping::default();
        remap.handle(RemapMessage::Enable {
            action: Action::ToggleJournal,
            slot: 1,
        });
        t.remapping = remap;
        assert_eq!(t.get(secondary).as_deref(), Some("1"));
        assert_eq!(t.get(primary).as_deref(), Some("0"));
        t.remapping_error = "Key remapped".to_owned();
        assert_eq!(t.get("InputMappings.RemappingError").as_deref(), Some("Key remapped"));
    }

    #[test]
    fn designer_tags_as_the_engine_does() {
        let mut t = tree();
        t.keys
            .insert("ToggleInventory".to_owned(), ["I".to_owned(), String::new()]);
        let rows = vec![
            ("<emp>".to_owned(), "<b>".to_owned()),
            ("</emp>".to_owned(), "</b>".to_owned()),
        ];
        assert_eq!(
            t.replace_designer_tags("a <emp>b</emp> <font size='14'>c</font>", &rows, |_| None),
            "a <b>b</b> <font size='14'>c</font>"
        );
        assert_eq!(
            t.replace_designer_tags("<InventoryKey/> and <Nope/> <", &rows, |_| None),
            "I and <Nope/> <"
        );
        t.keys.insert(
            "ZoomOut".to_owned(),
            ["Scroll backward".to_owned(), "Page Up".to_owned()],
        );
        assert_eq!(
            t.replace_designer_tags("Zoom out (<ZoomOutMouse/>) in combat", &rows, |_| None),
            "Zoom out (Scroll backward) in combat"
        );
        // GetKeyText (0x00894710): the primary, else the secondary, else talk string 399143.
        t.keys.insert("ToggleMap".to_owned(), [String::new(), "M".to_owned()]);
        t.keys
            .insert("ToggleJournal".to_owned(), [String::new(), String::new()]);
        let no_key = |id: u32| (id == 399_143).then(|| "No key mapped".to_owned());
        assert_eq!(t.replace_designer_tags("<AreaMapKey/>", &rows, no_key), "M");
        assert_eq!(t.replace_designer_tags("<JournalKey/>", &rows, no_key), "No key mapped");
        // The mouse's words from the talk table, swapped with the buttons (0x0051D620).
        let words = |id: u32| Some(format!("#{id}"));
        assert_eq!(
            t.replace_designer_tags(
                "the <RightButtonDefault/> button, <LeftClickDefaultCapped/>",
                &rows,
                words
            ),
            "the #399137 button, #330711"
        );
        t.options.set("ControlOptions.SwapMouseButtons", "1");
        assert_eq!(
            t.replace_designer_tags(
                "the <RightButtonDefault/> button, <LeftClickDefaultCapped/>",
                &rows,
                words
            ),
            "the #399138 button, #330712"
        );
    }

    /// A tree whose hero is Ana Cousland with the dog Rex, for ReplaceDesignerTags' tests (0x0051F110).
    fn named_tree() -> Tree {
        let mut t = tree();
        t.names.first = "Ana".to_owned();
        t.names.last = "Cousland".to_owned();
        t.names.dog = "Rex".to_owned();
        t
    }

    fn tag_rows(rows: &[(&str, &str)]) -> Vec<(String, String)> {
        rows.iter().map(|(a, b)| ((*a).to_owned(), (*b).to_owned())).collect()
    }

    /// ReplaceDesignerTags (0x0051F110): every occurrence of a row's DialogTag becomes its MarkupTag (0x0051F1CE).
    #[test]
    fn replace_designer_tags_0x0051f110_replaces_every_occurrence_of_a_row() {
        let t = named_tree();
        let rows = tag_rows(&[("<emp>", "<b>")]);
        assert_eq!(
            t.replace_designer_tags("<emp>a<emp>b <emp>", &rows, |_| None),
            "<b>a<b>b <b>"
        );
    }

    /// ReplaceDesignerTags (0x0051F110): the rows go in row order, each over what the earlier rows left (the loop
    /// 0x0051F1A0 to 0x0051F1D8).
    #[test]
    fn replace_designer_tags_0x0051f110_applies_the_rows_in_order() {
        let t = named_tree();
        let rows = tag_rows(&[("<one>", "<two>"), ("<two>", "<three>")]);
        assert_eq!(
            t.replace_designer_tags("<one> <two>", &rows, |_| None),
            "<three> <three>"
        );
        let rows = tag_rows(&[("<two>", "<three>"), ("<one>", "<two>")]);
        assert_eq!(t.replace_designer_tags("<one> <two>", &rows, |_| None), "<two> <three>");
    }

    /// ReplaceDesignerTags (0x0051F110): the rows are done before the scan (0x0051F1D8, then 0x0051F203), so a tag a row
    /// writes is expanded.
    #[test]
    fn replace_designer_tags_0x0051f110_expands_a_tag_a_row_wrote() {
        let t = named_tree();
        let rows = tag_rows(&[("<hero>", "<FirstName/>")]);
        assert_eq!(t.replace_designer_tags("Hail, <hero>!", &rows, |_| None), "Hail, Ana!");
    }

    /// ReplaceDesignerTags (0x0051F110): with no rows (0x0051F164, 0x0051F198) the text goes to the scan as it is.
    #[test]
    fn replace_designer_tags_0x0051f110_with_no_rows_still_expands_the_tags() {
        let t = named_tree();
        assert_eq!(
            t.replace_designer_tags("<emp><LastName/></emp>", &[], |_| None),
            "<emp>Cousland</emp>"
        );
    }

    /// ReplaceDesignerTags (0x0051F110): a `<` through the first `>` after it is replaced by what ExpandDesignerTag
    /// answers (0x0051F24B to 0x0051F294).
    #[test]
    fn replace_designer_tags_0x0051f110_replaces_a_known_tag_by_its_value() {
        let t = named_tree();
        assert_eq!(
            t.replace_designer_tags("<FirstName/> and <DogName/>, <FullName/>.", &[], |_| None),
            "Ana and Rex, Ana Cousland."
        );
        // The first `>` closes the tag: the one after it is plain text.
        assert_eq!(t.replace_designer_tags("<FirstName/>>", &[], |_| None), "Ana>");
    }

    /// ReplaceDesignerTags (0x0051F110): a tag ExpandDesignerTag does not know is written back as it was (0x0051F294).
    #[test]
    fn replace_designer_tags_0x0051f110_leaves_an_unknown_tag() {
        let t = named_tree();
        assert_eq!(
            t.replace_designer_tags("<b>bold</b> <Nope/> <font size='14'>c</font>", &[], |_| None),
            "<b>bold</b> <Nope/> <font size='14'>c</font>"
        );
    }

    /// ReplaceDesignerTags (0x0051F110): a `<` with no `>` after it ends the scan (0x0051F252); what was expanded before
    /// it stays, it and the rest are left.
    #[test]
    fn replace_designer_tags_0x0051f110_stops_at_an_unclosed_tag() {
        let t = named_tree();
        assert_eq!(
            t.replace_designer_tags("<FirstName/> is < 3 of us", &[], |_| None),
            "Ana is < 3 of us"
        );
        assert_eq!(t.replace_designer_tags("<FirstName/> <", &[], |_| None), "Ana <");
        assert_eq!(t.replace_designer_tags("<LastName/", &[], |_| None), "<LastName/");
    }

    /// ReplaceDesignerTags (0x0051F110): the scan goes on one place after the tag's `<` (0x0051F2BD), so a tag inside an
    /// unknown tag is found in its turn.
    #[test]
    fn replace_designer_tags_0x0051f110_rescans_from_the_place_after_the_bracket() {
        let t = named_tree();
        assert_eq!(t.replace_designer_tags("<a<FirstName/>", &[], |_| None), "<aAna");
        assert_eq!(
            t.replace_designer_tags("<x <LastName/> y <DogName/>", &[], |_| None),
            "<x Cousland y Rex"
        );
    }

    /// ReplaceDesignerTags (0x0051F110): the scan steps one place whatever replaced the tag (0x0051F2BD), so after a tag
    /// that became nothing the character that followed it is not looked at: a `<` there opens no tag, a later one does.
    #[test]
    fn replace_designer_tags_0x0051f110_steps_over_the_character_after_an_empty_value() {
        let mut t = named_tree();
        t.names.dog = String::new();
        assert_eq!(
            t.replace_designer_tags("<DogName/><FirstName/>", &[], |_| None),
            "<FirstName/>"
        );
        assert_eq!(
            t.replace_designer_tags("<DogName/> <FirstName/>", &[], |_| None),
            " Ana"
        );
        assert_eq!(
            t.replace_designer_tags("<DogName/><FirstName/><LastName/>", &[], |_| None),
            "<FirstName/>Cousland"
        );
    }

    /// ReplaceDesignerTags (0x0051F110): the scan ends where its place reaches the text's length, read after each
    /// replacement (0x0051F2BA to 0x0051F2C2), and does not start in an empty text (0x0051F208).
    #[test]
    fn replace_designer_tags_0x0051f110_ends_at_the_texts_length() {
        let mut t = named_tree();
        t.names.dog = String::new();
        assert_eq!(t.replace_designer_tags("<DogName/>", &[], |_| None), "");
        assert_eq!(t.replace_designer_tags("Here, <DogName/>", &[], |_| None), "Here, ");
        assert_eq!(t.replace_designer_tags("", &[], |_| None), "");
        // A row may empty the text before the scan.
        let rows = tag_rows(&[("<gone>", "")]);
        assert_eq!(t.replace_designer_tags("<gone>", &rows, |_| None), "");
    }

    /// ReplaceDesignerTags (0x0051F110): what is not a tag is not touched (0x0051F244), whatever its characters.
    #[test]
    fn replace_designer_tags_0x0051f110_leaves_the_text_outside_the_tags() {
        let t = named_tree();
        let rows = tag_rows(&[("<emp>", "<b>")]);
        assert_eq!(
            t.replace_designer_tags("no markup > here / at all", &rows, |_| None),
            "no markup > here / at all"
        );
        assert_eq!(
            t.replace_designer_tags("é\u{1F600} <FirstName/> ñ\u{1F600}", &rows, |_| None),
            "é\u{1F600} Ana ñ\u{1F600}"
        );
    }

    /// ExpandDesignerTag (0x0051D620): with no party (GetParty 0x005D57C0 null) every tag, a known one too, is copied back
    /// as it came (0x0051D667), before the switch.
    #[test]
    fn expand_designer_tag_0x0051d620_with_no_party_gives_every_tag_back() {
        let mut t = named_tree();
        t.keys
            .insert("ToggleInventory".to_owned(), ["I".to_owned(), String::new()]);
        t.partyless = true;
        let words = |id: u32| Some(format!("#{id}"));
        let text = "<FirstName/> <LastName/> <FullName/> <DogName/> <InventoryKey/> <LeftClickDefault/> <Nope/>";
        assert_eq!(t.replace_designer_tags(text, &[], words), text);
    }

    /// ExpandDesignerTag (0x0051D620): the four name tags give the party's names (GetFirstNameString 0x0062ECA0,
    /// GetLastNameString 0x0062ECB0, GetFullNameString 0x0062ECC0 first + space + last, GetDogNameString 0x0062ED50).
    #[test]
    fn expand_designer_tag_0x0051d620_gives_the_partys_names() {
        let mut t = named_tree();
        assert_eq!(
            t.replace_designer_tags("<FirstName/>|<LastName/>|<FullName/>|<DogName/>", &[], |_| None),
            "Ana|Cousland|Ana Cousland|Rex"
        );
        t.names.last = String::new();
        assert_eq!(t.replace_designer_tags("[<FullName/>]", &[], |_| None), "[Ana ]");
    }

    /// ExpandDesignerTag (0x0051D620): each key tag gives GetKeyText (0x00894710) of the action its case pushes.
    #[test]
    fn expand_designer_tag_0x0051d620_gives_each_key_tag_its_actions_key() {
        let cases = [
            ("InventoryKey", "ToggleInventory"),
            ("JournalKey", "ToggleJournal"),
            ("PauseKey", "TogglePause"),
            ("TacticsKey", "ToggleTactics"),
            ("AreaMapKey", "ToggleMap"),
            ("MainMenuKey", "ToggleMainMenu"),
            ("CharacterRecordKey", "ToggleCharacterRecord"),
            ("SkillsKey", "ToggleSkills"),
            ("PartySelectKey", "ToggleFullPartySelect"),
            ("HoldPositionsKey", "ToggleHoldParty"),
            ("SwapWeaponsKey", "SwapWeaponSets"),
            ("RunWalkKey", "ToggleRunWalk"),
            ("QuickSaveKey", "QuickSave"),
            ("QuickLoadKey", "QuickLoad"),
            ("ScreenshotKey", "Screenshot"),
            ("HighlightKey", "HighlightObjects"),
            ("MoveForwardKey", "RunCharacterForward"),
            ("MoveBackwardKey", "RunCharacterBackward"),
            ("MoveLeftKey", "RunCharacterLeft"),
            ("MoveRightKey", "RunCharacterRight"),
            ("CameraLeft", "MoveCameraLeft"),
            ("CameraRight", "MoveCameraRight"),
            ("ZoomInMouse", "ZoomIn"),
            ("ZoomOutMouse", "ZoomOut"),
            ("SelectChar1", "SelectPartyMember1"),
            ("SelectChar2", "SelectPartyMember2"),
            ("SelectChar3", "SelectPartyMember3"),
            ("SelectChar4", "SelectPartyMember4"),
            ("SpellsTalentsKey", "ToggleSpellsTalents"),
        ];
        assert_eq!(cases.len(), 29);
        let mut t = named_tree();
        for (_, action) in cases {
            t.keys
                .insert(action.to_owned(), [format!("key of {action}"), String::new()]);
        }
        for (tag, action) in cases {
            assert_eq!(
                t.replace_designer_tags(&format!("<{tag}/>"), &[], |_| None),
                format!("key of {action}"),
                "{tag}"
            );
        }
    }

    /// Talk string 399143 (0x61727, pushed at 0x00894784), "No key mapped", as a test's talk table gives it.
    fn no_key_text(id: u32) -> Option<String> {
        (id == 399_143).then(|| "No key mapped".to_owned())
    }

    /// GetKeyText (0x00894710): a primary key's text is the answer, a secondary bound beside it unread (the JNZ at
    /// 0x00894761 leaves with the primary's string).
    #[test]
    fn get_key_text_0x00894710_gives_the_primary_over_the_secondary() {
        let mut t = named_tree();
        t.keys
            .insert("TogglePause".to_owned(), ["Space".to_owned(), "P".to_owned()]);
        assert_eq!(t.replace_designer_tags("<PauseKey/>", &[], no_key_text), "Space");
    }

    /// GetKeyText (0x00894710): an empty primary gives the secondary's text (the JNZ at 0x00894772).
    #[test]
    fn get_key_text_0x00894710_gives_the_secondary_when_the_primary_is_empty() {
        let mut t = named_tree();
        t.keys.insert("ToggleMap".to_owned(), [String::new(), "M".to_owned()]);
        assert_eq!(t.replace_designer_tags("<AreaMapKey/>", &[], no_key_text), "M");
    }

    /// GetKeyText (0x00894710): both slots empty give talk string 399143, "No key mapped" (0x00894784).
    #[test]
    fn get_key_text_0x00894710_gives_no_key_mapped_when_both_slots_are_empty() {
        let mut t = named_tree();
        t.keys
            .insert("ToggleJournal".to_owned(), [String::new(), String::new()]);
        assert_eq!(
            t.replace_designer_tags("<JournalKey/>", &[], no_key_text),
            "No key mapped"
        );
    }

    /// GetKeyText (0x00894710): an action with no mapping yet is added with no keys by GetAction (AddAction 0x00894530 at
    /// 0x0089469D), so it reads "No key mapped" too.
    #[test]
    fn get_key_text_0x00894710_gives_no_key_mapped_for_an_action_never_mapped() {
        let t = named_tree();
        assert!(!t.keys.contains_key("ToggleTactics"));
        assert_eq!(
            t.replace_designer_tags("<TacticsKey/>", &[], no_key_text),
            "No key mapped"
        );
    }

    /// ExpandDesignerTag (0x0051D620): each mouse tag is one of a pair of talk strings, the first with the buttons as they
    /// are and the second where ClientOptions +0x350 swaps them (the `TEST BL,BL` of each case, e.g. 0x0051E2BD).
    #[test]
    fn expand_designer_tag_0x0051d620_gives_the_mouse_words_by_the_swap() {
        let cases = [
            ("LeftClickDefault", 399_132, 399_131),
            ("RightClickDefault", 399_131, 399_132),
            ("LeftClickDefaultCapped", 330_711, 330_712),
            ("RightClickDefaultCapped", 330_712, 330_711),
            ("RightClickingDefault", 399_133, 399_134),
            ("LeftClickingDefault", 399_134, 399_133),
            ("RightClickingDefaultCapped", 399_135, 399_136),
            ("LeftClickingDefaultCapped", 399_136, 399_135),
            ("RightButtonDefault", 399_137, 399_138),
            ("LeftButtonDefault", 399_138, 399_137),
        ];
        let words = |id: u32| Some(format!("#{id}"));
        let mut t = named_tree();
        for (tag, plain, _) in cases {
            assert_eq!(
                t.replace_designer_tags(&format!("<{tag}/>"), &[], words),
                format!("#{plain}"),
                "{tag}"
            );
        }
        t.options.set("ControlOptions.SwapMouseButtons", "1");
        for (tag, _, swapped) in cases {
            assert_eq!(
                t.replace_designer_tags(&format!("<{tag}/>"), &[], words),
                format!("#{swapped}"),
                "{tag} swapped"
            );
        }
    }

    /// ExpandDesignerTag (0x0051D620): a tag no case has is copied back as it is (0x0051E8C4).
    #[test]
    fn expand_designer_tag_0x0051d620_leaves_a_tag_it_does_not_know() {
        let t = named_tree();
        let words = |id: u32| Some(format!("#{id}"));
        for tag in ["<Nope/>", "<HeroName/>", "<b>", "</i>", "<DogNameKey/>"] {
            assert_eq!(t.replace_designer_tags(tag, &[], words), tag);
        }
    }

    /// ExpandDesignerTag (0x0051D620): the case is picked by the CRC-32 of the tag's whole text (0x004C1150, Crc32Wide
    /// 0x004CA9A0 folding no case), brackets and slash included: another case, no slash or a space is not the tag.
    #[test]
    fn expand_designer_tag_0x0051d620_matches_the_whole_tag_exactly() {
        let mut t = named_tree();
        t.keys
            .insert("ToggleInventory".to_owned(), ["I".to_owned(), String::new()]);
        let words = |id: u32| Some(format!("#{id}"));
        for tag in [
            "<firstname/>",
            "<FIRSTNAME/>",
            "<FirstName>",
            "<FirstName />",
            "< FirstName/>",
            "<inventorykey/>",
            "<leftclickdefault/>",
        ] {
            assert_eq!(t.replace_designer_tags(tag, &[], words), tag);
        }
    }

    /// `GuiFSCommand::ReplaceDesignerTags` 0x0051F410: the whole argument, decoded from UTF-8 (0x0090ED00, length -1),
    /// goes through ReplaceDesignerTags (0x0051F48F → 0x0051F110): nothing is split off at a space or trimmed, so the
    /// rows and the known tags are replaced all through it.
    #[test]
    fn gui_fs_command_replace_designer_tags_0x0051f410_takes_the_whole_argument() {
        let t = named_tree();
        let rows = tag_rows(&[("<emp>", "<b>"), ("<hero>", "<FirstName/>")]);
        assert_eq!(
            t.replace_designer_tags("  <emp>x</emp> and <hero> with <DogName/>  ", &rows, |_| None),
            "  <b>x</emp> and Ana with Rex  "
        );
    }

    /// 0x0051F410: the answer is set as a string (type 5, 0x0051F4AC; SetFSCommandReturnValue 0x00518830 at 0x0051F4B8)
    /// even when the text came out empty: nothing tests its length first.
    #[test]
    fn gui_fs_command_replace_designer_tags_0x0051f410_answers_an_empty_text_as_a_string() {
        let mut t = named_tree();
        assert_eq!(t.replace_designer_tags("", &[], |_| None), String::new());
        t.names.dog = String::new();
        assert_eq!(t.replace_designer_tags("<DogName/>", &[], |_| None), String::new());
        let rows = tag_rows(&[("<gone>", "")]);
        assert_eq!(t.replace_designer_tags("<gone>", &rows, |_| None), String::new());
    }

    /// 0x0051F410: a text with nothing to replace comes back as it was, its non-ASCII characters whole (the wide string
    /// sized by GetLength 0x0090EDA0 at 0x0051F44C and filled by DecodeString 0x0090ED00 at 0x0051F485).
    #[test]
    fn gui_fs_command_replace_designer_tags_0x0051f410_keeps_a_plain_text() {
        let t = named_tree();
        let rows = tag_rows(&[("<emp>", "<b>")]);
        assert_eq!(
            t.replace_designer_tags("Ça va, ß \u{1F600} > ok", &rows, |_| None),
            "Ça va, ß \u{1F600} > ok"
        );
    }

    /// 0x0051F410: a tag the engine does not know stays as it was (0x0051F110's write-back, 0x0051F294) while the known
    /// tags beside it are expanded.
    #[test]
    fn gui_fs_command_replace_designer_tags_0x0051f410_leaves_an_unknown_tag_beside_known_ones() {
        let t = named_tree();
        assert_eq!(
            t.replace_designer_tags("<Nope/> <FullName/> <font size='9'>", &[], |_| None),
            "<Nope/> Ana Cousland <font size='9'>"
        );
    }

    #[test]
    fn the_selected_creature_has_two_names_and_the_quickbar() {
        let t = tree();
        assert_eq!(t.get("GUI.SelectedChar.ID"), t.get("SelectedChar.ID"));
        assert_eq!(t.get("GUI.SelectedChar.Stats.QuickSlots.0").as_deref(), Some("11106"));
        assert_eq!(t.get("GUI.SelectedChar.Stats.QuickSlots.1").as_deref(), Some("0"));
        assert_eq!(
            t.get("GUI.SelectedChar.Stats.QuickSlots.0.ItemIcon").as_deref(),
            Some("ab_fire")
        );
        // The slot's ability instance's Status (SetAbilityGuiAttribute 0x00719A40): 1 for a mode on, as the movie's
        // ActiveHighlight reads it (AbilityIcon.as:144-155).
        assert_eq!(
            t.get("GUI.SelectedChar.Stats.QuickSlots.0.Status").as_deref(),
            Some("1")
        );
    }

    /// A second member of the party, beside `tree()`'s hero.
    fn with_second_member(mut t: Tree) -> Tree {
        t.members.push(Member {
            id: 5,
            name: "Follower".into(),
            ..Member::default()
        });
        t
    }

    /// 0x0071AB10 files the party data's +0 (the bar's lock) under each creature's Stats as `QuickbarLocked`
    /// (0x0071ABBE to 0x0071AC18): each member reads its own flag.
    #[test]
    fn register_party_data_attributes_0x0071ab10_files_each_members_quickbar_lock() {
        let mut t = with_second_member(tree());
        t.members[1].quickbar_locked = true;
        assert_eq!(t.get("Party.Members.0.Stats.QuickbarLocked").as_deref(), Some("0"));
        assert_eq!(t.get("Party.Members.1.Stats.QuickbarLocked").as_deref(), Some("1"));
        assert_eq!(t.get("GUI.SelectedChar.Stats.QuickbarLocked").as_deref(), Some("0"));
    }

    /// 0x0071AB10 files the party data's +0x30 under the creature's Stats as `AutoLevelUp` (0x0071AC2B to 0x0071AC86).
    #[test]
    fn register_party_data_attributes_0x0071ab10_files_each_members_auto_level_up() {
        let mut t = with_second_member(tree());
        t.members[0].auto_level = true;
        assert_eq!(t.get("Party.Members.0.Stats.AutoLevelUp").as_deref(), Some("1"));
        assert_eq!(t.get("Party.Members.1.Stats.AutoLevelUp").as_deref(), Some("0"));
    }

    /// 0x0071AB10 files the party data's +0x10 under the creature's Stats as `QuickSlots` (0x0071AB46 to 0x0071ABAB): the
    /// selected member's bar is read slot by slot, an empty slot 0; the other member's slots read 0.
    #[test]
    fn register_party_data_attributes_0x0071ab10_files_the_selected_members_quick_slots() {
        let mut t = with_second_member(tree());
        t.slots.push(Slot::default());
        t.slots.push(Slot {
            ability: 200,
            ..Slot::default()
        });
        assert_eq!(t.get("Party.Members.0.Stats.QuickSlots.0").as_deref(), Some("11106"));
        assert_eq!(t.get("Party.Members.0.Stats.QuickSlots.1").as_deref(), Some("0"));
        assert_eq!(t.get("Party.Members.0.Stats.QuickSlots.2").as_deref(), Some("200"));
        assert_eq!(t.get("Party.Members.1.Stats.QuickSlots.0").as_deref(), Some("0"));
    }

    /// 0x0071AB10 files the party data's +0xB0, +0xCC and +0xE8 under the creature's Stats as `TalentChains`,
    /// `SpellChains` and `SkillChains` (0x0071AE54 to 0x0071AF89): each name reaches its own list.
    #[test]
    fn register_party_data_attributes_0x0071ab10_files_the_three_chain_lists_by_name() {
        let mut t = tree();
        t.screen = Screen::Skills;
        let chain = |id: i32, state: i32| ChainView {
            entry: crate::gui::chains::ChainEntry {
                id,
                state,
                ..crate::gui::chains::ChainEntry::default()
            },
            name: format!("a{id}"),
            ..ChainView::default()
        };
        t.chains.insert(1, vec![chain(10, 1)]);
        t.chains.insert(2, vec![chain(20, 2)]);
        t.chains.insert(3, vec![chain(30, 3)]);
        let lists = [
            ("TalentChains", "a10", "1"),
            ("SpellChains", "a20", "2"),
            ("SkillChains", "a30", "3"),
        ];
        for (list, name, state) in lists {
            let at = format!("GUI.SelectedChar.Stats.{list}.0");
            assert_eq!(
                t.get(&format!("{at}.AbilityTemplate.Name")).as_deref(),
                Some(name),
                "{list}"
            );
            assert_eq!(t.get(&format!("{at}.DisplayState")).as_deref(), Some(state), "{list}");
            assert_eq!(
                t.get(&format!("GUI.SelectedChar.Stats.{list}.1.DisplayState")),
                None,
                "{list}"
            );
        }
    }

    /// The effect bar's icons (EffectBar.as UpdateEffectList): the list's notice changes when an icon comes, so the movie
    /// pulls the count and each icon's ability, hostility and what is left of it.
    #[test]
    fn the_effect_list_notices_a_mode_and_gives_its_icon() {
        use crate::gui::views::EffectIcon;
        let mut t = tree();
        assert_eq!(t.get("GUI.SelectedChar.EffectList").as_deref(), Some(""));
        assert_eq!(t.count("GUI.SelectedChar.EffectList"), 0);
        t.members[0].effects.push(EffectIcon {
            ability: 704,
            ..EffectIcon::default()
        });
        assert_ne!(t.get("GUI.SelectedChar.EffectList").as_deref(), Some(""));
        assert_eq!(t.count("GUI.SelectedChar.EffectList"), 1);
        assert_eq!(t.get("GUI.SelectedChar.EffectList.0.AbilityID").as_deref(), Some("704"));
        assert_eq!(
            t.get("GUI.SelectedChar.EffectList.0.IsConsideredHostile").as_deref(),
            Some("0")
        );
        assert_eq!(
            t.get("GUI.SelectedChar.EffectList.0.RemainingPercent").as_deref(),
            Some("0")
        );
        assert_eq!(
            t.get("GUI.SelectedChar.EffectList.0.RemainingTime").as_deref(),
            Some("0")
        );
    }

    /// `CCCreature::RefreshEffectList` 0x006B9470 notifies through the list's slot 0x24 (0x006B95F9) after the rebuild: the
    /// list's value changes when an icon goes, and the members read are the new list's.
    #[test]
    fn refresh_effect_list_0x006b9470_notices_an_icon_that_goes() {
        let effect = |ability| crate::game::effects::EffectData {
            ability,
            duration_type: 3,
            ..Default::default()
        };
        let mut t = tree();
        t.members[0].effects = crate::gui::views::effect_icons(&[effect(704), effect(705)], 0.0, |_| false);
        let both = t.get("GUI.SelectedChar.EffectList");
        assert_eq!(t.count("GUI.SelectedChar.EffectList"), 2);
        t.members[0].effects = crate::gui::views::effect_icons(&[effect(705)], 0.0, |_| false);
        assert_ne!(t.get("GUI.SelectedChar.EffectList"), both);
        assert_eq!(t.count("GUI.SelectedChar.EffectList"), 1);
        assert_eq!(t.get("GUI.SelectedChar.EffectList.0.AbilityID").as_deref(), Some("705"));
    }

    /// `GUIPopupLayer::GUIPopupLayer` (0x00709C30) sets the layer under its GUIPopupLayer token (0x0070A045): its attributes
    /// answer by that path, not by the scene's own name.
    #[test]
    fn the_popup_layers_attributes_answer_under_its_token() {
        let t = tree();
        for (name, value) in crate::gui::panels::popup::ATTRIBUTES {
            assert_eq!(
                t.get(&format!("GUIPopupLayer.{name}")).as_deref(),
                Some(value),
                "{name}"
            );
        }
        assert_eq!(t.get("PopupLayer.DialogBoxText"), None);
        assert_eq!(t.get("GUIPopupLayer.NoSuch"), None);
    }

    /// The book's switches answer as they are set, and the layer's unwritten attributes as ResetPopup leaves them (0x00708C70).
    #[test]
    fn the_scenes_answer_their_attributes() {
        let mut t = tree();
        assert_eq!(t.get("GUIBookback.ShowContents").as_deref(), Some("0"));
        t.bookback.show_contents = true;
        assert_eq!(t.get("GUIBookback.ShowContents").as_deref(), Some("1"));
        assert_eq!(t.get("GUIBookback.ShowBlack").as_deref(), Some("0"));
        assert_eq!(t.get("GUIBookback.NoSuch"), None);
        assert_eq!(t.get("GUIPopupLayer.CheckboxText").as_deref(), Some(""));
        assert_eq!(t.get("GUIPopupLayer.ItemStack").as_deref(), Some("4294967295"));
        t.written
            .insert("GUIPopupLayer.CheckboxText".into(), "Don't ask again".into());
        assert_eq!(t.get("GUIPopupLayer.CheckboxText").as_deref(), Some("Don't ask again"));
        assert_eq!(t.get("GUIPopupLayer.NoSuch"), None);
        assert_eq!(t.get("GUIJournal.LastSelectedCodexGroup").as_deref(), Some("0"));
        assert_eq!(t.get("GUIJournal.NoSuch"), None);
    }

    /// `SaveLoadProxy::SaveLoadProxy` (0x006D2230) registers CurrentHero (+0xBC) and CurrentHeroDir (+0xE4); both answer the
    /// chosen hero's folder.
    #[test]
    fn save_load_proxy_0x006d2230_answers_the_current_hero_and_its_folder() {
        /// Fixture: a character folder.
        const FOLDER: &str = "Surana";
        let mut t = tree();
        t.saves.hero = FOLDER.into();
        assert_eq!(t.get("SaveLoad.CurrentHero").as_deref(), Some(FOLDER));
        assert_eq!(t.get("SaveLoad.CurrentHeroDir").as_deref(), Some(FOLDER));
    }

    /// `ResetForPregame` (0x006D0720): the movie's `SaveLoad.CurrentHero` reads the first hero's Name (HeroInfo +0x70,
    /// 0x006D0824) and `SaveLoad.CurrentHeroDir` its folder (+0x98, 0x006D086F).
    #[test]
    fn reset_for_pregame_0x006d0720_current_hero_reads_the_name_and_dir_the_folder() {
        let mut t = tree();
        t.saves.heroes = vec![crate::gui::views::HeroEntry {
            name: "Lyna: the Dalish".into(),
            folder: "Lyna_ the Dalish".into(),
            ..Default::default()
        }];
        t.saves.reset_for_pregame();
        assert_eq!(t.get("SaveLoad.CurrentHero").as_deref(), Some("Lyna: the Dalish"));
        assert_eq!(t.get("SaveLoad.CurrentHeroDir").as_deref(), Some("Lyna_ the Dalish"));
    }

    /// `SaveLoadProxy::SetFlag_0x170` (0x006CBA90): ImportItemIssues, the attribute the constructor (0x006D2230) registers
    /// by that name at 0x006D26CF, false at first (0x006D23C9), reads what the setter stored once it tells the observers
    /// (slot +0x24 at 0x006CBAAB).
    #[test]
    fn save_load_proxy_set_flag_0x170_0x006cba90_the_movie_reads_import_item_issues() {
        let mut t = tree();
        assert_eq!(t.get("SaveLoad.ImportItemIssues").as_deref(), Some("0"));
        t.saves.set_flag_0x170(true);
        assert_eq!(t.get("SaveLoad.ImportItemIssues").as_deref(), Some("1"));
        t.saves.set_flag_0x170(false);
        assert_eq!(t.get("SaveLoad.ImportItemIssues").as_deref(), Some("0"));
    }

    #[test]
    fn what_the_interface_wrote_is_read_back() {
        let mut t = tree();
        assert_eq!(t.get("GUI.SelectedBookPage").as_deref(), Some("-1"));
        assert_eq!(t.get("GUI.MinimapOpen").as_deref(), Some("1"));
        assert_eq!(t.get("GUI.ShowRawFormattingTags").as_deref(), Some("0"));
        assert_eq!(t.get("GUI.QuickbarXMax").as_deref(), Some("0"));
        t.written.insert("GUI.SelectedBookPage".into(), "2".into());
        assert_eq!(t.get("GUI.SelectedBookPage").as_deref(), Some("2"));
    }

    /// `GUI.GuiHighlights.<n>` is the gui's array of `HighlightInfo` (0x00613B40 makes 0x20; ctor 0x0060E840 names its
    /// members `Highlight` and `HighlightArg`): the movie reads what `SetGuiHighlight` (0x0060EA60) wrote, false and 0 for a
    /// slot not on, and no member past the last slot.
    #[test]
    fn dragon_age_gui_system_set_gui_highlight_0x0060ea60_the_movie_reads_each_slot() {
        let mut t = tree();
        assert_eq!(t.get("GUI.GuiHighlights.5.Highlight").as_deref(), Some("0"));
        assert_eq!(t.get("GUI.GuiHighlights.5.HighlightArg").as_deref(), Some("0"));
        t.gui_highlights[5] = Some(3);
        let last = crate::gui::GUI_HIGHLIGHTS - 1;
        t.gui_highlights[last] = Some(0);
        assert_eq!(t.get("GUI.GuiHighlights.5.Highlight").as_deref(), Some("1"));
        assert_eq!(t.get("GUI.GuiHighlights.5.HighlightArg").as_deref(), Some("3"));
        assert_eq!(
            t.get(&format!("GUI.GuiHighlights.{last}.Highlight")).as_deref(),
            Some("1")
        );
        assert_eq!(
            t.get(&format!("GUI.GuiHighlights.{last}.HighlightArg")).as_deref(),
            Some("0")
        );
        let past = crate::gui::GUI_HIGHLIGHTS;
        assert_eq!(t.get(&format!("GUI.GuiHighlights.{past}.Highlight")), None);
    }

    /// The quick bar's lock and expansion are the party's (saved with it, 16292 and 16310): the movie reads the world's
    /// values, a new party's 0 and 0.0 as the constructor (0x0063A3C0) makes them.
    #[test]
    fn the_quickbars_settings_are_the_partys() {
        let mut t = tree();
        assert_eq!(t.get("Party.QuickbarExpandValue").as_deref(), Some("0"));
        assert_eq!(t.get("Party.QuickbarLocked").as_deref(), Some("0"));
        t.quickbar_expand = 94.0;
        t.quickbar_locked = true;
        assert_eq!(t.get("Party.QuickbarExpandValue").as_deref(), Some("94"));
        assert_eq!(t.get("Party.QuickbarLocked").as_deref(), Some("1"));
    }

    /// IsFullScreenPanelShown 0x00606DB0: the loot panel is the inventory's scene (8) in its container mode, one of the
    /// twelve; with no screen and no container nothing keeps the HUD.
    #[test]
    fn is_full_screen_panel_shown_0x00606db0_counts_the_loot_panel_as_the_inventory() {
        let mut t = Tree::default();
        assert!(!t.is_full_screen_panel_shown());
        t.container = Some(ContainerView::default());
        assert!(t.is_full_screen_panel_shown());
    }

    /// IsFullScreenPanelShown 0x00606DB0: a panel pushed over a screen that is none keeps the HUD too (the scene's shown
    /// byte +0xBC is read whichever way it came up).
    #[test]
    fn is_full_screen_panel_shown_0x00606db0_reads_a_pushed_panel() {
        let mut t = Tree {
            screen: Screen::MainMenu,
            ..Tree::default()
        };
        t.pushed.push(Screen::Journal);
        assert!(t.is_full_screen_panel_shown());
    }

    /// DisplayLastFullScreenGUIMessage 0x00611780 shows +0x1D0, the inventory until a menu of the ring was shown (the
    /// constructor's 8, 0x00613C99); a screen outside the ring is not kept (ShowAndPushScene 0x00610CE0).
    #[test]
    fn display_last_full_screen_gui_0x00611780_shows_the_last_ring_menu() {
        let mut t = Tree::default();
        assert_eq!(t.last_ring(), Screen::Inventory);
        t.show_screen(Screen::Journal);
        t.show_screen(Screen::Store);
        assert_eq!(t.last_ring(), Screen::Journal, "the store is no menu of the ring");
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

    /// `DragonAgeGUISystem::DragonAgeGUISystem` 0x00613B40: `SelectedBookPage` (+0x138) is made from -1 (0x00613B99).
    #[test]
    fn dragon_age_gui_system_0x00613b40_selected_book_page_starts_at_none() {
        assert_eq!(Tree::default().get("GUI.SelectedBookPage").as_deref(), Some("-1"));
    }

    /// 0x00613BCD: `MinimapOpen` (+0x148) is made from a byte of 1.
    #[test]
    fn dragon_age_gui_system_0x00613b40_minimap_starts_open() {
        assert_eq!(Tree::default().get("GUI.MinimapOpen").as_deref(), Some("1"));
    }

    /// 0x00613BEA: `SelectedChar` (+0x15C) is made from -1, no creature picked: the screens read the controlled one.
    #[test]
    fn dragon_age_gui_system_0x00613b40_selected_char_starts_as_the_controlled_creature() {
        let mut t = Tree::default();
        assert_eq!(t.selected_char, None);
        t.on_selection_changed(5);
        assert_eq!(t.selected_char, None);
    }

    /// 0x00613BFF-0x00613C13: `TooltipText` (+0x16C) is made from an empty string.
    #[test]
    fn dragon_age_gui_system_0x00613b40_tooltip_text_starts_empty() {
        assert_eq!(Tree::default().get("GUI.TooltipText").as_deref(), Some(""));
    }

    /// `Dragging` (+0x194, 0x00613C34), `ShowRawFormattingTags` (+0x238, 0x00613D16), `QuickbarXMax` (+0x258, 0x00613D3E) and
    /// `ShowBookBack` (+0x268, 0x00613D52) are made clear.
    #[test]
    fn dragon_age_gui_system_0x00613b40_switches_and_quickbar_max_start_clear() {
        let t = Tree::default();
        for path in [
            "GUI.Dragging",
            "GUI.ShowRawFormattingTags",
            "GUI.QuickbarXMax",
            "GUI.ShowBookBack",
        ] {
            assert_eq!(t.get(path).as_deref(), Some("0"), "{path}");
        }
    }

    /// 0x00613C99: the ring's last (+0x1D0) starts at 8, the inventory's scene.
    #[test]
    fn dragon_age_gui_system_0x00613b40_the_rings_last_starts_at_the_inventory() {
        let t = Tree::default();
        assert_eq!(t.last_ring(), Screen::Inventory);
        assert_eq!(super::super::scenes::def(t.last_ring()).id, 8);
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

    /// 0x00613CD0: no follower is asked for (+0x1F4 = -1), so the first default selection is the controlled creature.
    #[test]
    fn dragon_age_gui_system_0x00613b40_no_follower_is_asked_for() {
        let mut t = Tree::default();
        assert_eq!(t.gui_follower, None);
        t.select_default_character(None);
        assert_eq!(t.selected_char, None);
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

    /// 0x00614C0C (resize to 0x20) and the fill loop to 0x00614C74: [`crate::interface::GUI_HIGHLIGHTS`] slots, each a fresh
    /// `HighlightInfo`: off, its argument 0; no slot past them.
    #[test]
    fn dragon_age_gui_system_0x00613b40_makes_its_highlight_slots_cleared() {
        let t = Tree::default();
        assert_eq!(t.gui_highlights.len(), crate::gui::GUI_HIGHLIGHTS);
        for n in 0..crate::gui::GUI_HIGHLIGHTS {
            assert_eq!(t.get(&format!("GUI.GuiHighlights.{n}.Highlight")).as_deref(), Some("0"));
            assert_eq!(
                t.get(&format!("GUI.GuiHighlights.{n}.HighlightArg")).as_deref(),
                Some("0")
            );
        }
        let past = crate::gui::GUI_HIGHLIGHTS;
        assert_eq!(t.get(&format!("GUI.GuiHighlights.{past}.Highlight")), None);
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

    /// 0x00610CEE-0x00610CFB: a scene of the ring ([`CYCLE`]) pushed becomes the ring's last (+0x1D0), every one of them.
    #[test]
    fn show_and_push_scene_0x00610ce0_keeps_a_ring_scene_as_the_last() {
        for screen in CYCLE {
            let mut t = Tree::default();
            t.handle_message_push_gui_screen_message(screen);
            assert_eq!(t.last_ring(), screen);
        }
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
