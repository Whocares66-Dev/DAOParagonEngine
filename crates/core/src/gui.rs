//! Script functions of the interface, sound and music, the world map, achievements and the
//! game's own meta state (dev/plan.md, workstream 3): messages on screen, the GUIs scripts open,
//! the level-up and party picker flags, the game mode, the clock.
//!
//! Paragon has no interface, sound, music, cutscenes, movies, world map, achievements or saves
//! yet. Their functions take their arguments and do nothing, and a getter answers "not shown,
//! not unlocked, nothing"; where a setter has a getter, the state is kept here so the two agree.
//! What a player would read on screen goes to the log, as `DEBUG_PrintToScreen` does.

pub mod chains;
mod console;
pub mod explore_actions;
pub mod explore_targeting;
pub mod floaty;
mod game_mode;
pub mod hero_stats;
pub mod levelup;
pub mod load_slot;
pub mod mode_effects;
pub mod panels;
pub mod paperdoll;
pub mod portrait;
pub mod quickbar;
pub mod scenes;
pub mod screens;
pub mod script_commands;
pub mod sound;
pub mod system;
pub mod target_cycle;
pub mod tree;
pub mod views;
use views::Invoke;
pub mod worldmap;

pub mod adjacent_character;
pub mod explore_drag_select;
pub mod explore_target_marker;
pub mod floaty_stats;
pub mod gift;
pub mod interface_queues;
#[cfg(test)]
mod tests;
pub mod tutorials;

pub use game_mode::{GameMode, ModeSlots, MovieMode};
use quickbar::Quickbar;
use sound::SoundRequest;
use std::collections::{HashMap, HashSet};

/// One element of the save record's story-so-far list (`SavegameStorySoFarEventList`, 0x424A), its fields as
/// `ForScript_LogStoryEvent` (0x00643BF0) sets them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoryEvent {
    /// The event id (field 0x424B, `SetUInt32` at 0x00643CA8).
    pub id: u32,
    /// The play time's whole seconds as `ForScript_GetPlayTime` (0x0069D340) answers it at the log (field 0x424C, 0x00643CBA).
    pub play_time: u32,
    /// The UTC time of the log, in seconds since 1970 (`_time64` at 0x00643C77; field 0x424D, `SetUInt64` at 0x00643CDC).
    pub logged_at: u64,
    /// The string (field 0x424E, `SetStringById` at 0x00643CEF): "" from a script (`LOGSTORYEVENT` 0x00666E13).
    pub text: String,
}

/// A script's message box (ShowPopup, 0x00663810), for the host's popup layer: its text, its popups.gda row (whose
/// Button1 to Button4 are its buttons' labels), its owner, and the input field. The host shows it and, on a press, sends
/// the module EVENT_TYPE_POPUP_RESULT (76): object 0 the owner, int 0 the row, int 1 the button (1 to 4), string 0 the
/// input field's text (module_core.nss and sp_module.nss read it so; module_core sends a row-1 result on to the owner).
#[derive(Clone, Debug, PartialEq)]
pub struct Popup {
    pub message: i32,
    pub kind: i32,
    pub owner: u32,
    pub input: bool,
    pub default_input: i32,
    /// A box with its one button's label and callback set by the engine rather than by a popups.gda row (`PopupData`'s
    /// first button string at +0x28 and the callback string at +0xC8: [`load_slot::failed_popup`]).
    pub notice: Option<Notice>,
    /// What the text's one `%ls` is filled with, for a box the engine words itself (`ECBase::ECString::Format` on the
    /// string's text, then `LocString::AssignText` on the box: [`load_slot::module_missing_popup`]); none for a plain string.
    pub argument: Option<String>,
}

impl Popup {
    /// The box's text from its string's text: the string as it is, or with its `%ls` filled by the argument
    /// (`ECBase::ECString::Format` with the one wide-string argument, as `LoadModule` 0x005D95C0 formats its box at
    /// 0x005DA3CF).
    pub fn text(&self, string: &str) -> String {
        match &self.argument {
            Some(argument) => string.replacen("%ls", argument, 1),
            None => string.to_owned(),
        }
    }
}

/// The one button of a box the engine builds itself: its label's string id and the message the button sends.
#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub label: i32,
    pub callback: String,
}

/// A request on the game-mode controller's stack (`GameModeRequest`, 16 bytes: the mode, the mode it was asked in, the
/// force, the mode's data; `GameModeController::SetGameMode` 0x006414A0). The request owns its one datum until the take
/// hands it to the mode (`AcceptData`, slot 0x14, in `TakeRequest` 0x00640C60) or drops it with the request.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModeRequest {
    pub mode: GameMode,
    pub force: bool,
    /// The mode's data (the request's +0xC, a `GameModeData`), none where the request carries none.
    pub data: Option<ModeData>,
}

/// What a request for a mode that takes data carries (`GameModeData` and its derived records). The front end's and the
/// loading mode's records are not here: their popup and load kind are still fields of the interface, so a request for
/// either is taken without a datum.
#[derive(Clone, Debug, PartialEq)]
pub enum ModeData {
    /// `GameModeCutsceneData` (made by 0x00692150): the cut's name and LoadCutscene's replacements, which the host plays.
    Cutscene {
        name: String,
        replacements: Vec<(String, u32)>,
    },
    /// `GameModeDialogData`: the conversation, which the host starts as the request is taken.
    Conversation(ConversationRequest),
}

impl GameMode {
    /// Whether a request for the mode must carry the datum this record models (slot 0x24, `TakesData`, asked in
    /// `TakeRequest` at 0x00640DA4): the conversation and the cutscene. The front end and the loading mode take data in
    /// the exe too; theirs is not in the request here ([`ModeData`]).
    pub fn takes_request_data(self) -> bool {
        matches!(self, GameMode::Dialog | GameMode::Cutscene)
    }
}

/// A conversation asked for: its owner, its other party (`Conversation::Open`'s second id, 0x007EF310: +0x2C), the owner's
/// tag, the conversation's file and whether it is forced (a slideshow's).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConversationRequest {
    pub owner: u32,
    pub other: u32,
    pub tag: String,
    pub file: String,
    pub forced: bool,
}

/// The party's "quest updated / quest completed" alert (`Party.Alerts` type 1) a plot flag's setting raised:
/// `PartyAlerts::AddJournalAlert` (0x00629CA0, called at 0x007600A0 and 0x007600F0 of `SetPlotFlag`). The host's interface
/// drops it in the loading mode (0x00629CAE, the mode read inside `SetPlotFlag`, so `mode` is the one when the flag was set)
/// and keeps one alert of the type, rewriting it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QuestNotice {
    pub resref: String,
    pub name: String,
    pub completed: bool,
    pub mode: GameMode,
}

/// The "new quest" banner (`Party.UberAlerts` type 1): `PartyAlerts::AddUberQuestAlert` (0x00628FE0, called at 0x0075FF59).
/// Queued in order, not deduplicated, not gated by the game mode.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QuestBanner {
    pub resref: String,
    pub name: String,
    pub priority: i32,
}

