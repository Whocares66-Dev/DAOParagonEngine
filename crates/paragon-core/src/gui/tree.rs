//! The data tree the game's interface reads (issue #19): `Party.Members.0.Attributes.7.Current`,
//! `GUI.SelectedChar.Stats.QuickSlots.3`, ... The engine's is `SmartData::TokenManager` (0x005C7470), a map of roots by
//! name, each the object that filed it, whose attributes answer as text and as a number; a path is walked a segment at
//! a time, a list's member by its number, and a path that is not there answers null.
//!
//! What it holds and how a value reaches a movie, in order:
//! 1. the views: what each root's object shows of the world, written by the frame's refresh (the app's tree_refresh.rs)
//!    and by the screens' own handlers; each root's paths are answered by its screen's file under gui/panels/ (get.rs
//!    dispatches by the root);
//! 2. the attributes on the way to a value (attribute.rs): the lists and `GUI.SelectedChar`, set once the refresh has
//!    written the views, each telling its observers only when it differs (lists.rs);
//! 3. the observers (observer.rs): a movie's watched path, told its value once at its first look, then once a frame
//!    after any attribute on its walk told it or its value changed.

use std::collections::HashMap;
use std::collections::HashSet;

pub mod attribute;
#[cfg(test)]
mod contract_tests;
mod designer_tags;
mod get;
pub mod lists;
pub mod observer;
mod selected_char;
#[cfg(test)]
pub(crate) mod tests_support;

pub use super::views::{
    BookBack, ChainView, CodexGroupView, CodexView, ContainerView, ConversationView, DragData, ExternalDrag, GroupView,
    HeroEntry, Hud, Invoke, ItemView, JournalView, Member, PaperdollView, PinView, QuestView, SaveEntry, SaveView,
    Slot, StoreView, number, refresh_effect_icons,
};

/// `GUI.SelectedBookPage` with no book page open: `DragonAgeGUISystem`'s constructor (0x00613B40) makes the attribute
/// (+0x138) from -1 (0x00613B99).
const NO_BOOK_PAGE: i32 = -1;

/// `Client.VersionString`, which the start menu shows as it is (StartMenu.as, `Version_init`):
/// `CClientExoApp::Initialize` (0x005DB7F0) formats build 0x33CF into the attribute at client +0x74 with the wide
/// format "v%d" at 0x00B00968 (0x005DC0E7..0x005DC0FC).
fn version_string() -> String {
    "v13263".to_owned()
}

/// How many segments a token path keeps (`SmartData::TokenPath`'s nine, `CMP n, 9` in `SplitText` 0x005C8070).
const TOKEN_PATH_SEGMENTS: usize = 9;

/// `SmartData::TokenPath::SplitText` (0x005C8070, the segments of the path `TokenManager::Find` 0x005C6E80 walks): the
/// path cut at each '.', the empty segments passed over (`pos < found`), the first nine kept and any after them
/// dropped.
pub(super) fn with_parts<R>(path: &str, f: impl FnOnce(&[&str]) -> R) -> R {
    let mut buf = [""; TOKEN_PATH_SEGMENTS];
    let mut len = 0;
    for part in path.split('.').filter(|p| !p.is_empty()).take(TOKEN_PATH_SEGMENTS) {
        buf[len] = part;
        len += 1;
    }
    f(&buf[..len])
}

/// The path a token path walks ([`with_parts`]) written out again: the path itself where it has no empty segment and
/// no more than nine.
pub(super) fn token_path(path: &str) -> std::borrow::Cow<'_, str> {
    with_parts(path, |parts| {
        if parts.iter().map(|p| p.len() + 1).sum::<usize>() == path.len() + 1 {
            path.into()
        } else {
            parts.join(".").into()
        }
    })
}

/// The front end's value in the game (`Tree::front_end`: 0 the start menu, 1 character creation, 2 the game).
pub(crate) const IN_GAME: u8 = 2;

/// One entry of `Client.ModuleInfoList` (`CClientExoApp::RefreshModuleInfoList` 0x005DCD00): a standalone module or
/// enabled Type 2 add-in campaign shown in the start menu's Other Campaigns list.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ModuleInfo {
    pub name: String,
    pub display_name: String,
    pub description: String,
}

/// Typed storage for `GUI`'s own writable system attributes (`DragonAgeGUISystem` 0x00613B40 and `GUISystem` 0x00524240).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuiSystemState {
    pub selected_book_page: i32,
    pub minimap_open: bool,
    pub tooltip_text: String,
    pub show_raw_formatting_tags: bool,
    pub quickbar_x_max: i32,
    pub debug_dirty_token_observers: bool,
    pub debug_movies_under_mouse: bool,
    pub test_string: String,
    pub test_int: i32,
    pub test_int2: i32,
    pub test_bool: bool,
    pub console_string: String,
    pub console_default_string: String,
    pub keyboard_canceled: bool,
    pub drag_data: DragData,
}

impl Default for GuiSystemState {
    fn default() -> Self {
        Self {
            selected_book_page: NO_BOOK_PAGE,
            minimap_open: true,
            tooltip_text: String::new(),
            show_raw_formatting_tags: false,
            quickbar_x_max: 0,
            debug_dirty_token_observers: false,
            debug_movies_under_mouse: false,
            test_string: "Default".into(),
            test_int: 0,
            test_int2: 0,
            test_bool: false,
            console_string: String::new(),
            console_default_string: String::new(),
            keyboard_canceled: false,
            drag_data: DragData::default(),
        }
    }
}

/// Typed storage for `GUITooltips.*` (`DisplayTooltip.as` / `Tooltips.as`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TooltipsState {
    pub tooltip_type: String,
    pub host_anchor: String,
    pub tooltip_anchor: String,
    pub min_tooltip_width: String,
    pub max_tooltip_width: String,
    pub host_x: String,
    pub host_y: String,
    pub host_width: String,
    pub host_height: String,
    pub tooltip_compare0: String,
    pub tooltip_compare1: String,
    pub tooltip_text: String,
}

impl Default for TooltipsState {
    fn default() -> Self {
        Self {
            tooltip_type: "0".into(),
            host_anchor: "0".into(),
            tooltip_anchor: "0".into(),
            min_tooltip_width: "0".into(),
            max_tooltip_width: "0".into(),
            host_x: "0".into(),
            host_y: "0".into(),
            host_width: "0".into(),
            host_height: "0".into(),
            tooltip_compare0: String::new(),
            tooltip_compare1: String::new(),
            tooltip_text: String::new(),
        }
    }
}

impl TooltipsState {
    pub fn get(&self, field: &str) -> Option<String> {
        let value = match field {
            "TooltipType" => &self.tooltip_type,
            "HostAnchor" => &self.host_anchor,
            "TooltipAnchor" => &self.tooltip_anchor,
            "MinTooltipWidth" => &self.min_tooltip_width,
            "MaxTooltipWidth" => &self.max_tooltip_width,
            "HostX" => &self.host_x,
            "HostY" => &self.host_y,
            "HostWidth" => &self.host_width,
            "HostHeight" => &self.host_height,
            "TooltipCompare0" => &self.tooltip_compare0,
            "TooltipCompare1" => &self.tooltip_compare1,
            "TooltipText" => &self.tooltip_text,
            _ => return None,
        };
        Some(value.clone())
    }

    pub fn set(&mut self, field: &str, value: &str) -> bool {
        let slot = match field {
            "TooltipType" => &mut self.tooltip_type,
            "HostAnchor" => &mut self.host_anchor,
            "TooltipAnchor" => &mut self.tooltip_anchor,
            "MinTooltipWidth" => &mut self.min_tooltip_width,
            "MaxTooltipWidth" => &mut self.max_tooltip_width,
            "HostX" => &mut self.host_x,
            "HostY" => &mut self.host_y,
            "HostWidth" => &mut self.host_width,
            "HostHeight" => &mut self.host_height,
            "TooltipCompare0" => &mut self.tooltip_compare0,
            "TooltipCompare1" => &mut self.tooltip_compare1,
            "TooltipText" => &mut self.tooltip_text,
            _ => return false,
        };
        value.clone_into(slot);
        true
    }
}