/// An alert a script command raised for the party's notifications (`Notifications`, party+0x330), in order, until the host's
/// interface takes it (`take_alert_requests`). The exe's callers of the alert functions (xrefs of 0x00629690, 0x00629870,
/// 0x006291C0): the gold commands, `SetNumTactics` and `AddAbility`. The offer (0x00629AB0, `OfferManager::Update`) and
/// connection-lost (0x00629B20, `GUILogin::OnLoginStatus`) alerts come from the online service, and the screenshot alert
/// (0x00629C20, `TakeScreenshot` 0x00653700) from the online AutoScreenshots option, both off in an offline install.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AlertRequest {
    /// `Notifications::AddMoney(amount)` (0x00629690): `AddGold` 0x0066AB30 (the amount given) and `SetGold` 0x0066AA00
    /// (the change), for a member of the active party, `bNotify` set and the amount not 0.
    Money(i32),
    /// `AddTacticsSlotAlert(creature, slots gained)` (0x00629870): `SetNumTactics` 0x0066D600 for a creature with tactics,
    /// `bSendNotification` set, when the count rose.
    TacticsSlots { creature: u32, gained: i32 },
    /// `AddUberAbilityAlert(creature, type, ability)` (0x006291C0): `AddAbility` 0x00669AB0 with its third argument set, for a
    /// creature in the party's pool, the ability's GUI record present (an abi_base row whose GUIType is not 12). The name's
    /// string reference (`Name`) and icon (`Icon`) are the record's (+0x1C8, +0xD0).
    UberAbility {
        creature: u32,
        ability: i32,
        kind: i32,
        name: i32,
        icon: String,
        /// The record's +0x68, the ability's `AbilityType` (`Find` 0x0062C730 reads its column first, 0x0062C833).
        ability_type: i32,
    },
    /// `ShowSpecUnlockedNotification` (722, `ForScript_ShowSpecUnlockedNotification` 0x00628E10: kind 11, the class row's
    /// name and icon) and `ShowAreaUnlockedNotification` (723, 0x00629360: kind 10, the area name and image as given): a
    /// new alert at the end of `UberAlerts`, no mode test, the uber list notified.
    UberNotification { kind: i32, text: String, icon: String },
}

/// What a script asked of the floaty layer, in order, for the host's layer (paragon's ui/floaty.rs) to take: the
/// script commands' halves that need no camera. What they need of the screen (the 50 m range, which object is in view)
/// the host's layer decides, as the exe's message handlers and layer do.
#[derive(Clone, Debug, PartialEq)]
pub enum FloatyRequest {
    /// `DisplayFloatyMessage` (744, 0x00662180): the object, the text, the style (`FLOATY_*`: 0 message, 1 hit, 2 critical
    /// hit, 3 ambient dialog, 4 description), the colour and the duration. The handler sends a `DisplayFloatyMessage`
    /// message (0x0064F5D0) to the object, which a creature (0x006A73E0) or a placeable (0x0074BE30) takes.
    Message {
        object: u32,
        text: String,
        style: i32,
        colour: u32,
        duration: f32,
    },
    /// `ShowFloatyIcon` (749, 0x00662DB0): a creature's one icon floaty replaced by the named one, removed by "".
    Icon { creature: u32, icon: String },
    /// `SignalDamage` (359, 0x00662310): a hostile's hurt a party member (`Effects_ApplyInstantEffectDamage`), both
    /// creatures (`GetCreatureById` 0x0066235B-0x0066236D); the off-screen arrow toward the damager is the layer's.
    Damage { damager: u32, target: u32 },
    /// `DisplayStatusMessage` (747, 0x006623E0 -> 0x0063C260): `FloatyLayer.DisplayStatusMessage(text, colour)`.
    Status { text: String, colour: u32 },
}

/// A row of the general scoreboard (`AddGeneralScoreboardEntry` 0x00663210, scene 0x18's entry of 0xD0 bytes).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScoreboardEntry {
    pub name: String,
    pub victories: i32,
    pub defeats: i32,
    pub fatalities: i32,
    pub qualified: bool,
    pub dead: bool,
}

/// A slot of the championship or tournament bracket (`SetChampionshipScoreboardEntry` 0x00663380,
/// `SetTournamentScoreboardEntry` 0x006634B0): the name, whether it won (championship) or was defeated (tournament), and
/// whether it is the player.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BracketEntry {
    pub name: String,
    pub flag: bool,
    pub is_player: bool,
}

/// How many GUI elements `HighlightGuiElement` can mark: the gui's `GuiHighlights` array (+0x1B4), which
/// `DragonAgeGUISystem::DragonAgeGUISystem` (0x00613B40) resizes to 0x20 and fills with as many `HighlightInfo`s; the
/// setter (0x0060EA60) bounds an index by the array's count.
pub const GUI_HIGHLIGHTS: usize = 0x20;
/// The championship bracket's slots (ids 0 to 30) and the tournament's (0 to 14).
pub const CHAMPIONSHIP_SLOTS: usize = 31;
pub const TOURNAMENT_SLOTS: usize = 15;