#[derive(Default)]
pub struct Tree {
    /// The full-screen scenes up and their stack (`DragonAgeGUISystem` +0x1E4 and the scenes' shown bytes).
    pub full_screens: super::full_screen::FullScreenStack,
    /// The save and load screens' data.
    pub saves: SaveView,
    /// The floaty layer's lists not yet given to its movie (floaty.rs), kept per `UiMode` (`[Pc, Console]`) so
    /// PC <-> Console hot-swaps never deliver one variant's create/destroy batch to the alternate movie, whether the
    /// movie is there to take them (false while the window is minimised and no movie is driven), the stage size it told
    /// (`GUI.UpdateFloatyLayerStageSize`), and a generation bumped whenever the movie player is destroyed so the host's
    /// `FloatyLayer` drops stale IDs and recreates active floaties for the next instance.
    pub floaty_variants: [super::floaty::Batch; 2],
    pub floaty_ready: bool,
    pub floaty_stage: Option<(f32, f32)>,
    pub floaty_generation: u64,
    /// Per-`UiMode` (`[Pc, Console]`) generation bumped when a fresh `floatylayer` / `gp_floatylayer` player is
    /// created while the alternate variant stays dormant, resetting only the newly created mode's `FloatyLayer`.
    pub floaty_variant_generations: [u64; 2],
    /// The area map's and the world map's data (gui_map.rs).
    pub mapview: super::panels::map::MapView,
    /// The scale the minimap told the area (`Area.OnMinimapScaleChanged`, CCArea +0x574, 0x0067A370): the distance a
    /// creature is from the centre is multiplied by it before the rim's test. 0 until told.
    pub minimap_scale: f32,
    pub worldmap: super::panels::world_map::WorldMapView,
    /// The world map's movie is among those played (else the screen's travel is done without it, gui_map.rs's
    /// `travel`).
    pub map_movie: bool,
    /// A travel's leg on the world map (gui_map.rs): where it is; and the movie's `GetTravelling` and `GetAnimating`
    /// asked since the last poll (`map_motion`).
    pub map_leg: super::panels::world_map::Leg,
    /// The main interface hidden by `ToggleMainInterfaceMessage` (the GUI system's +0x1F8, 0x00606720).
    pub interface_hidden: bool,
    pub map_motion: Option<(bool, bool)>,
    /// The journal screen's data.
    pub journal: JournalView,
    /// An engine box is up (`ShowPendingDialogBox` 0x0060BA80) and the popup movie is the front screen, until the box's
    /// close (`DialogBoxClosedMessage` 0x0060FB50, which every engine box's button sends). A movie's own box
    /// (`GUI.ShowDialogBox` 0x0060BB60, the item split 0x0060B960) sets nothing: its movie holds the keys by its
    /// `GUIPopup` input context, pushed as it shows the box and popped as it hides it, and its buttons send their
    /// callbacks (`GUI.InvokeCallback`), which close nothing (0x0060ED40). Not the GUI system's box byte (+0x1FA,
    /// [`crate::gui::Interface::popup_up`]), which the engine's box sets as well.
    pub popup: bool,
    /// Exit Game was chosen: the application quits.
    pub quit: bool,
    /// Queued `(mod_id, enabled)` toggles requested from the Downloadable Content -> `Paragon Mods` tab.
    pub pending_mod_toggles: Vec<(String, bool)>,
    /// Calls the engine makes into movies, taken by the player of the movie each names.
    pub invokes: Vec<Invoke>,
    /// Interface sounds the engine's own handlers play (`PlayGUISound(row, "Click")`, as the equip messages' do), taken
    /// by the player of the first movie that turns.
    pub gui_sounds: Vec<i32>,
    /// The creature the level-up screen works on (`CharGenCreature`, as the engine publishes it for `StartCharGen`'s
    /// creature).
    pub levelup: u32,
    /// The level-up's ability lists by type (1 talents, 2 spells, 3 skills), as `FindAbilityChains` made them
    /// ([`Tree::chains_found`]).
    pub chains: HashMap<i32, Vec<ChainView>>,
    /// The lists' attributes and `GUI.SelectedChar`'s: their notices, which the observers on their way are told by
    /// (lists.rs).
    pub lists: lists::Lists,
    /// `GUIInventory.SetItemListFilter`: the category tab (0 all), and the party's `Party.BackpackSort` (0 type, 1
    /// name, 2 newest) as the world holds it (`PartyData::backpack_sort`).
    pub category: i32,
    pub sort: i32,
    /// The loot panel's container, while one is open (the world's `OpenInventory`).
    pub container: Option<ContainerView>,
    /// The store the store screen is up over.
    pub store: Option<StoreView>,
    /// The party picker while it is up, and the scripts' PP_GUI_STATUS (SetPartyPickerGUIStatus).
    pub picker: Option<super::panels::party::PickerView>,
    pub picker_status: i32,
    /// The picker's closing (`GameModePartyPicker` +0xA1, +0xD4: [`crate::gui::mode_effects::PartyPickerPhase`]) and
    /// the cover's byte (`GUIFadeToBlackLoading` +0xC0, which its `FadeCompleteMessage` sets and its OnShow clears).
    pub picker_phase: crate::gui::mode_effects::PartyPickerPhase,
    pub fade_complete: bool,
    /// The Chanter's board while its screen is up (`Journal.ChanterBoard`), the world's as ShowChantersGUI built it.
    pub chanters: Option<crate::game::chanters::ChanterBoard>,
    /// The crafting scene's `GUICrafting`: its Skill, kept for the game as the scene is, and the recipes its show made
    /// (empty while it is closed).
    pub crafting: super::panels::crafting::CraftingView,
    /// The item upgrade's backpack and other weapon sets while it is up (gui_upgrade.rs).
    pub upgrade: Option<super::panels::upgrade::UpgradeView>,
    /// The Fade map's pins while it is up (gui_fademap.rs).
    pub fademap: Option<super::panels::fademap::FadeMapView>,
    /// The plot-action bar's buttons (gui_army.rs).
    pub army: Option<super::panels::army::ArmyView>,
    /// The death screen's hint (`GUIDeath.DeathHint`) and the party's CapturedOnDeath.
    pub death_hint: String,
    /// `Client.Paused` and `Client.UserPaused` (`CClientExoApp::SetPaused` 0x005D6740, +0xE8 at 0x005D69FA): observed
    /// by `floatylayer.gfx` (`PauseBorder_mc` and `PauseIndicator_mc`).
    pub paused: bool,
    pub user_paused: bool,
    /// The game's completion, 0 to 100 (script command 844), the character record's `GameCompletionPercentage` (a float
    /// attribute at GUICharacterRecord +0xC4).
    pub completion: f32,
    pub captured: bool,
    /// `Party.BackpackSize` and `Party.BackpackMaxSize`.
    pub backpack: (usize, usize),
    /// The party's backpack (`World::party_backpack`, no plot item) as the inventory's right page and the store's pack
    /// list it (`GUIInventory.PartyBackpackView`, `GUIStore.PartyBackpackView`), under the tab's filter, while either
    /// is up.
    pub backpack_items: Vec<ItemView>,
    /// The party's plot items (`World::party_plot_items`) as the inventory's plot page lists them
    /// (`GUIInventory.PartyPlotItemsView`, 0x007313A2): never filtered (only the backpack's view takes the tab,
    /// 0x00731B10) and in their own location's sort, which nothing sets from 0 (`ListItemLocation`'s constructor; only
    /// the backpack's is set, `SetBackpackSort`).
    pub plot_items: Vec<ItemView>,
    /// Each of `backpack_items`' entries' `AbilityInstance` in `GUIInventory.PartyBackpackView`, none for null: the
    /// instance of the selected character (the view's creature, `SetCreatureId` 0x007FBBF0 from GUIInventory's
    /// `SelectedGUICharacterChangedMessage` 0x007319E0) for the entry's `instance_key` (`Refresh` 0x007FB9CB). The
    /// store's and the container's views have no creature, so their entries' instance is null (0x007FBA35).
    pub backpack_instances: Vec<Option<Slot>>,
    /// `Party.Money.Total`, in copper.
    pub money: i32,
    /// `ClientOptions.GameOptions.SubtitlesLevel`, DragonAge.ini's: 0 shows a voiced line's text only once its voice is
    /// over.
    pub subtitles: i32,
    /// The game's options and Paragon's changes (options.rs).
    pub options: super::panels::options::Options,
    /// Mod-registered option values exposed under `ClientOptions.<key>` for patched controls in `optionsmenu.swf`.
    pub mod_options: std::collections::HashMap<String, String>,
    /// Live mod option changes sent from `optionsmenu.swf` (`ClientOptions.SetClientOptionMessage <key> <value>`).
    pub mod_option_changes: Vec<(String, String)>,
    /// `ClientOptions.RestoreDefaults <group>` requests forwarded to mod options.
    pub mod_option_restores: Vec<i32>,
    /// Each action's keys as bound now, by its name: the primary's and the secondary's text (`PrimaryMappedKey` +0xA0,
    /// `SecondaryMappedKey` +0xC8, each `InputWord::ToDisplayText` 0x00881090 of the slot's word as
    /// `GroupedInputs::SetKey` 0x00893A40 sets it; the host writes them from its keys as they change, as it has the
    /// talk table).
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
    /// Controls edits in the order the Options screen requested them.
    pub key_edits: Vec<KeyEdit>,
    /// The front end: 0 the start menu, 1 character creation, 2 the game, 3 a new game's opening (the menu's New Game
    /// loaded the module, whose start plays the intro and then StartCharGen opens creation; creation's end is the
    /// game).
    pub front_end: u8,
    /// New Game's `LoadModule` asked for the module's load (gui::front_end takes it).
    pub module_asked: bool,
    /// The module name requested by New Game / Other Campaigns' `LoadModule` command.
    pub requested_module: Option<String>,
    /// `Client.ModuleInfoList` (`CClientExoApp` +0x58): non-base modules and enabled Type 2 add-in campaigns.
    pub module_infos: Vec<ModuleInfo>,
    /// Set when `PRCContentManager.AddInEnable` / `AddInDisable` changes an add-in's enabled state so the next
    /// module load rebuilds `Install` with the updated `AddIns.xml`.
    pub add_ins_dirty: bool,
    /// Back to the start menu was asked (the Escape menu's Quit, creation's exit): gui_saves::run_jobs takes it.
    pub to_start_menu: bool,
    /// An empty-stack pop at the title menu. Only startmenu2 knows which internal page is up.
    pub start_menu_back: bool,
    /// The scene ShowStartMenu's pregame data has the pregame mode push (the credits, or none for -1), kept over the
    /// start over (gui_credits.rs).
    pub pregame_scene: super::full_screen::Screen,
    /// The module's name ShowStartMenu's `ReturnToStartMenu` (0x005DD310) looks for credits under
    /// (`PregameData::credits_module`), kept over the start over with the scene (gui_credits.rs).
    pub pregame_credits_module: Option<String>,
    /// The music object's +0x94, "end-of-game credits" (ShowStartMenu's bShowCredits), and +0x95, the start menu's
    /// credits entry other than the first (gui_credits.rs).
    pub end_credits: bool,
    pub credits_chargen: bool,
    /// The content manager (`ContentManager` 0x004AE9B0, the `ContentManager` root): the installed add-ins, the wallet,
    /// the purchase, the journal's groups (panels/content.rs).
    pub content: super::panels::content::ContentManager,
    pub profile: Option<super::panels::profile::Profile>,
    pub achievement_popup: Option<super::panels::profile::AchievementPopup>,
    /// The credits' entries (`GameModePregame` +0x9C and +0xB8, `RefreshCreditEntries` 0x0064D7A0; empty until the
    /// start menu's enter makes them), the credits file the scene is shown with (`GUICredits` +0xF8), and their text
    /// and CR LF pairs while they are up (`GUICredits.CreditsText`, `CreditsNewlines`).
    pub credit_entries: Vec<crate::gui::mode_effects::CreditEntry>,
    pub credits_name: String,
    pub credits_text: Option<(String, usize)>,
    /// A pre-rendered movie plays or waits to (video.rs): the start menu waits on the start-up list.
    pub movie_playing: bool,
    /// The paperdoll of character creation (`Paperdoll.*`).
    pub paperdoll: PaperdollView,
    /// Character creation's appearance page: its slider groups and sliders (`GUICharGen.AppearanceSlider*`).
    pub appearance: super::panels::appearance::AppearanceView,
    /// `GUICharGen.ImportEnabled`: StartCharGen's bImportEnabled (core `interface.chargen_import_enabled`), which shows
    /// the movie's import button.
    pub chargen_import: bool,
    /// The creature being made, as `CharGenCreature` (the hero, read from the world while creation is up).
    pub chargen_creature: Option<Member>,
    /// What `GetCurrentModuleName` answers (gui.rs): the module's name (module +0x230), none with no module (core's
    /// `gui_external_get_current_module_name`).
    pub module_name: Option<String>,
    /// `GameModeController.CurrentGameMode`: the game's mode, which the movies read as its `GM_*` number.
    pub game_mode: crate::gui::GameMode,
    /// `GameMode.CloseSceneCompletely`: the GUI mode's finished attribute (`CloseSceneCompletely`, cleared by its enter
    /// 0x007187D0, set by `SetFinished` 0x00717BA0), false in any other mode.
    pub gui_finished: bool,
    /// `GameMode.ShowStartMenuContents`: the pregame mode's bool (+0x8C), cleared by its enter (0x0064CB50) and set by
    /// its update (0x0064CD20).
    pub show_start_menu_contents: bool,
    /// `SaveLoad.SavingEnabled` (the proxy's attribute +0x5C, `crate::save::ask::saving_enabled`): the main menu greys
    /// Save without it.
    pub saving_enabled: bool,
    /// The loading screen (loadscreen.rs): its scene is up, `GUILoading.LoadingText`, the area is ready (the movie
    /// plays its Outro) and the movie's outro has ended.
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
    /// `Party.SelectableMemberCount` and `Party.SelectedCount` (`CCParty::RebuildBar` 0x00635B60;
    /// `crate::game::party::party_bar::PartyBar`).
    pub selectable_members: usize,
    pub selected_count: usize,
    /// The member whose screen it is (`GUI.SelectedChar`), an index into `members`.
    pub selected: usize,
    pub selection: Vec<u32>,
    /// The party's HoldPositions (party +0xA4), as the portraits' hold toggle shows it.
    pub hold: bool,
    /// `Party.SurvivalSkill` (`CCParty` +0x414, `World::tracking().survival.rank`), 0 to 4.
    pub survival_skill: i32,
    /// The party's `QuickbarLocked` and `QuickbarExpandValue`, the quickbar movie's settings, as the world holds them
    /// (`PartyData::quickbar_locked`, `quickbar_expand`).
    pub quickbar_locked: bool,
    pub quickbar_expand: f32,
    /// The party's `AutoLevelDefault` (`CCParty` +0x84, the member `CCParty::CCParty` 0x0063A3C0 names beside the
    /// quickbar's two), as the world holds it (`PartyData::auto_level_default`): false for a new party.
    pub auto_level_default: bool,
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
    /// `GUI.*` writable system attributes (`SelectedBookPage`, `MinimapOpen`, `TooltipText`, `DragData`, etc.).
    pub gui_state: GuiSystemState,
    /// `GUITooltips.*` floating tooltip state.
    pub tooltips: TooltipsState,
    /// `GUIPopupLayer.*` dialog and item-split attributes (`ResetPopup` 0x00708C70).
    pub popup_layer: super::panels::popup::PopupLayer,
    /// `GUIItemExamine.*` attributes (`GUIItemExamine` 0x00720460).
    pub item_examine: super::panels::examine::ItemExamineState,
    /// Whether `inventory.gfx` explicitly hid the container pane (`SetValue("GUIInventory.ShowContainer", "0")`).
    pub container_hidden: bool,
    /// Each movie's cursor, as its `SetCursor` fscommand last wrote it (`GuiFSCommand::SetCursor` 0x0051C420: the
    /// movie's +0xE4); a movie not yet heard from has the constructor's "standard" (0x0051A040).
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
    /// `GUI.SelectedChar` (+0x15C) where it is not the controlled creature: the character arrows' or an alert's
    /// follower (`SetSelectedChar` 0x0060C830, which leaves the controlled creature be). Any selection change makes it
    /// the controlled one again (`CCParty::OnSelectionChanged` 0x00637220).
    pub selected_char: Option<u32>,
    /// The creatures `SetSelectedChar` (0x0060C830) was called with since the frame's quickbar pass last took them, in
    /// order: each call refreshes its creature's quickbar (`crate::interface::quickbar::set_selected_char`), which
    /// needs the world's functions the tree does not have.
    pub selected_asks: Vec<u32>,
    /// The screens' creature where it is none of the party: in camp the arrows walk the party's pool
    /// (`SelectAdjacentCharacter` 0x0060EE60), whose record shows each follower as the party's.
    pub outsider: Option<Member>,
    /// The creature controlled when the tree was last made, for that change.
    pub last_controlled: u32,
    /// `CCParty::IsInCamp` (0x0062F250): the controlled area is the party's camp
    /// (`crate::game::party::membership::in_camp`).
    pub in_camp: bool,
    /// The follower the next GUI mode opens on (`SetFollowerForGui` 0x00606C60, +0x1F4; taken by
    /// `SelectDefaultCharacter` 0x0060C890 as the mode enters).
    pub gui_follower: Option<u32>,
    /// The HUD's scenes, as the last mode change or the Escape menu's show left them.
    pub hud: Hud,
    /// A tutorial's training mode is under way (the tutorial control's +0x88, `SetTrainingMode` 0x00692E90): the mode
    /// change's HUD in explore and combat hides the alerts (scene 0x2C).
    pub training: bool,
    /// `Party.PoolMembers`: the party's pool (+0x244, the hero first, then every follower with a state), each read as a
    /// creature, in camp the item upgrade's and always the store picker's list (panels/hud.rs).
    pub pool_members: Vec<Member>,
    /// `Party.Summons` (+0x100, `CCParty::RebuildBar` 0x00635B60): the bar's four slots, each slot's member's summon
    /// read as a creature, none for a member with no summon or a slot with no member.
    pub summons: [Option<Member>; crate::game::party::party_bar::BAR_SLOTS],
    /// The names `GetObjectNameByID` answers: the pool's, and any other object a pool member's tactics name.
    pub object_names: Vec<(u32, String)>,
    /// Party inventory items with an ability, exposed under `Objects.<itemId>.*` (`CClientExoApp::Initialize`
    /// 0x005DB7F0 registers `Objects`, `CCObject::CCObject` registers `Name`, `CCItem::RegisterDataTree` 0x007546F0
    /// registers `Icon`) while `Screen::Tactics` is the base screen for `ActionPicker.as`.
    pub object_items: Vec<ItemView>,
    /// The world's GUI highlights (`crate::interface::Interface::gui_highlights`), the movie's `GUI.GuiHighlights`:
    /// each slot's argument where `HighlightGuiElement` turned it on.
    pub gui_highlights: [Option<i32>; crate::gui::GUI_HIGHLIGHTS],
    /// Last [`crate::gui::tutorials::TutorialControl::popup_generation`] observed by [`Self::sync_tutorials_popup`].
    pub tutorials_popup_generation: u64,
    /// Controller input mode, glyph family, analog axes, and console HUD/radial state.
    pub controller: super::controller::ControllerTreeState,
}