/// What the interface and the game's meta functions keep, in the world.
#[derive(Clone, Debug)]
pub struct Interface {
    /// The current mode (`SetGameMode`'s), [`GameMode::Explore`] at first.
    pub game_mode: GameMode,
    /// The creature `UpdateSelectedTargetMarker` (0x00712700) last marked as the party's common attack target, its static
    /// `s_markedTargetId` (0x00C06798); none for -1 ([`crate::gui::explore_target_marker::update_selected_target_marker`]).
    pub marked_target: Option<u32>,
    /// The object the explore mode last highlighted (`GameModeExplore` +0x6F0, -1 for none), which
    /// [`crate::input::pick::update_highlighted_object`] (0x0070D6E0) moves to the cursor object; an object since gone stays
    /// named here until another is highlighted.
    pub highlighted_object: Option<u32>,
    /// The mode the last switch left (the mode controller's +0x88), [`GameMode::Invalid`] before any.
    pub previous_game_mode: GameMode,
    /// The camera rig's behaviours are to be cleared (`CameraRig::ClearBehaviours` 0x006C4410): due from the start
    /// (`GameModeController::Initialize` 0x00641870 clears the rig) and after every switch into a mode (the call at
    /// 0x00641E7E, before the new mode's enter). The host, which holds the rig, takes it and clears
    /// ([`crate::camera::CameraRig::clear_behaviours`]).
    pub rig_cleared: bool,
    /// The movies a script queued (PlayMovie), in order, which the host plays and takes.
    pub movies: Vec<String>,
    /// `SetTrainingMode`'s mode, 0 for off.
    pub training_mode: i32,
    /// The save proxy's saving flag (`SaveLoadProxy` +0x58): what the last mode entered that says so set (`screens::mode_saving`,
    /// `GameMode::Enter` 0x00694AE0). True at first, in the explore mode. [`crate::game_modes::screens::saving_enabled`] answers from it.
    pub saving_flag: bool,
    /// How many modes have been entered (`GameMode::Enter` 0x00694AE0, once for each enter the switch makes, the same mode
    /// forced again included). Each enter seeds the mode's idle cursor (its +0x74 idle time and +0x78, +0x7C pointer at
    /// 0x00694BE0 and 0x00694C02), which the host's [`crate::input::cursor::Idle`] reseeds by when this changes.
    pub mode_entries: u32,
    /// The options' `CompletedTraining` (ClientOptions +0x1C8): bit n - 1 set once session n has been begun and left. Kept in
    /// the options, not the save; the host may load and keep it.
    pub completed_training: u32,
    /// The plot `SetStoryPlot` named the story's, empty for none.
    pub story_plot: String,
    /// The story text (`Journal::SetStoryText` 0x006EAF40, the journal text of the last flag set of the story plot): a talk-table
    /// string id, `u32::MAX` for none. A save's record shows it.
    pub story_text: u32,
    /// The highest level a creature reaches (`GetMaxLevel`). The exe reads it off the module
    /// (+0xC4); the campaign's 25 until the host gives the module's own.
    pub max_level: i32,
    /// The party picker's `PP_GUI_STATUS_*`, 0 at first.
    pub party_picker: i32,
    /// The GUI scenes shown (the scene's shown byte, +0xBC), by `GUI_*` id: what `gui_opened` raises
    /// EVENT_TYPE_GUI_OPENED once for, and `gui_closed` lets go.
    pub gui_shown: HashSet<i32>,
    /// The game's time scale (a deathblow's slow motion; core's `time_scale`, `CClientExoApp` +0x2BC).
    pub time_scale: crate::app::time_scale::TimeScale,
    /// The animation manager's pause byte (`AnimationManager` +0x94): the clocks' changes handed on, and character creation's
    /// unpause (`crate::app::time_scale::AnimationPause`).
    pub animation_pause: crate::app::time_scale::AnimationPause,
    /// The explore camera's follow list (`CameraControllerBase` +0x30, `SetObjectFollowed` 0x007EED00: an id pushed on, every
    /// entry of it taken off): the deathblows' at a placement (combat/deathblow.rs), and the holder of an effect whose row has
    /// CameraFollow, put on by its apply (0x007A0ED7) and taken off by its removal (0x007A0947, effects/apply.rs).
    pub camera_followed: Vec<u32>,
    /// Party members flagged able to level up, and each one's auto level-up setting.
    pub can_level_up: HashSet<u32>,
    pub auto_level_up: HashMap<u32, i32>,
    /// The members `GameModeExplore::Enter` (0x0070E820) found to auto level up (`AutoLevelUpParty` 0x0070D760), for the host to send
    /// the level-up event 56 to.
    pub auto_level_requests: Vec<u32>,
    /// A script's request for a target (`RequestTarget`), for the host to begin the aim from: [`explore_targeting::ScriptTarget`].
    pub target_request: Option<explore_targeting::ScriptTarget>,
    /// The journal's plot destinations (`Journal+0x118`, exe 0x006F58E0): the tag of each object the map points to and the
    /// GUIDs (as the plots' files give them, `Plots::GetPlotGuid` 0x0075C390) of the plots naming it, in the order they were
    /// added. A plot flag's setting adds a tag of its
    /// PlotAssistList (13019) or, for one that advances the plot, removes it (0x0075F7E0, 0x006F6130).
    pub plot_destinations: Vec<(String, Vec<String>)>,
    /// What the party has explored of each area, by its tag in lower case: the bits of the 6 m cells over the area's map
    /// rectangle (the exe's grid at `CCArea+0x4F8`, saved as SavegameAreaMap 16016; paragon's fog.rs says how it is laid).
    pub explored: HashMap<String, Vec<u8>>,
    /// The pairs of area tags `LinkAreaMiniMaps` joined: their explored ground is shared when either is loaded.
    pub minimap_links: Vec<(String, String)>,
    /// Each creature's quickbars (the stats' party data, `CCCreatureStats`+0x1B4, made when the creature joins the pool),
    /// by creature.
    pub quickbars: HashMap<u32, Quickbar>,
    /// Each creature's quickbar cursor (`CCCreatureStats`+0x1BC): the position in its current bar of the slot the next
    /// `UpdateQuickbarUsable` (0x0071D4A0) refreshes. Kept apart from the bars, as the stats keep it, so a creature with
    /// no bars yet counts its calls as the exe's does.
    pub quickbar_cursor: HashMap<u32, u32>,
    /// The interface's selected character (the GUI system's +0x15C attribute, `SetSelectedChar` 0x0060C830): the
    /// screens' creature, which the host sets; none where it has not. `UpdateQuickbarUsable` refreshes its bar besides
    /// the controlled creature's (0x0071D50F).
    pub selected_char: Option<u32>,
    /// The world map: its maps and pins, GUI status and travel (worldmap.rs).
    pub world_map: crate::gui::worldmap::WorldMap,
    /// Achievements unlocked, by id and by name, and the counts scripts added to.
    pub achievements: HashSet<i32>,
    pub achievement_names: HashSet<String>,
    pub achievement_counts: HashMap<i32, i32>,
    /// Objects given a name from the talk table (`SetLocName`), by string id.
    pub names: HashMap<u32, i32>,
    /// Whether a cheat was used, the game's completion (0 to 100) and whether it is paused.
    pub cheat_used: bool,
    pub completion: f32,
    /// The sky parameters scripts set on the controlled creature's area (`SetAtmosphere` 0x00664A10 by parameter id,
    /// `SetAtmosphereRGB` 0x00664D60 by colour id, the sun's and the clouds' as the SetAtmosphere ids of their floats), in the order first set; `ResetAtmosphere` (0x00664E80) empties it. The host
    /// writes them over the area's live sky block (`Sky.h` offsets, the block's changed flag at +0x84).
    pub atmosphere: Vec<(i32, [f32; 3])>,
    /// The scoreboards the scripts fill for the host's screens: the general list (appended), the championship and the
    /// tournament brackets (fixed slots).
    pub general_scoreboard: Vec<ScoreboardEntry>,
    pub championship_scoreboard: Vec<BracketEntry>,
    pub tournament_scoreboard: Vec<BracketEntry>,
    /// The GUI elements `HighlightGuiElement` marked, with its argument; only a training step or mode change clears them.
    pub gui_highlights: [Option<i32>; GUI_HIGHLIGHTS],
    /// The story-so-far events `LogStoryEvent` (0x00666DA0) appended to the save record's `SavegameStorySoFarEventList`
    /// (16970), in order, each as `ForScript_LogStoryEvent` (0x00643BF0) fills it; the host writes them with the save.
    pub story_events: Vec<StoryEvent>,
    /// The areas whose explored map `RevealCurrentMap` (0x00665030) filled; the host fills the bitmap (every byte 0xFF).
    pub revealed_maps: Vec<u32>,
    /// The post-processing effects scripts drive (`FB_SetEffectResource` 0x00651880: effect, resource, value;
    /// `FB_SetEffectEnabled` 0x006519B0: effect, on), in order, for the renderer to apply and take.
    pub fb_effect_resources: Vec<(String, String, f32)>,
    pub fb_effect_enabled: Vec<(String, bool)>,
    /// The client options the getters read (`ClientOptions` 0x00C32938; the host sets them from DragonAge.ini): AutoPauseCombat
    /// (+0xB8), ShowSpecialMoveFloaties (+0xF8) and the plot assist level (+0xA8, GAME_PLOT_ASSIST_*).
    pub auto_pause_combat: bool,
    /// The option byte `GameModeExplore::BeginTargeting` (0x0070BA30, 0x0070BA69) reads through `Stub::GetByte_0xC` at
    /// `ClientOptions` +0x614: set, an ability's order shows "Target Required" and begins no aim. The host keeps it off
    /// (the default) until a reading finds the ini key that sets it (#169).
    pub target_required: bool,
    pub show_special_move_floaties: bool,
    pub plot_assist: i32,
    /// The sound functions' requests to the host's audio, in order, until the host takes them.
    /// A soundset line (`SoundRequest::SoundSet`) is chosen by the host as the exe's backend does
    /// (0x006B5740, sounds.md): COMBAT DEATH (18) forced, any other not while the creature speaks;
    /// the creature's soundset's `sst_<name>` Count by entry and `sse_<name>` StrID at row
    /// entry*100 + variation, a shuffle bag per soundset and entry when Count > 1; the probability
    /// the override where not 0, else ss_types' Probability (times ss_probabilitymodif's at the
    /// Count where BUseProbablityModifier is set), played when at least (rand(100) + 1) / 100.
    pub sounds: Vec<SoundRequest>,
    /// The floaty layer's requests, in order, until the host takes them ([`FloatyRequest`]).
    pub floaties: Vec<FloatyRequest>,
    /// The `InvokeCallbackMessage`s the scripts sent into a movie (`DisplayPortraitMessage`: "Portraits",
    /// `SharedLibrary.Portrait.DisplayPortraitMessage`), in order, until the host hands them to the movie's player.
    pub movie_calls: Vec<Invoke>,
    /// The creatures whose portrait `CCCreature::UpdatePortrait` (0x006AE2D0) renders again, which renders on every call
    /// (`PortraitRenderer::Render(1, 1, 1)` at 0x006AE347, no test of a change), in order, until the host's portrait studio
    /// takes them.
    pub portraits_to_render: Vec<u32>,
    /// The store OpenStore last opened, for the host's store GUI (the full-screen GUI `Store`).
    pub store: Option<u32>,
    /// The crafting skill ShowCraftingGUI asked the crafting screen for (the scene's `Skill`, +0xC0), until the host
    /// opens it (crafting.rs).
    pub crafting: Option<i32>,
    /// The container OpenInventory last opened, for the host's loot panel (the inventory movie's container view); the host
    /// closes it (the panel's Close). Any object with an inventory: a placeable, a creature or a store (0x0065FA40).
    pub open_container: Option<u32>,
    /// The `canAdd` byte of OpenInventory's `GUI::ShowContainerGUIMessage` (bCanAddItems != 0), which the inventory scene
    /// hands its container panel (0x0060C670 -> scene 8's +0x24C, vtable +0x54); read with `open_container`.
    pub open_container_can_add: bool,
    /// The event `PlayOpenContainerSound` (0x0074C2B0) starts when the container panel opens on a placeable (placeable_types'
    /// `OpenContainerSound`): a plain event played without a position, until the host takes it.
    pub open_container_sound: Option<String>,
    /// OpenItemUpgradeGUI asked for the full-screen GUI `ItemUpgrade` (scene 0x25, the runes), until the host opens it
    /// (0x0065AC40). The item and creature shown are the screen's own choice.
    pub item_upgrade_asked: bool,
    /// OpenFadeMap asked for the full-screen GUI `FadeMap` (scene 0x1F), until the host opens it (0x00665010 ->
    /// 0x007000A0). No script command closes it.
    pub fade_map_asked: bool,
    /// BeginSlideshow's conversation (its name cut at the first '.'), until the host plays it: a conversation with no
    /// participants, built forced (0x0068CEE0(-1, -1, name, 1)), in game mode 4 even from an ambient line; one that
    /// cannot be built (no such conversation) is dropped and nothing happens (0x0065DC30).
    pub slideshow: Option<String>,
    /// SetPartyPickerStage's area (the party picker's stage, `.are` added) and table: the module's
    /// +0x350 and +0x36C, `char_stage` and `partypicker` at first.
    pub party_picker_area: String,
    pub party_picker_table: String,
    /// SetLoadHint's hint (default table 206, `loadhints`) as the exe keeps it: the row's `StrRef`, found at the call
    /// (0x00660F8A, 0x00660FA6); a table, row or cell not found leaves the earlier hint as it was (the function returns
    /// before `ForScript_SetLoadHint`). The loading screen shows its text with the next load.
    pub load_hint: Option<u32>,
    /// SetZoomLevel's value for the explore camera's pending zoom (0x00666790, the controller's +0x50), until the host's
    /// camera takes it.
    pub camera_zoom: Option<f32>,
    /// The game's difficulty option (`GameOptions.DifficultyLevel`, 0 casual to 3 nightmare), which the host sets from its options;
    /// `GetGameDifficulty` answers it.
    pub game_difficulty: i32,
    /// The gore option (`GameOptions.ShowGore`, the ClientOptions byte at +0x88, read by `ForScript_GetCreatureGoreLevel`
    /// 0x0065D5D0's helper 0x00838210): with it off the creature's gore level answers 0.0, to the scripts and to the model's
    /// threshold alike. The host sets it from its options; on by default, as the game's.
    pub show_gore: bool,
    /// The loot shimmer option (`GameOptions.LootShimmer`, the ClientOptions byte at +0x1D8+0xC, read at 0x007A01CD by
    /// `EffectsManager::ApplyEffectType2` 0x007A01A0): with it off a type 2 effect starts no visual. The host sets it from
    /// its options; on by default.
    pub loot_shimmer: bool,
    /// The graphics detail option (`VideoOptions.GraphicsDetailLevel`, the ClientOptions attribute at +0x4F0 that
    /// `GetGraphicsDetailLevel`, 0x00654CE0, answers; DAOLib dev/script_commands/actionsys.md), which the host sets from its
    /// options. `_EffectDOT` (effect_dot2_h.nss:154) puts a damage over time's crust (fire's 10) in its EFFECT_INTEGER_VFX
    /// only above 0. Until the host sets it, 3, the game's highest ([I]: CClientOptions' own default is not read).
    pub graphics_detail_level: i32,
    /// How far from the camera a creature is shown (`g_creatureShowDistance`, 0x00BFD440), which `SetGraphicsDetailLevel`
    /// (0x00458EB0, the store at 0x00459042) writes for the level it applies ([`crate::world::objects::scene::creature_show_distance`]);
    /// the host sets it from the level applied. Until then, the highest level's.
    pub creature_show_distance: f32,
    /// StartCharGen's creature and mode (0 creation, 1 level-up), for the host's screen: creation's is the creation screen
    /// over its stage, which the host opens and takes.
    pub start_chargen: Option<(u32, i32)>,
    /// The creation screen's `ImportEnabled` attribute (GUICharGen +0xC8, which the movie reads to show its import button):
    /// StartCharGen's bImportEnabled, set in creation mode only (0x0066B0E0 stores it through the screen's vtable +0x54 when
    /// nMode is 0). False until a script asks.
    pub chargen_import_enabled: bool,
    /// The message boxes scripts asked for (ShowPopup), in order, until the host shows them: one at a time, a box asked for
    /// in a conversation held until it ends (DAOLib src/dao/Gui.cpp, seen in play).
    pub popups: Vec<Popup>,
    /// SetDeathHint's hint (205 `deathhints` unless given; player_core gives 272, `deathhintsrandom`): the row's StrRef,
    /// found at the call and stored in `GUIDeath.DeathHint` only when it is found (0x00660E6A, 0x00660E86: else the
    /// earlier hint stays; DAOLib dev/script_commands/spells_combat.md). The death screen shows its text.
    pub death_hint: Option<u32>,
    /// The party's CapturedOnDeath, which ShowDeathScreen sets: the death screen shows its "captured" page.
    pub captured_on_death: bool,
    /// The approval notices AdjustFollowerApproval(bNotify) queued for a pool member (party+0x330's type 8, the floating
    /// "approval changed" text): the follower and the amount, one per call in order, until the host's interface takes them
    /// into `Alerts::add_approval_change` (0x006298F0).
    pub approval_notices: Vec<(u32, i32)>,
    /// The level-up alerts `UpdateCanLevelUp` raised (`Notifications::SetLevelUp` 0x00629770, the party's alert type 4): the
    /// creature and whether its mark is set (a flag that came on for a member of the active party), in order, until the host's
    /// interface takes them (`take_level_up_notices`).
    pub level_up_notices: Vec<(u32, bool)>,
    /// The alerts script commands raised, in order, until the host's interface takes them (`take_alert_requests`).
    pub alert_requests: Vec<AlertRequest>,
    /// The party's "Items received" alert (`Party.Alerts`' type 3, notifications.gfx's ALERT_ITEMS): raised by an item
    /// added to the party's inventory outside the loading mode and without the global flags 0x2 and 0x4 (`CCParty`'s
    /// OnItemAdded 0x006313A0, then 0x00629620), at most one at a time (0x00628500(3)); until the host's
    /// interface takes it (`take_items_alert`).
    pub items_alert: bool,
    /// The quest alerts `SetPlotFlag` raised (`journal_flag`), in order, until the host's interface takes them.
    pub quest_notices: Vec<QuestNotice>,
    /// The new-quest banners `SetPlotFlag` raised, in order, until the host's interface takes them.
    pub quest_banners: std::collections::VecDeque<QuestBanner>,
    /// The tutorials' control (+0x498 of the module): the pages waiting, `Tutorials.Enabled`, the pause (tutorials.rs).
    pub tutorials: crate::gui::tutorials::TutorialControl,
    /// The screen's colour fade and the explore mode's fade-out of it (mode_effects.rs).
    pub color_fade: mode_effects::ColorFade,
    /// The standing base mode: the last request for Explore, Combat, Dead, FlyCam or Fixed, which the controller's base slot
    /// (+0x8C) keeps and does not clear when taken (DAOLib dev/TURN_BASED.md). `GameModeGUI`'s leave goes back to it.
    pub base_mode: GameMode,
    /// The base slot's force word (+0x94, `GameModeController::SetGameMode` 0x006414A0 files it with the request): a forced
    /// request for the mode already current is still taken; zeroed once the slot's request is taken (0x00641EB7).
    pub base_force: bool,
    /// A request waits in the base slot (filed by [`Interface::set_game_mode`], not yet taken). The exe's slot is never
    /// cleared and always equals the current base mode once taken; this marks the one the per-frame take has yet to act on.
    pub base_pending: bool,
    /// The movie mode's data (`GameModeMovie`): its not-finished byte (+0x84, [`MovieMode::active`]) is set by `ForScript_PlayMovie`
    /// after it files the mode (0x006DC713), clear from the constructor (0x006DC602) and cleared by `Finish` (0x006DC0F9,
    /// [`MovieMode::finish`]); `IsFinished` (0x006DC3A0, slot 11) reads it clear as finished.
    pub movie: MovieMode,
    /// The party picker mode's finished byte (`GameModePartyPicker` +0x98): clear as the mode is entered, set when its closing step
    /// ends (`PartyPickerPhase::update`), which `IsFinished` (0x0076AAB0, slot 11) answers by; the picker is no base mode and not
    /// interruptible, so the controller's take waits for it ([`Self::takes_request_now`]).
    pub picker_finished: bool,
    /// Character creation's data (`GameModeCharGen`): its level-up byte (+0x84) is StartCharGen's (0x0066B377); its finished byte
    /// (+0x86) is cleared by the mode's enter (0x00719540, [`crate::world::World::switch_game_mode`]) and set by the full screen's finish
    /// ([`Self::finish_chargen`]); `IsFinished` (0x00719250, slot 11) and `IsInterruptible` (0x00719260, slot 12) answer by it
    /// ([`mode_effects::CharGenMode::is_interruptible`]).
    pub chargen: crate::gui::mode_effects::CharGenMode,
    /// The controller's stack of requests (+0x9C), first in first out (0x00641220 inserts at the front, the take reads the
    /// back, 0x00640AB0/0x00640D0F): a stack mode's request and its force, waiting while the current mode takes none (a
    /// script's cutscene: `World::switch_mode`). Taken before the base slot when the mode is left.
    pub mode_requests: std::collections::VecDeque<ModeRequest>,
    /// Whether the game was already paused when `GameModeGUI` was entered (the mode's +0x94, 0x00718870): its leave unpauses
    /// only if it was not (0x007189A4).
    pub gui_was_paused: bool,
    /// Whether the game was paused as the party picker's scene was shown (`GUIPartyPicker` +0xC0, its `OnShow` 0x0072B5B0 reads
    /// the application's pause byte, +0xD8, into it), which its `Close` 0x0072B550 puts back. A training session ended in the
    /// picker's mode clears it (`ForScript_SetTrainingMode` 0x00692E90, at 0x0069312F).
    pub picker_was_paused: bool,
    /// DoAutoSave (513) asked for an autosave: the engine's `SaveGameMessage` (slot -1, kind 1) sent to the save proxy, which the
    /// host answers once (the options' `AutoSave` setting is the host's: the handler tests it before sending).
    pub autosave_asked: bool,
    /// SaveGamePostCampaign (832, 0x00660BE0) sent the save proxy a `SaveGameMessage` of slot -1 and kind 3 (the
    /// post-campaign save); the host answers it once (`take_post_campaign_save`). The proxy's handler (0x006D1C60) takes kind 3
    /// whatever the controller says (`save_allowed`), and goes on only where the post-campaign list's attribute (+0x9c,
    /// `RefreshSaves` 0x006D1160) is 1 and a game runs.
    pub post_campaign_save_asked: bool,
    /// The kind of the loading request the loading mode (GM_LOADING, 9) runs, which is also its state: 2 a saved game's
    /// load, 3 saving, 7 an area transition or character creation's end, 8 a new game (`GameModeLoadingData`, DAOLib
    /// dev/LOAD_EVENTS.md "A request's kind"); 0 for none. DoAutoSave's gate reads it ([`may_autosave`]).
    pub loading_kind: i32,
    /// Whether the kind that chose the load's screen had `SetLoadKind` (0x006C63F0) call `UseWorldMapAsScreen` (0x006C6060): the
    /// kinds 4, 5 and 7 do, the kinds 2, 3 and 8 set their own screen instead. The area load steps' kind (6) leaves it as it was,
    /// its case touching no screen, so a transition's world map stays the screen through its load events. Set by
    /// [`crate::world::World::set_load_kind`]; the host's load screen tests the world map's scene and travel against it.
    pub loading_world_map_asked: bool,
    /// The loading mode's LOD gate (`GameModeLoading` +0x14B, `ShouldUpdateLod` 0x006C58E0, DAOLib dev/LOAD_EVENTS.md): clear on
    /// the mode's enter (0x006C5953), set by `Worker` (0x006C65C6), by `UpdateLightLoading` after `PlaceParty` (0x006C8650) and by
    /// `AreaLoadSteps` while the area's chunks are waited for (0x006C9199). While clear, the mode's frame tail runs no
    /// `LodManager::Update`, so no object gets a LOD band. See [`crate::world::World::set_loading_lod`].
    pub loading_lod: bool,
    /// The loading mode's small answers (`IsFinished` 0x006C51E0, `IsInterruptible` 0x006C58C0), which the controller's take reads
    /// ([`crate::world::World::mode_request_waits`]): the load is under way from [`crate::world::World::begin_loading`] until the host's forced
    /// base request ends it.
    pub loading: crate::gui::mode_effects::LoadingFlags,
    /// The loading state's error code (the dword at +0 of the state `GameModeLoading` +0x130 points to): 0 for none, the
    /// failure's code once `GameModeLoading::FailLoad` (0x006C5A60) has stored it (0x006C5B3D,
    /// [`crate::world::World::fail_load`]); `GameModeLoadingState::Begin` (0x006C50B0) clears it with the state's other fields
    /// ([`crate::world::World::begin_loading`]).
    pub loading_error: i32,
    /// ShowStartMenu's flag on the music object (`[soundmgr+0x120]`+0x94, written at 0x0066A61D): "end-of-game credits",
    /// set to bShowCredits. The credits' start (0x005BBA20) then plays `music/_EndOfGameCredits`, and their end
    /// (0x005BBB00) puts `music/_menu` back and clears it (DAOLib dev/script_commands/game_modes.md). The host's music
    /// reads it.
    pub end_credits_music: bool,
    /// The GUI scene ShowStartMenu's `GameModePregameData` (+4) has the pregame mode push: 62 (the credits) with
    /// bShowCredits, else -1 for none (0x005DD310). The host's pregame mode takes it.
    pub pregame_scene: i32,
    /// The module's name `ReturnToStartMenu` (0x005DD310) looks for its own credits under with bShowCredits
    /// (`GetModule` at 0x005DD442, `ForScript_GetName` at 0x005DD452), taken before the pregame mode's enter unloads the
    /// module: none without credits or without a module. The host's enter names the credits file by it
    /// ([`crate::gui::mode_effects::return_to_start_menu_credits_name`]).
    pub pregame_credits_module: Option<String>,
    /// The message box the pregame data (+8) has the pregame mode show as it is entered (`GameModePregame::Enter`
    /// 0x0064CB50, `ShowPopup` at 0x0064CCC4): a failed load's ([`crate::world::World::fail_load`]), none otherwise.
    pub pregame_popup: Option<Popup>,
    /// The save the app last loaded by slot (`CClientExoApp` +0x234 the character, +0x250 the slot, +0x254 the kind), none
    /// loaded as zero and an empty character ([`load_slot`]).
    pub loaded_slot: load_slot::LoadedSlot,
    /// The HUD's seven scenes as the last mode switch left them ([`Interface::on_game_mode_changed`]); the Escape menu's show
    /// hides them whatever the switch left (`GUIMainMenu::OnShow` 0x0072E130 → `HideHud`).
    pub hud: views::Hud,
    /// The HUD's seven scenes closed by the last mode switch (`CloseHud` 0x00606CF0, which closes 0x2F, the floaty layer, among
    /// them by slot 0x38): their movies are gone until the HUD is shown again. A hide (`HideHud` 0x00606D50) leaves it clear,
    /// the movies kept.
    pub hud_closed: bool,
    /// `IsFullScreenPanelShown` (0x00606DB0) and the GUI system's box byte (+0x1FA), as the host's screens last stood: what
    /// `OnGameModeChanged` asks of them. The host reports them; the switch reads them.
    pub full_screen_panel: bool,
    pub popup_up: bool,
}

/// The colour (deep pink) `GameModeExplore::BeginTargeting` gives its "Target Required" status message (0x0070BA30).
pub const TARGET_REQUIRED_COLOUR: u32 = 0x00ff_1493;

impl Interface {
    /// `DragonAgeGUISystem::OnGameModeChanged` (0x0060BC60): the HUD for the mode just entered. `GameModeController::SwitchMode`
    /// (0x00641D30) calls the GUI system at the switch itself, after the new mode's enter, so the HUD is closed before the new
    /// mode's first event runs (a load's POSTLOADEXIT, which the loading mode runs and leaves within one frame);
    /// `SetTrainingMode` (0x00692E90) calls it after every change too (0x0069316A).
    pub fn on_game_mode_changed(&mut self) {
        self.hud = views::hud_on_mode(self.game_mode, self.full_screen_panel, self.popup_up, self.loading_kind);
        self.hud_closed = views::hud_closed_on_mode(self.game_mode, self.hud);
    }

    /// `GUIMainMenu::OnShow` (0x0072E130) → `HideHud` (0x00606D50): the Escape menu's show hides the HUD whatever the last
    /// switch left, the movies kept; nothing undoes that until the next switch.
    pub fn hide_hud(&mut self) {
        self.hud = views::Hud::Down;
        self.hud_closed = false;
    }