impl Tree {
    /// Whether `SmartData::TokenPath::SplitText` (0x005C8070) yields at least one segment from `path`
    /// (`path.count > 0` in `SmartData::TokenManager::ResolvePath` 0x005C6C80).
    pub fn has_token_segments(path: &str) -> bool {
        with_parts(path, |parts| !parts.is_empty())
    }

    /// Marks `floatylayer` hidden so `FloatyLayer::pass` pauses while the movie is not delivering batches,
    /// preventing multiple frames' batches from collapsing into a single `ProcessBatchUpdates`.
    pub fn floaty_hidden(&mut self) {
        self.floaty_ready = false;
    }

    /// Returns the pending floaty batch queue for `mode` (`Pc` vs `Console`).
    pub fn floaty_mut(&mut self, mode: super::controller::UiMode) -> &mut super::floaty::Batch {
        &mut self.floaty_variants[usize::from(mode == super::controller::UiMode::Console)]
    }

    /// Takes the pending floaty batch for `mode` (`Pc` vs `Console`).
    pub fn take_floaty(&mut self, mode: super::controller::UiMode) -> super::floaty::Batch {
        std::mem::take(self.floaty_mut(mode))
    }

    /// Resets floaty movie state when `floatylayer`'s player is dropped (`Scene::Removed`), clearing any
    /// undelivered batches and stage size and bumping `floaty_generation` so the host resets its `FloatyLayer`.
    pub fn floaty_removed(&mut self) {
        self.floaty_ready = false;
        self.floaty_stage = None;
        self.floaty_variants = Default::default();
        self.floaty_generation = self.floaty_generation.wrapping_add(1);
    }