    /// `GUISystem::DisplayStatusMessage` (0x005239D0, slot 0x5C of the GUI system at `ClientExoApp`+0x158, which the script
    /// command 747 calls too, at 0x00662482): the floaty layer's status line. `GUIFloatyLayer::DisplayStatusMessage` (0x0063C260)
    /// invokes the movie only if `ScaleformManager::FindMovie` (0x00511730, the loaded movies' set) finds the floaty layer's
    /// (0x0063C26E); with the HUD closed ([`Interface::hud_closed`]) there is none, and the line is lost, not kept for later:
    /// area_core's line of the area's name at every load's POSTLOADEXIT (event 39, in the loading mode) is never seen.
    pub fn display_status_message(&mut self, text: &str, colour: u32) {
        if self.hud_closed {
            return;
        }
        self.floaties.push(FloatyRequest::Status {
            text: text.to_owned(),
            colour,
        });
    }

    /// The head of `GameModeExplore::BeginTargeting` (0x0070BA30): with the option at `ClientOptions` +0x614 set
    /// ([`Interface::target_required`], 0x0070BA69) it shows "Target Required" and returns without beginning the aim;
    /// whether it did.
    pub fn refuses_targeting(&mut self) -> bool {
        if self.target_required {
            self.display_status_message("Target Required", TARGET_REQUIRED_COLOUR);
        }
        self.target_required
    }

    /// The achievements held, sorted so a profile written of them is the same for the same state: the names unlocked
    /// (`UnlockAchievement`, `HasAchievement`), the rows unlocked by id (`UnlockAchievementByID`, `GetHasAchievementByID`) and
    /// each row's count (`IncrementAchievementCountByID`, `GetAchievementCountByID`).
    pub fn achievements_sorted(&self) -> (Vec<String>, Vec<i32>, Vec<(i32, i32)>) {
        let mut names: Vec<String> = self.achievement_names.iter().cloned().collect();
        let mut ids: Vec<i32> = self.achievements.iter().copied().collect();
        let mut counts: Vec<(i32, i32)> = self.achievement_counts.iter().map(|(k, v)| (*k, *v)).collect();
        names.sort();
        ids.sort_unstable();
        counts.sort_unstable();
        (names, ids, counts)
    }

    /// The achievements a profile holds: the sets become the profile's, not added to, so an achievement the original's profile
    /// gave and the profile does not have is not kept (the profile was written from a world that began with them).
    pub fn set_achievements(&mut self, names: &[String], ids: &[i32], counts: &[(i32, i32)]) {
        self.achievement_names = names.iter().cloned().collect();
        self.achievements = ids.iter().copied().collect();
        self.achievement_counts = counts.iter().copied().collect();
    }

    /// `OnlineFeatures::HasAchievementByName` (0x0047A610): the unlocked byte (+0x10C, 0x0047A6D4) of the first record,
    /// walked from index 0 up, whose name is the string exactly (`std::operator==` 0x004C0DE0, the same walk as
    /// `UnlockAchievementByName`'s, `script_commands::achievement_id`); so of equal names the smallest id's, and a name no
    /// record has, or no records at all (0x0047A628), is false. With no tables the names alone are asked.
    pub fn has_achievement_by_name(&self, data: Option<&dyn crate::world::game::Data>, name: &str) -> bool {
        match data {
            None => self.achievement_names.contains(name),
            Some(d) => script_commands::achievement_id(d, name).is_some_and(|id| self.achievements.contains(&id)),
        }
    }

    /// One achievement record unlocked by its row and its name (`UnlockAchievementByIndex` 0x0047DAC0 sets the record's
    /// +0x10C, which `GetHasAchievementByID` and `GetHasAchievement` both read); whether it was not yet unlocked.
    pub fn unlock_achievement(&mut self, id: i32, name: String) -> bool {
        self.achievement_names.insert(name);
        self.achievements.insert(id)
    }