    /// Resets only `mode`'s floaty layer when switching to a freshly created `floatylayer` / `gp_floatylayer`
    /// while the other mode's player remains dormant, preserving the dormant player's tracked floaties and batch.
    pub fn floaty_variant_reset(&mut self, mode: super::controller::UiMode) {
        self.floaty_ready = false;
        self.floaty_stage = None;
        let slot = usize::from(mode == super::controller::UiMode::Console);
        self.floaty_variants[slot] = super::floaty::Batch::default();
        self.floaty_variant_generations[slot] = self.floaty_variant_generations[slot].wrapping_add(1);
    }

    /// Part of `TutorialControl::AddTutorial` (0x00693F10): when a tutorial has been added since the last sync,
    /// ensures `Screen::PopupLayer` is open (`popup && !popup->shown -> popup->OnShow()`), matching vanilla's
    /// non-stack show without pushing onto the full-screen stack. Returns whether `Screen::PopupLayer` was reopened.
    pub fn sync_tutorials_popup(&mut self, generation: u64) -> bool {
        if generation == self.tutorials_popup_generation {
            return false;
        }
        self.tutorials_popup_generation = generation;
        if !self.up(super::full_screen::Screen::PopupLayer) {
            self.full_screens.show(super::full_screen::Screen::PopupLayer);
            return true;
        }
        false
    }