    /// `GameModeController::SetGameMode` (0x006414A0) files a request and switches nothing: -1 goes to the base slot's store
    /// and waits for nothing (0x0064165A, DAOLib dev/script_commands/game_modes.md), a base mode replaces what the base slot
    /// held (its force with it) and turns saving off at once when the mode does (0x006416B6: combat, dead), any other mode goes
    /// on the stack, first in first out. [`crate::world::World`]'s per-frame take (`GameModeController::Update` 0x00641F90 ->
    /// `SwitchMode` 0x00641D30) takes it when [`GameMode::take_request`] lets it.
    pub fn set_game_mode(&mut self, mode: GameMode, force: bool) {
        if mode == GameMode::Invalid {
            // The base slot's store takes the request whole, its force word too (`MOV [ESI + 0x94], ECX` at 0x00641672).
            self.base_mode = mode;
            self.base_force = force;
            return;
        }
        if mode.is_base() {
            self.base_mode = mode;
            self.base_force = force;
            self.base_pending = true;
            if crate::game_modes::screens::mode_saving(mode) == Some(false) {
                self.saving_flag = false;
            }
            return;
        }
        self.mode_requests.push_back(ModeRequest {
            mode,
            force,
            data: None,
        });
    }

    /// The party picker's closing step has ended (`GameModePartyPicker::Update` 0x0076C720 sets +0x98, so `IsFinished` 0x0076AAB0
    /// answers true): the controller's update takes the stack first, then falls back to the standing base slot, as at a cut's end
    /// (`TakeRequest` 0x00640C60; DAOLib dev/CUTSCENES.md "Who takes it"). A no-op in any other mode.
    pub fn finish_party_picker(&mut self) {
        if self.game_mode == GameMode::PartyPicker {
            self.picker_finished = true;
            self.base_pending = true;
        }
    }

    /// `ForScript_PlayMovie`'s request (0x006DC680): mode 10 filed unforced (the CALL at 0x006DC6D0), the movie's ducking event
    /// played (`ForScript_PlaySound("audio_categories/ducking/OnMovie", 0, 0, 0)`, the CALL at 0x006DC6FD), then the
    /// not-finished byte set (0x006DC713). The name's queueing (`QueueMovie` 0x006DC660, before all of it) is the caller's.
    /// Left: the no-movies byte (+0x99, the `JNZ` at 0x006DC6AD past all of it), which only the mode's constructor writes, from
    /// ClientOptions+0x6C4 (0x006DC62D), an offset no other code of the exe names: no ini key is known to set it. The
    /// path's wstring (0x004C2480, 0x004C0DB0) and `SoundManager::Get` (0x005B9020) are the exe's plumbing: the host's
    /// mixer takes the request from `sounds`.
    pub fn play_movie(&mut self) {
        self.set_game_mode(GameMode::Movie, false); // CALL 0x006DC6D0
        self.sounds.push(SoundRequest::Engine(crate::audio::ducking::ON_MOVIE)); // CALL 0x005BC7F0 at 0x006DC6FD
        self.movie.active = true; // MOV byte ptr [ESI + 0x84], 1 at 0x006DC713
    }

    /// `GUI::DragonAgeGUISystem::FinishFullScreenGUIForMode` (0x0060B200), character creation's branch, which the full screen's
    /// hide (`HideFullScreenGUIMessage` 0x0060B2E0) and the last pop (`PopGUIScreenMessage` 0x0060F270) run: in mode 11 (the test at
    /// 0x0060B214), with the save-game object and the hero's folder made (`SaveGame::CreateCharacterFolder` 0x00645FC0, the JZ at
    /// 0x0060B235: `character_folder`), the mode is finished (`MOV byte ptr [ECX + 0x86], 1` at 0x00719290, the JMP at 0x0060B241),
    /// so the controller's next update takes the stack first, else the standing base slot (`TakeRequest` 0x00640C60), as at the
    /// party picker's end. The paperdoll's portrait made again before it (`GameModeCharGen::RefreshPaperdoll` 0x00719490) is the
    /// host's. The GUI mode's branch (0x0060B246, `GameModeGUI::SetFinished` 0x00717BA0) is [`crate::world::World::leave_gui_mode`]'s.
    /// A no-op in any other mode, or where the folder was not made. Answers whether the mode was finished.
    pub fn finish_chargen(&mut self, character_folder: bool) -> bool {
        if self.game_mode != GameMode::CharGen || !character_folder {
            return false;
        }
        self.chargen.finish();
        self.base_pending = true;
        true
    }

    /// Whether a request waits for the controller's take: the stack's, or the base slot's.
    pub fn mode_request_waiting(&self) -> bool {
        self.base_pending || !self.mode_requests.is_empty()
    }

    /// The gate of the current mode's take (`GameModeController::TakeRequest` 0x00640C60): the request is taken or waits by
    /// [`GameMode::take_request`] with what the core holds of the mode's slots 11 and 12. A cutscene, a conversation and a
    /// conversation end at the host's word (`World::leave_cutscene`, `leave_dialogue`, which make the take); a movie is finished
    /// when its +0x84 is clear ([`MovieMode::active`], `IsFinished` 0x006DC3A0); a
    /// screen closes at `World::leave_gui_mode`, so none is finished here; a screen (`GameModeGUI::IsInterruptible`
    /// 0x00718740, while open) and the start menu are interruptible; character creation is while its finished byte is clear
    /// (`GameModeCharGen::IsInterruptible` 0x00719260, [`mode_effects::CharGenMode::is_interruptible`]) and finished once it is set
    /// (`IsFinished` 0x00719250, [`Self::finish_chargen`]). The loading mode is finished once
    /// its state's active byte is clear (`IsFinished` 0x006C51E0, [`mode_effects::LoadingFlags::is_finished`]): the host's
    /// forced base request ends a load and makes the take itself (`World::switch_mode`), a failed load's cleared byte
    /// (`World::fail_load`) leaves its pregame request to this gate; it is interruptible while its +0x148 is set
    /// (`IsInterruptible` 0x006C58C0, [`mode_effects::LoadingFlags::is_interruptible`]). The party picker is finished
    /// when its +0x98 is set ([`Self::picker_finished`], `IsFinished` 0x0076AAB0).
    pub fn takes_request_now(&self) -> bool {
        self.take_gate(!self.mode_requests.is_empty())
    }

    /// The take's gate with the stack empty (`GameModeController::TakeRequest` 0x00640C60, the gate at 0x00640C80 with
    /// `VectorEmpty_Shift4` true at 0x00640CBA): whether the mode is taken from by its slots 10 and 11 alone (no mode, a base
    /// mode, finished), so the base slot (+0x8C) may be taken (0x00640D17). An interruptible mode that is not finished takes
    /// only from the stack: once that is empty the take answers false (0x00640CC1 to 0x00640D86) and the base slot waits.
    pub fn takes_base_request_now(&self) -> bool {
        self.take_gate(false)
    }

    /// [`GameMode::take_request`] for the current mode, with `stack_waiting` for the stack's state.
    fn take_gate(&self, stack_waiting: bool) -> bool {
        let interruptible = match self.game_mode {
            GameMode::Gui | GameMode::Pregame => true,
            // `GameModeCharGen::IsInterruptible`: `CMP byte [ECX+0x86], AL` / `SETZ AL` at 0x00719262.
            GameMode::CharGen => self.chargen.is_interruptible(),
            // `GameModeLoading::IsInterruptible`: `MOV AL, [ECX+0x148]` at 0x006C58C0.
            GameMode::Loading => self.loading.is_interruptible(),
            _ => false,
        };
        let finished = match self.game_mode {
            GameMode::Movie => !self.movie.active,
            GameMode::PartyPicker => self.picker_finished, // `IsFinished` 0x0076AAB0: MOV AL, [ECX + 0x98]
            GameMode::CharGen => self.chargen.finished,    // `IsFinished` 0x00719250: MOV AL, [ECX + 0x86]
            GameMode::Loading => self.loading.is_finished(), // `IsFinished` 0x006C51E0: the state's active byte clear
            _ => false,
        };
        self.game_mode.take_request(finished, interruptible, stack_waiting)
    }
}

/// Whether the game mode controller lets a save be made now (0x006CB740, DAOLib dev/script_commands/players.md "The slot
/// and the gates"): not while a switch to loading (9) is queued (an area transition asked for and not yet begun), nor in
/// the loading mode's state 2 (a saved game's load) or 3 (saving). Every other mode lets it, combat, a conversation, a
/// cutscene and GM_DEAD included: the exe refuses none of them (the proxy's +0x5C, which GM_DEAD turns off, gates manual
/// and quick saves only).
///
/// `SaveLoadProxy::CanSaveOrLoad` (0x006CB740): shut while `GameModeController::HasLoadingRequest` (0x00640360, the CALL
/// at 0x006CB755) finds a request for 9 on the controller's stack (+0xA0, any entry: the loop at 0x00640370 does not stop
/// at the first), an area transition asked for and not yet begun being such a request (`World::area_transition`); open
/// away from loading (`IsLoading` 0x00640070, the current mode +0x78 is 9); in loading, shut where the loading mode's
/// kind (its slot +0x34, called at 0x006CB77D) is 2 or 3 (`CMP AX` at 0x006CB782, 0x006CB788), open for any other.
pub fn may_autosave(world: &crate::world::World) -> bool {
    let ui = &world.interface;
    let has_loading_request =
        world.area_transition.is_some() || ui.mode_requests.iter().any(|r| r.mode == GameMode::Loading); // CALL 0x00640360
    if has_loading_request {
        return false;
    }
    // IsLoading, CALL 0x00640070 at 0x006CB760.
    // The kind, `GetLoadKind` 0x006C58D0 through slot +0x34; 2 and 3 refused (`CMP AX` at 0x006CB782, 0x006CB788).
    use crate::gui::mode_effects::LoadKind;
    let kind = LoadKind::from_i32(ui.loading_kind);
    ui.game_mode != GameMode::Loading || !matches!(kind, Some(LoadKind::GameLoad | LoadKind::Save))
}

impl Default for Interface {
    fn default() -> Self {
        Self {
            game_mode: GameMode::Explore,
            marked_target: None,
            highlighted_object: None,
            previous_game_mode: GameMode::Invalid,
            rig_cleared: true,
            movies: Vec::new(),
            training_mode: 0,
            saving_flag: true,
            mode_entries: 0,
            completed_training: 0,
            story_plot: String::new(),
            story_text: u32::MAX,
            max_level: 25,
            party_picker: 0,
            gui_shown: HashSet::new(),
            time_scale: crate::app::time_scale::TimeScale::default(),
            animation_pause: crate::app::time_scale::AnimationPause::default(),
            camera_followed: Vec::new(),
            can_level_up: HashSet::new(),
            auto_level_up: HashMap::new(),
            auto_level_requests: Vec::new(),
            target_request: None,
            plot_destinations: Vec::new(),
            explored: HashMap::new(),
            minimap_links: Vec::new(),
            quickbars: HashMap::new(),
            quickbar_cursor: HashMap::new(),
            selected_char: None,
            world_map: crate::gui::worldmap::WorldMap::default(),
            achievements: HashSet::new(),
            achievement_names: HashSet::new(),
            achievement_counts: HashMap::new(),
            names: HashMap::new(),
            cheat_used: false,
            completion: 0.0,
            atmosphere: Vec::new(),
            general_scoreboard: Vec::new(),
            championship_scoreboard: vec![BracketEntry::default(); CHAMPIONSHIP_SLOTS],
            tournament_scoreboard: vec![BracketEntry::default(); TOURNAMENT_SLOTS],
            gui_highlights: [None; GUI_HIGHLIGHTS],
            story_events: Vec::new(),
            revealed_maps: Vec::new(),
            fb_effect_resources: Vec::new(),
            fb_effect_enabled: Vec::new(),
            auto_pause_combat: false,
            target_required: false,
            show_special_move_floaties: false,
            plot_assist: 0,
            sounds: Vec::new(),
            floaties: Vec::new(),
            movie_calls: Vec::new(),
            portraits_to_render: Vec::new(),
            store: None,
            crafting: None,
            open_container: None,
            open_container_can_add: false,
            open_container_sound: None,
            item_upgrade_asked: false,
            fade_map_asked: false,
            slideshow: None,
            party_picker_area: "char_stage".into(),
            party_picker_table: "partypicker".into(),
            load_hint: None,
            camera_zoom: None,
            game_difficulty: 1,
            show_gore: true,
            loot_shimmer: true,
            graphics_detail_level: 3,
            creature_show_distance: crate::world::objects::scene::creature_show_distance(
                crate::rendering::shadow_maps::DETAIL_MOST,
            ),
            start_chargen: None,
            chargen_import_enabled: false,
            popups: Vec::new(),
            death_hint: None,
            captured_on_death: false,
            approval_notices: Vec::new(),
            level_up_notices: Vec::new(),
            alert_requests: Vec::new(),
            items_alert: false,
            quest_notices: Vec::new(),
            quest_banners: std::collections::VecDeque::new(),
            tutorials: Default::default(),
            color_fade: Default::default(),
            base_mode: GameMode::Explore,
            base_force: false,
            base_pending: false,
            movie: Default::default(),
            picker_finished: false,
            chargen: Default::default(),
            mode_requests: Default::default(),
            gui_was_paused: false,
            picker_was_paused: false,
            autosave_asked: false,
            post_campaign_save_asked: false,
            loading_kind: 0,
            loading_world_map_asked: false,
            loading_lod: false,
            loading: Default::default(),
            loading_error: 0,
            end_credits_music: false,
            pregame_scene: -1,
            pregame_credits_module: None,
            pregame_popup: None,
            loaded_slot: Default::default(),
            hud: Default::default(),
            hud_closed: false,
            full_screen_panel: false,
            popup_up: false,
        }
    }
}

/// The creature local SetPhysicsController writes: the engine's well-known script variable 11, key {0, 0xB} (DAOLib
/// dev/COMBAT.md, "CREATURE_SPAWN_DEAD and PHYSICS_DISABLED in the engine").
pub const PHYSICS_DISABLED: &str = "PHYSICS_DISABLED";

/// The module local the console's runscript writes: the engine's well-known script variable 15. `Console::Command_RunScript`
/// (0x006D8130) builds the key {0, 0xF} (0x006D83DD, 0x006D83E5) for its `ForScript_SetLocalString` (DAOLib dev/COMBAT.md,
/// "CREATURE_SPAWN_DEAD and PHYSICS_DISABLED in the engine": the names registered at 0x004E85D8 to 0x004E8700, id 15
/// `RUNSCRIPT_VAR`).
pub const RUNSCRIPT_VAR: &str = "RUNSCRIPT_VAR";