    /// Enables each installed add-in matching a UID in `uids` (ASCII case-insensitively) and marks
    /// `add_ins_dirty` when `uids` is non-empty so the next module load rebuilds `Install` from `AddIns.xml`.
    pub fn enable_installed_add_ins(&mut self, uids: &[String]) {
        for uid in uids {
            if let Some(index) = self
                .content
                .installed
                .iter()
                .position(|entry| entry.uid.eq_ignore_ascii_case(uid))
            {
                self.content.set_add_in_enabled(index, true);
            }
        }
        if !uids.is_empty() {
            self.add_ins_dirty = true;
        }
    }
}

/// The Controls tab edits the live bindings until OK or Cancel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyEdit {
    Begin,
    /// SaveGroupToIni (0x005DE5B0) calls SaveKeyBindings (0x006EA970).
    Save,
    /// Vanilla's RevertAll (0x005E5F60) calls CopyTabFrom (0x005E49C0) and reloads
    /// bindings from disk. Cancel restores the opening bindings, including unsaved slots.
    Close,
    /// RestoreTabDefaults (0x005E5F40) calls ResetKeys (0x006EA9F0).
    Reset,
}

/// What `HandleMessage_ToggleMainInterfaceMessage` (0x00606720) calls on the GUI system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HudCall {
    /// Vtable slot 0x6C, `ShowHud` (0x00606CA0): `ShowScene` (slot 0x34) of 0x2F, 0x28, 0x1C, 0x2A, 0x2B, 0x29 and
    /// 0x2C.
    Show,
    /// Vtable slot 0x74, `HideHud` (0x00606D50): the context menu closed (slot 0xA4, 0x006108D0, `CloseScene(3)`), then
    /// `HideScene` (slot 0x3C, 0x006066F0, the scene's hide-keep, 0x00A55990) of the same seven.
    Hide,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::full_screen::Screen;

    /// GetValue 0x0051EC60 resolves a TokenPath. SplitText ignores empty segments (0x005C8070).
    #[test]
    fn token_paths_skip_empty_segments() {
        let tree = tests_support::tree();
        for path in [
            ".GUI.SelectedChar.Name",
            "GUI..SelectedChar.Name",
            "GUI.SelectedChar.Name.",
        ] {
            assert_eq!(tree.get(path).as_deref(), Some("Hero"), "{path}");
        }
    }

    /// The start menu shows `Client.VersionString` as it is: the exe's build number 13263 (0x33CF, 0x004DF4E0)
    /// formatted with "v%d" (0x00B00968) by `CClientExoApp::Initialize` (0x005DB7F0).
    #[test]
    fn the_version_string_is_the_build_number_after_a_v() {
        assert_eq!(Tree::default().get("Client.VersionString").as_deref(), Some("v13263"));
    }

    /// The interface key hides the main interface on its first press (the constructor leaves +0x1F8 at 1, 0x00613CD6)
    /// and shows it on the next; every press alternates, whatever the screens do.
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

    /// `GetShowBookBack` (0x00610B50) reads the attribute `SetShowBookBack` (0x0060B1A0) sets: true while a book screen
    /// is up in the game (a full-screen book screen or the loot panel's container), false with none, with a screen
    /// without the book bit, or outside the game; asking only reads.
    #[test]
    fn get_show_book_back_0x00610b50_is_true_while_a_book_screen_is_up() {
        let book = |front_end, screen: Screen, container: bool| {
            let mut tree = Tree {
                front_end,
                container: container.then(ContainerView::default),
                ..Default::default()
            };
            tree.full_screens.show_only(screen);
            let up = tree.book_up();
            assert_eq!(
                tree.get("GUI.ShowBookBack").as_deref(),
                Some(if up { "1" } else { "0" })
            );
            assert_eq!(tree.book_up(), up, "a second ask answers the same");
            up
        };
        for screen in [Screen::Journal, Screen::Inventory, Screen::WorldMap] {
            assert!(book(IN_GAME, screen, false), "{screen:?}");
            assert!(!book(0, screen, false), "{screen:?} outside the game");
        }
        assert!(
            book(IN_GAME, Screen::Inventory, true),
            "the loot panel is the inventory, a book screen"
        );
        assert!(
            !book(IN_GAME, Screen::None, true),
            "a container is no screen of its own"
        );
        assert!(!book(IN_GAME, Screen::None, false));
        assert!(!book(IN_GAME, Screen::MainMenu, false));
    }

    #[test]
    fn screen_new_game_0x3f_is_registered_and_visible_only_in_start_menu() {
        assert_eq!(Screen::NewGame.id(), 0x3F);
        assert_eq!(Screen::NewGame.name(), "NewGame");
        assert_eq!(Screen::NewGame.movie(), "newgame");
        assert_eq!(Screen::of_id(0x3F), Screen::NewGame);
        assert_eq!(Screen::named("NewGame"), Some(Screen::NewGame));
        assert_eq!(Screen::of_movie("newgame"), Screen::NewGame);

        let mut tree = Tree::default();
        assert_eq!(tree.front_end, 0);
        assert!(!tree.screen_open("newgame"), "hidden before push");

        assert!(tree.handle_message_push_gui_screen_message("NewGame"));
        assert!(tree.up(Screen::NewGame));
        assert!(tree.screen_open("newgame"), "visible in START_MENU when pushed");

        tree.front_end = IN_GAME;
        assert!(!tree.screen_open("newgame"), "hidden outside START_MENU");

        tree.front_end = 0;
        let mut world = crate::world::World::default();
        tree.handle_message_hide_gui_screen_message(&mut world, "NewGame");
        assert!(!tree.up(Screen::NewGame));
        assert!(!tree.screen_open("newgame"));
        assert!(tree.screen_open("startmenu2"), "start menu stays visible underneath");
    }

    #[test]
    fn client_module_info_list_count_fields_and_observer_trail() {
        let mut tree = Tree::default();
        assert_eq!(tree.count("Client.ModuleInfoList"), 0);
        assert_eq!(tree.get("Client.ModuleInfoList.0.Name"), None);

        tree.file_lists();
        let before = tree.trail("Client.ModuleInfoList");

        tree.module_infos = vec![
            ModuleInfo {
                name: "DAO_PRC_EP_1".into(),
                display_name: "Dragon Age: Awakening".into(),
                description: "Expansion campaign".into(),
            },
            ModuleInfo {
                name: "DAO_PRC_LEL".into(),
                display_name: "Leliana's Song".into(),
                description: "Prequel campaign".into(),
            },
        ];
        assert_eq!(tree.count("Client.ModuleInfoList"), 2);
        assert_eq!(
            tree.get("Client.ModuleInfoList.0.Name").as_deref(),
            Some("DAO_PRC_EP_1")
        );
        assert_eq!(
            tree.get("Client.ModuleInfoList.0.DisplayName").as_deref(),
            Some("Dragon Age: Awakening")
        );
        assert_eq!(
            tree.get("Client.ModuleInfoList.0.Description").as_deref(),
            Some("Expansion campaign")
        );
        assert_eq!(tree.get("Client.ModuleInfoList.1.Name").as_deref(), Some("DAO_PRC_LEL"));
        assert_eq!(tree.get("Client.ModuleInfoList.2.Name"), None);
        assert_eq!(tree.get("Client.ModuleInfoList.0.Unknown"), None);

        tree.file_lists();
        let after = tree.trail("Client.ModuleInfoList");
        assert_ne!(
            before, after,
            "changing module_infos must notify Client.ModuleInfoList observers"
        );
    }

    #[test]
    fn enable_installed_add_ins_matches_case_insensitively_and_marks_dirty_when_non_empty() {
        use paragon_formats::addins::AddInRecord;

        let mut tree = Tree::default();
        tree.content.refresh_offline(
            &[
                AddInRecord {
                    uid: "DAO_PRC_CP_2".into(),
                    title: "The Stone Prisoner".into(),
                    enabled: false,
                    ..Default::default()
                },
                AddInRecord {
                    uid: "DAO_PRC_LEL".into(),
                    title: "Leliana's Song".into(),
                    enabled: false,
                    ..Default::default()
                },
            ],
            &[],
        );

        tree.enable_installed_add_ins(&[]);
        assert!(!tree.add_ins_dirty);
        assert!(!tree.content.installed[0].status);
        assert!(!tree.content.installed[1].status);

        tree.enable_installed_add_ins(&["dao_prc_cp_2".into(), "UNKNOWN_UID".into()]);
        assert!(tree.add_ins_dirty);
        assert!(tree.content.installed[0].status);
        assert!(!tree.content.installed[1].status);
    }
}
