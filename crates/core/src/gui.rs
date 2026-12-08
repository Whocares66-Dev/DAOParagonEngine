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
pub mod full_screen;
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

pub mod adjacent_character;
#[cfg(test)]
mod contract_tests;
pub mod explore_drag_select;
pub mod explore_target_marker;
pub mod floaty_stats;
pub mod gift;
pub mod interface_queues;
#[cfg(test)]
mod tests;
pub mod tutorials;

pub use game_mode::{ExploreOrCombat, GameMode, ModeSlots, MovieMode};
use quickbar::Quickbar;
use std::collections::{HashMap, HashSet};

/// A script's message box (ShowPopup, 0x00663810), for the host's popup layer: its text, its popups.gda row (whose
/// Button1 to Button4 are its buttons' labels), its owner, and the input field. The host shows it and, on a press,
/// sends the module EVENT_TYPE_POPUP_RESULT (76): object 0 the owner, int 0 the row, int 1 the button (1 to 4), string
/// 0 the input field's text (module_core.nss and sp_module.nss read it so; module_core sends a row-1 result on to the
/// owner).
#[derive(Clone, Debug, PartialEq, Eq)]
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
    /// string's text, then `LocString::AssignText` on the box: [`load_slot::module_missing_popup`]); none for a plain
    /// string.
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
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub label: i32,
    pub callback: String,
}

/// A request on the game-mode controller's stack (`GameModeRequest`, 16 bytes: the mode, the mode it was asked in, the
/// force, the mode's data; `GameModeController::SetGameMode` 0x006414A0). The request owns its one datum until the take
/// hands it to the mode (`AcceptData`, slot 0x14, in `TakeRequest` 0x00640C60) or drops it with the request.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModeRequest {
    pub mode: GameMode,
    pub force: bool,
    /// The mode's data (the request's +0xC, a `GameModeData`), none where the request carries none.
    pub data: Option<ModeData>,
}

/// What a request for a mode that takes data carries (`GameModeData` and its derived records): a request for one of
/// the four modes whose slot 9 answers true ([`ModeSlots::takes_data`]) is dropped by the take where it carries none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModeData {
    /// `GameModeCutsceneData` (made by 0x00692150): the cut's name and LoadCutscene's replacements, which the host
    /// plays.
    Cutscene {
        name: String,
        replacements: Vec<(String, u32)>,
    },
    /// `GameModeDialogData`: the conversation, which the host starts as the request is taken.
    Conversation(ConversationRequest),
    /// `GameModeLoadingData`: the load's kind and what its routine needs, which the loading mode's `AcceptData`
    /// (0x006C6D90) takes.
    Loading(crate::game_modes::game_mode_loading::LoadingRequest),
    /// `GameModePregameData`: what the start menu shows as it is entered, which its `AcceptData` (0x0064CA30) takes.
    Pregame(PregameData),
}

/// `GameModePregameData` (0x0C bytes: +4 the scene, +8 the box), which `GameModePregame::AcceptData` (0x0064CA30)
/// copies into the mode (+0x84, +0x88) as the take hands it over, and the mode's enter (0x0064CB50) shows: the box
/// where there is one (`ShowPopup` at 0x0064CCC4), then the scene where it is not [`screens::NO_PREGAME_SCENE`]
/// (`ShowAndPushScene` at 0x0064CCD7). Only `ReturnToStartMenu` (0x005DD310: the credits' scene with bShowCredits, else
/// none) and a failed load (`FailLoad` 0x006C5A60: no scene, the failure's box) make one. With them the name of the
/// module whose own credits the scene is to show, which `ReturnToStartMenu` writes into the credits scene in its call
/// (0x005DD440 to 0x005DD4CF); here it goes with the scene, and the host's enter names the file by it, having the
/// resources ([`mode_effects::return_to_start_menu_credits_name`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PregameData {
    /// The scene pushed (+4): 62, the credits, or none.
    pub scene: i32,
    /// The box shown (+8): a failed load's.
    pub popup: Option<Popup>,
    /// The module whose credits the scene shows: none without credits or without a module.
    pub credits_module: Option<String>,
}

impl Default for PregameData {
    /// No scene and no box: the box the mode's constructor (0x0064D520) clears; its scene it leaves unwritten, and no
    /// enter comes before a request's data is taken.
    fn default() -> Self {
        Self {
            scene: screens::NO_PREGAME_SCENE,
            popup: None,
            credits_module: None,
        }
    }
}

/// A conversation asked for: its owner, its other party (`Conversation::Open`'s second id, 0x007EF310: +0x2C), the
/// owner's tag, the conversation's file and whether it is forced (a slideshow's).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConversationRequest {
    pub owner: u32,
    pub other: u32,
    pub tag: String,
    pub file: String,
    pub forced: bool,
}

/// The party's "quest updated / quest completed" alert (`Party.Alerts` type 1) a plot flag's setting raised:
/// `PartyAlerts::AddJournalAlert` (0x00629CA0, called at 0x007600A0 and 0x007600F0 of `SetPlotFlag`). The host's
/// interface drops it in the loading mode (0x00629CAE, the mode read inside `SetPlotFlag`, so `mode` is the one when
/// the flag was set) and keeps one alert of the type, rewriting it. Told to the host ([`crate::world::World::tell`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, bevy_ecs::message::Message)]
pub struct QuestNotice {
    pub resref: String,
    pub name: String,
    pub completed: bool,
    pub mode: GameMode,
}

/// The "new quest" banner (`Party.UberAlerts` type 1): `PartyAlerts::AddUberQuestAlert` (0x00628FE0, called at
/// 0x0075FF59). Told in order, not deduplicated, not gated by the game mode ([`crate::world::World::tell`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, bevy_ecs::message::Message)]
pub struct QuestBanner {
    pub resref: String,
    pub name: String,
    pub priority: i32,
}

/// An alert a script command raised for the party's notifications (`Notifications`, party+0x330), told to the host's
/// interface in order ([`crate::world::World::tell`]). The exe's callers of the alert functions (xrefs of 0x00629690,
/// 0x00629870, 0x006291C0): the gold commands, `SetNumTactics` and `AddAbility`. The offer (0x00629AB0,
/// `OfferManager::Update`) and connection-lost (0x00629B20, `GUILogin::OnLoginStatus`) alerts come from the online
/// service, and the screenshot alert (0x00629C20, `TakeScreenshot` 0x00653700) from the online AutoScreenshots option,
/// both off in an offline install.
#[derive(Clone, Debug, PartialEq, Eq, bevy_ecs::message::Message)]
pub enum AlertRequest {
    /// `Notifications::AddMoney(amount)` (0x00629690): `AddGold` 0x0066AB30 (the amount given) and `SetGold` 0x0066AA00
    /// (the change), for a member of the active party, `bNotify` set and the amount not 0.
    Money(i32),
    /// `AddTacticsSlotAlert(creature, slots gained)` (0x00629870): `SetNumTactics` 0x0066D600 for a creature with
    /// tactics, `bSendNotification` set, when the count rose.
    TacticsSlots { creature: u32, gained: i32 },
    /// `AddUberAbilityAlert(creature, type, ability)` (0x006291C0): `AddAbility` 0x00669AB0 with its third argument
    /// set, for a creature in the party's pool, the ability's GUI record present (an abi_base row whose GUIType is not
    /// 12). The name's string reference (`Name`) and icon (`Icon`) are the record's (+0x1C8, +0xD0).
    UberAbility {
        creature: u32,
        ability: i32,
        kind: i32,
        name: i32,
        icon: String,
        /// The record's +0x68, the ability's `AbilityType` (`Find` 0x0062C730 reads its column first, 0x0062C833).
        ability_type: i32,
    },
    /// `ShowSpecUnlockedNotification` (722, `ForScript_ShowSpecUnlockedNotification` 0x00628E10: kind 11, the class
    /// row's name and icon) and `ShowAreaUnlockedNotification` (723, 0x00629360: kind 10, the area name and image as
    /// given): a new alert at the end of `UberAlerts`, no mode test, the uber list notified.
    UberNotification { kind: i32, text: String, icon: String },
}

/// An approval notice AdjustFollowerApproval(bNotify) told the interface for a pool member (party+0x330's type 8, the
/// floating "approval changed" text): the follower and the amount, one per call in order, which the host's interface
/// takes into `Alerts::add_approval_change` (0x006298F0).
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::message::Message)]
pub struct ApprovalNotice {
    pub follower: u32,
    pub amount: i32,
}

/// A level-up alert `UpdateCanLevelUp` told the interface (`Notifications::SetLevelUp` 0x00629770, the party's alert
/// type 4): the creature and whether its mark is set (a flag that came on for a member of the active party), in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::message::Message)]
pub struct LevelUpNotice {
    pub creature: u32,
    pub set: bool,
}

/// The party's "Items received" alert (`Party.Alerts`' type 3, notifications.gfx's ALERT_ITEMS), told the interface:
/// raised by an item added to the party's inventory outside the loading mode and without the global flags 0x2 and 0x4
/// (`CCParty`'s OnItemAdded 0x006313A0, then 0x00629620); the alert is one at a time (0x00628500(3)), so any number
/// told in a frame raise one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::message::Message)]
pub struct ItemsReceived;

/// A creature whose portrait `CCCreature::UpdatePortrait` (0x006AE2D0) renders again, which renders on every call
/// (`PortraitRenderer::Render(1, 1, 1)` at 0x006AE347, no test of a change), told to the host's portrait studio in
/// order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::message::Message)]
pub struct PortraitRender {
    pub creature: u32,
}

/// What a script asked of the floaty layer, in order, for the host's layer (paragon's ui/floaty.rs) to take: the
/// script commands' halves that need no camera. What they need of the screen (the 50 m range, which object is in view)
/// the host's layer decides, as the exe's message handlers and layer do.
#[derive(Clone, Debug, PartialEq)]
pub enum FloatyRequest {
    /// `DisplayFloatyMessage` (744, 0x00662180): the object, the text, the style (`FLOATY_*`: 0 message, 1 hit, 2
    /// critical hit, 3 ambient dialog, 4 description), the colour and the duration. The handler sends a
    /// `DisplayFloatyMessage` message (0x0064F5D0) to the object, which a creature (0x006A73E0) or a placeable
    /// (0x0074BE30) takes.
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
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScoreboardEntry {
    pub name: String,
    pub victories: i32,
    pub defeats: i32,
    pub fatalities: i32,
    pub qualified: bool,
    pub dead: bool,
}

/// A slot of the championship or tournament bracket (`SetChampionshipScoreboardEntry` 0x00663380,
/// `SetTournamentScoreboardEntry` 0x006634B0): the name, whether it won (championship) or was defeated (tournament),
/// and whether it is the player.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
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

/// Shared interface state, stored as one Bevy ECS resource rather than an entity or a second world.
/// Object ids in its public maps refer to entities in the rules' world; the maps remain public for host and save
/// compatibility. Requests sent through [`World::tell`](crate::world::World::tell) live in their own ECS message
/// resources. This resource is reached through
/// [`World::interface`](crate::world::World::interface) and
/// [`World::interface_mut`](crate::world::World::interface_mut).
#[derive(Clone, Debug, bevy_ecs::resource::Resource)]
pub struct Interface {
    /// The creature `UpdateSelectedTargetMarker` (0x00712700) last marked as the party's common attack target, its
    /// static `s_markedTargetId` (0x00C06798); none for -1
    /// ([`crate::gui::explore_target_marker::update_selected_target_marker`]).
    pub marked_target: Option<u32>,
    /// The object the explore mode last highlighted (`GameModeExplore` +0x6F0, -1 for none), which
    /// [`crate::input::pick::update_highlighted_object`] (0x0070D6E0) moves to the cursor object; an object since gone
    /// stays named here until another is highlighted.
    pub highlighted_object: Option<u32>,
    /// The movies a script queued (PlayMovie), in order, which the host plays and takes.
    pub movies: Vec<String>,
    /// `SetTrainingMode`'s engine value, 0 for off. Kept as an integer for host compatibility;
    /// [`Self::training_session`] interprets the sentinel without duplicating state.
    pub training_mode: i32,
    /// The save proxy's saving flag (`SaveLoadProxy` +0x58): what the last mode entered that says so set
    /// (`screens::mode_saving`, `GameMode::Enter` 0x00694AE0). True at first, in the explore mode.
    /// [`crate::save::ask::saving_enabled`] answers from it.
    pub saving_flag: bool,
    /// The options' `CompletedTraining` (ClientOptions +0x1C8): bit n - 1 set once session n has been begun and left.
    /// Kept in the options, not the save; the host may load and keep it.
    pub completed_training: u32,
    /// The party picker's `PP_GUI_STATUS_*`, 0 at first.
    pub party_picker: i32,
    /// The GUI scenes shown (the scene's shown byte, +0xBC), by `GUI_*` id: what `gui_opened` raises
    /// EVENT_TYPE_GUI_OPENED once for, and `gui_closed` lets go.
    pub gui_shown: HashSet<i32>,
    /// The game's time scale (a deathblow's slow motion; core's `time_scale`, `CClientExoApp` +0x2BC).
    pub time_scale: crate::app::time_scale::TimeScale,
    /// The explore camera's follow list (`CameraControllerBase` +0x30, `SetObjectFollowed` 0x007EED00: an id pushed on,
    /// every entry of it taken off): the deathblows' at a placement (combat/deathblow.rs), and the holder of an effect
    /// whose row has CameraFollow, put on by its apply (0x007A0ED7) and taken off by its removal (0x007A0947,
    /// effects/apply.rs).
    pub camera_followed: Vec<u32>,
    /// Party members flagged able to level up, and each one's auto level-up setting.
    pub can_level_up: HashSet<u32>,
    pub auto_level_up: HashMap<u32, i32>,
    /// The members `GameModeExplore::Enter` (0x0070E820) found to auto level up (`AutoLevelUpParty` 0x0070D760): where
    /// there is one, the host walks the party and sends the level-up event 56, each member tested at its turn
    /// ([`explore_targeting::auto_level_up_next`]).
    pub auto_level_requests: Vec<u32>,
    /// A script's request for a target (`RequestTarget`), for the host to begin the aim from:
    /// [`explore_targeting::ScriptTarget`].
    pub target_request: Option<explore_targeting::ScriptTarget>,
    /// What the party has explored of each area, by its tag in lower case: the bits of the 6 m cells over the area's
    /// map rectangle (the exe's grid at `CCArea+0x4F8`, saved as SavegameAreaMap 16016; paragon's fog.rs says how it is
    /// laid).
    pub explored: HashMap<String, Vec<u8>>,
    /// The pairs of area tags `LinkAreaMiniMaps` joined: their explored ground is shared when either is loaded.
    pub minimap_links: Vec<(String, String)>,
    /// Each creature's quickbars (the stats' party data, `CCCreatureStats`+0x1B4, made when the creature joins the
    /// pool), by creature.
    pub quickbars: HashMap<u32, Quickbar>,
    /// Each creature's quickbar cursor (`CCCreatureStats`+0x1BC): the position in its current bar of the slot the next
    /// `UpdateQuickbarUsable` (0x0071D4A0) refreshes. Kept apart from the bars, as the stats keep it, so a creature
    /// with no bars yet counts its calls as the exe's does.
    pub quickbar_cursor: HashMap<u32, u32>,
    /// The interface's selected character (the GUI system's +0x15C attribute, `SetSelectedChar` 0x0060C830): the
    /// screens' creature, which the host sets; none where it has not. `UpdateQuickbarUsable` refreshes its bar besides
    /// the controlled creature's (0x0071D50F).
    pub selected_char: Option<u32>,
    /// Achievements unlocked, by id and by name, and the counts scripts added to.
    pub achievements: HashSet<i32>,
    pub achievement_names: HashSet<String>,
    pub achievement_counts: HashMap<i32, i32>,
    /// Whether a cheat was used, the game's completion (0 to 100) and whether it is paused.
    pub cheat_used: bool,
    pub completion: f32,
    /// The sky parameters scripts set on the controlled creature's area (`SetAtmosphere` 0x00664A10 by parameter id,
    /// `SetAtmosphereRGB` 0x00664D60 by colour id, the sun's and the clouds' as the SetAtmosphere ids of their floats),
    /// in the order first set; `ResetAtmosphere` (0x00664E80) empties it. The host writes them over the area's live sky
    /// block (`Sky.h` offsets, the block's changed flag at +0x84): [`crate::rendering::atmosphere::live_value`] is the
    /// rule.
    pub atmosphere: Vec<(i32, [f32; 3])>,
    /// The area whose live block [`Self::atmosphere`] is: the controlled creature's when a script last set a value.
    /// Each area's chunk manager has a live block of its own, begun as its layout's (`ChunkManager`'s load 0x005D00B0
    /// ends by copying the live block to the area's own), so a set on another area starts from that area's layout, not
    /// from the sets made on the last. Left: one area's sets are kept, where the exe keeps every loaded area's live
    /// block; an area come back to within one area list shows its layout's atmosphere until its script sets it again.
    pub atmosphere_area: Option<u32>,
    /// The scoreboards the scripts fill for the host's screens: the general list (appended), the championship and the
    /// tournament brackets (fixed slots).
    pub general_scoreboard: Vec<ScoreboardEntry>,
    pub championship_scoreboard: Vec<BracketEntry>,
    pub tournament_scoreboard: Vec<BracketEntry>,
    /// The GUI elements `HighlightGuiElement` marked, with its argument; only a training step or mode change clears
    /// them.
    pub gui_highlights: [Option<i32>; GUI_HIGHLIGHTS],
    /// The story so far of the save the game holds ([`crate::save::story_so_far`]): the events `LogStoryEvent`
    /// (0x00666DA0) and the hero's level-ups `RecordStorySoFarLevelUp` (0x00646740) appended, in order. A load makes it
    /// the save's and a new game empty (the module's world is made with it); a save writes it.
    pub story_so_far: crate::save::story_so_far::StorySoFar,
    /// The areas whose explored map `RevealCurrentMap` (0x00665030) filled; the host fills the bitmap (every byte
    /// 0xFF).
    pub revealed_maps: Vec<u32>,
    /// The client options the getters read (`ClientOptions` 0x00C32938; the host sets them from DragonAge.ini):
    /// AutoPauseCombat (+0xB8), ShowSpecialMoveFloaties (+0xF8) and the plot assist level (+0xA8, GAME_PLOT_ASSIST_*).
    pub auto_pause_combat: bool,
    /// The option `GameModeExplore::BeginTargeting` (0x0070BA30, 0x0070BA69) reads: the debug options'
    /// `EnableController` (`ClientOptions` +0x614, the bool attribute at +0x98 of its `DebugOptions`, DragonAge.ini's
    /// `[DebugOptions]` EnableController, false where the file has none: the options' constructor registers it so).
    /// Set, an ability's order shows "Target Required" and begins no aim. The host keeps it off, the default.
    pub target_required: bool,
    pub show_special_move_floaties: bool,
    pub plot_assist: i32,
    /// The floaty layer's requests, in order, until the host takes them ([`FloatyRequest`]).
    pub floaties: Vec<FloatyRequest>,
    /// The store OpenStore last opened, for the host's store GUI (the full-screen GUI `Store`).
    pub store: Option<u32>,
    /// The messages the panels' script commands sent the GUI system (OpenStore, ShowChantersGUI, ShowCraftingGUI,
    /// OpenItemUpgradeGUI, OpenFadeMap), in order, until the host hands them over (panels/openers.rs).
    pub screen_asks: Vec<panels::openers::ScreenAsk>,
    /// The container OpenInventory last opened, for the host's loot panel (the inventory movie's container view); the
    /// host closes it (the panel's Close). Any object with an inventory: a placeable, a creature or a store
    /// (0x0065FA40).
    pub open_container: Option<u32>,
    /// The `canAdd` byte of OpenInventory's `GUI::ShowContainerGUIMessage` (bCanAddItems != 0), which the inventory
    /// scene hands its container panel (0x0060C670 -> scene 8's +0x24C, vtable +0x54); read with `open_container`.
    pub open_container_can_add: bool,
    /// The event `PlayOpenContainerSound` (0x0074C2B0) starts when the container panel opens on a placeable
    /// (placeable_types' `OpenContainerSound`): a plain event played without a position, until the host takes it.
    pub open_container_sound: Option<String>,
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
    /// SetZoomLevel's value for the explore camera's pending zoom (0x00666790, the controller's +0x50), until the
    /// host's camera takes it.
    pub camera_zoom: Option<f32>,
    /// The game's difficulty option (`GameOptions.DifficultyLevel`, 0 casual to 3 nightmare), which the host sets from
    /// its options; `GetGameDifficulty` answers it.
    pub game_difficulty: i32,
    /// The gore option (`GameOptions.ShowGore`, the ClientOptions byte at +0x88, read by
    /// `ForScript_GetCreatureGoreLevel` 0x0065D5D0's helper 0x00838210): with it off the creature's gore level answers
    /// 0.0, to the scripts and to the model's threshold alike. The host sets it from its options; on by default, as the
    /// game's.
    pub show_gore: bool,
    /// The loot shimmer option (`GameOptions.LootShimmer`, the ClientOptions byte at +0x1D8+0xC, read at 0x007A01CD by
    /// `EffectsManager::ApplyEffectType2` 0x007A01A0): with it off a type 2 effect starts no visual. The host sets it
    /// from its options; on by default.
    pub loot_shimmer: bool,
    /// The graphics detail option (`VideoOptions.GraphicsDetailLevel`, the ClientOptions attribute at +0x4F0 that
    /// `GetGraphicsDetailLevel`, 0x00654CE0, answers; DAOLib dev/script_commands/actionsys.md), which the host sets
    /// from its options. `_EffectDOT` (effect_dot2_h.nss:154) puts a damage over time's crust (fire's 10) in its
    /// EFFECT_INTEGER_VFX only above 0. Until the host sets it, 3, the game's highest (\[I\]: inferred, pending
    /// CClientOptions' own default).
    pub graphics_detail_level: i32,
    /// How far from the camera a creature is shown (`g_creatureShowDistance`, 0x00BFD440), which
    /// `SetGraphicsDetailLevel` (0x00458EB0, the store at 0x00459042) writes for the level it applies
    /// ([`crate::world::objects::scene::creature_show_distance`]); the host sets it from the level applied. Until then,
    /// the highest level's.
    pub creature_show_distance: f32,
    /// StartCharGen's creature and mode (0 creation, 1 level-up), for the host's screen: creation's is the creation
    /// screen over its stage, which the host opens and takes.
    pub start_chargen: Option<(u32, i32)>,
    /// The creation screen's `ImportEnabled` attribute (GUICharGen +0xC8, which the movie reads to show its import
    /// button): StartCharGen's bImportEnabled, set in creation mode only (0x0066B0E0 stores it through the screen's
    /// vtable +0x54 when nMode is 0). False until a script asks.
    pub chargen_import_enabled: bool,
    /// The box waiting to be shown (the GUI system's +0x1F9 and the popup layer's data `ShowPopup` 0x00606BD0 set
    /// together): taken by [`Interface::show_popup`] at the request, put up by [`Interface::show_pending_dialog_box`]
    /// from a mode that shows it, so a box asked for in a conversation waits until it ends.
    pub popup_pending: Option<Popup>,
    /// SetDeathHint's hint (205 `deathhints` unless given; player_core gives 272, `deathhintsrandom`): the row's
    /// StrRef, found at the call and stored in `GUIDeath.DeathHint` only when it is found (0x00660E6A, 0x00660E86: else
    /// the earlier hint stays; DAOLib dev/script_commands/spells_combat.md). The death screen shows its text.
    pub death_hint: Option<u32>,
    /// The party's CapturedOnDeath, which ShowDeathScreen sets: the death screen shows its "captured" page.
    pub captured_on_death: bool,
    /// The tutorials' control (+0x498 of the module): the pages waiting, `Tutorials.Enabled`, the pause (tutorials.rs).
    pub tutorials: crate::gui::tutorials::TutorialControl,
    /// The movie mode's data (`GameModeMovie`): its not-finished byte (+0x84, [`MovieMode::active`]) is set by
    /// `ForScript_PlayMovie` after it files the mode (0x006DC713), clear from the constructor (0x006DC602) and cleared
    /// by `Finish` (0x006DC0F9, [`MovieMode::finish`]); `IsFinished` (0x006DC3A0, slot 11) reads it clear as finished.
    pub movie: MovieMode,
    /// The party picker mode's finished byte (`GameModePartyPicker` +0x98): clear as the mode is entered, set when its
    /// closing step ends (`PartyPickerPhase::update`), which `IsFinished` (0x0076AAB0, slot 11) answers by; the picker
    /// is no base mode and not interruptible, so the controller's take waits for it
    /// ([`Self::takes_request_now`](crate::world::World::takes_request_now)).
    pub picker_finished: bool,
    /// Character creation's data (`GameModeCharGen`): its level-up byte (+0x84) is StartCharGen's (0x0066B377); its
    /// finished byte (+0x86) is cleared by the mode's enter (0x00719540, `crate::world::World::switch_game_mode`) and
    /// set by the full screen's finish ([`Self::finish_chargen`](crate::world::World::finish_chargen)); `IsFinished`
    /// (0x00719250, slot 11) and `IsInterruptible` (0x00719260, slot 12) answer by it
    /// ([`mode_effects::CharGenMode::is_interruptible`]).
    pub chargen: crate::gui::mode_effects::CharGenMode,
    /// Whether the game was already paused when `GameModeGUI` was entered (the mode's +0x94, 0x00718870): its leave
    /// unpauses only if it was not (0x007189A4).
    pub gui_was_paused: bool,
    /// Whether the game was paused as the party picker's scene was shown (`GUIPartyPicker` +0xC0, its `OnShow`
    /// 0x0072B5B0 reads the application's pause byte, +0xD8, into it), which its `Close` 0x0072B550 puts back. A
    /// training session ended in the picker's mode clears it (`ForScript_SetTrainingMode` 0x00692E90, at 0x0069312F).
    pub picker_was_paused: bool,
    /// DoAutoSave (513) asked for an autosave: the engine's `SaveGameMessage` (slot -1, kind 1) sent to the save proxy,
    /// which the host answers once (the options' `AutoSave` setting is the host's: the handler tests it before
    /// sending).
    pub autosave_asked: bool,
    /// SaveGamePostCampaign (832, 0x00660BE0) sent the save proxy a `SaveGameMessage` of slot -1 and kind 3 (the
    /// post-campaign save); the host answers it once (`take_post_campaign_save`). The proxy's handler (0x006D1C60)
    /// takes kind 3 whatever the controller says (`save::ask::ask_for_save`), and goes on only where the post-campaign
    /// list's attribute (+0x9c, `RefreshSaves` 0x006D1160) is 1 and a game runs.
    pub post_campaign_save_asked: bool,
    /// The kind of the loading request the loading mode (GM_LOADING, 9) runs, which is also its state: 2 a saved game's
    /// load, 3 saving, 7 an area transition or character creation's end, 8 a new game (`GameModeLoadingData`, DAOLib
    /// dev/LOAD_EVENTS.md "A request's kind"); 0 for none. Kept as an integer for existing host and game-mode
    /// callers that read and assign this public field; GUI rules use [`Self::load_kind`] to interpret it.
    pub loading_kind: i32,
    /// Whether the kind that chose the load's screen had `SetLoadKind` (0x006C63F0) call `UseWorldMapAsScreen`
    /// (0x006C6060): the kinds 4, 5 and 7 do, the kinds 2, 3 and 8 set their own screen instead. The area load steps'
    /// kind (6) leaves it as it was, its case touching no screen, so a transition's world map stays the screen through
    /// its load events. Set by [`crate::world::World::set_load_kind`]; the host's load screen tests the world map's
    /// scene and travel against it.
    pub loading_world_map_asked: bool,
    /// The loading mode's LOD gate (`GameModeLoading` +0x14B, `ShouldUpdateLod` 0x006C58E0, DAOLib dev/LOAD_EVENTS.md):
    /// clear on the mode's enter (0x006C5953), set by `Worker` (0x006C65C6), by `UpdateLightLoading` after `PlaceParty`
    /// (0x006C8650) and by `AreaLoadSteps` while the area's chunks are waited for (0x006C9199). While clear, the mode's
    /// frame tail runs no `LodManager::Update`, so no object gets a LOD band. See
    /// [`crate::world::World::set_loading_lod`].
    pub loading_lod: bool,
    /// The loading mode's small answers (`IsFinished` 0x006C51E0, `IsInterruptible` 0x006C58C0), which the controller's
    /// take reads ([`crate::world::World::takes_request_now`]): the load is under way from the take of its request
    /// ([`crate::world::World::accept_loading`]) until its routine or its failure ends it.
    pub loading: crate::gui::mode_effects::LoadingFlags,
    /// The loading state's error code (the dword at +0 of the state `GameModeLoading` +0x130 points to): 0 for none,
    /// the failure's code once `GameModeLoading::FailLoad` (0x006C5A60) has stored it (0x006C5B3D,
    /// [`crate::world::World::fail_load`]); `GameModeLoadingState::Begin` (0x006C50B0) clears it with the state's other
    /// fields ([`crate::world::World::accept_loading`]).
    pub loading_error: i32,
    /// ShowStartMenu's flag on the music object (`[soundmgr+0x120]`+0x94, written at 0x0066A61D): "end-of-game
    /// credits", set to bShowCredits. The credits' start (0x005BBA20) then plays `music/_EndOfGameCredits`, and their
    /// end (0x005BBB00) puts `music/_menu` back and clears it (DAOLib dev/script_commands/game_modes.md). The host's
    /// music reads it.
    pub end_credits_music: bool,
    /// The start menu's data as its mode holds it (`GameModePregame` +0x84 the scene, +0x88 the box): the data of the
    /// request the take last handed it (`AcceptData` 0x0064CA30), which its enter shows (the box here,
    /// [`crate::world::World::enter_game_mode`]; the scene the host's).
    pub pregame: PregameData,
    /// The HUD's seven scenes as the last mode switch left them ([`Interface::on_game_mode_changed`]); the Escape
    /// menu's show hides them whatever the switch left (`GUIMainMenu::OnShow` 0x0072E130 → `HideHud`).
    pub hud: views::Hud,
    /// The HUD's seven scenes closed by the last mode switch (`CloseHud` 0x00606CF0, which closes 0x2F, the floaty
    /// layer, among them by slot 0x38): their movies are gone until the HUD is shown again. A hide (`HideHud`
    /// 0x00606D50) leaves it clear, the movies kept.
    pub hud_closed: bool,
    /// `IsFullScreenPanelShown` (0x00606DB0), as the host's screens last stood: what `OnGameModeChanged` asks of them.
    /// The host reports it; the switch reads it.
    pub full_screen_panel: bool,
    /// The GUI system's box byte (+0x1FA, `dialogBoxUp`): set only by `ShowPendingDialogBox` (0x0060BA80) and cleared
    /// by `HandleMessage_DialogBoxClosedMessage` (0x0060FB50). `ShowPopup` refuses a box while it is set, and
    /// `OnGameModeChanged` (0x0060BC60) keeps the HUD over it. A movie's own box (`GUI.ShowDialogBox`, 0x0060BB60) does
    /// not set it.
    pub popup_up: bool,
    /// The player's area-map settings: `CCPlayer` +0x64 MapZoom (a float) and +0x74 LegendVisible (a bool), which the
    /// map's movie reads and sets (`Player.MapZoom`, `Player.LegendVisible`, Map.as) and a save keeps with the player
    /// (16295, 16296). A new party sets them to 1.0 and false (`CreateParty` 0x0069D200).
    pub map_zoom: f32,
    pub legend_visible: bool,
}

impl crate::world::World {
    /// The interface's state ([`Interface`]), a resource of the rules' world.
    pub fn interface(&self) -> &Interface {
        self.ecs().resource::<Interface>()
    }

    /// [`Self::interface`], to change it.
    pub fn interface_mut(&mut self) -> &mut Interface {
        self.ecs_mut().resource_mut::<Interface>().into_inner()
    }
}

/// The colour (deep pink) `GameModeExplore::BeginTargeting` gives its "Target Required" status message (0x0070BA30).
pub const TARGET_REQUIRED_COLOUR: u32 = 0x00ff_1493;

impl Interface {
    /// The active training session, with the engine's zero sentinel represented as `None`.
    /// Decode on access so direct writes to [`Self::training_mode`] remain authoritative.
    pub fn training_session(&self) -> Option<std::num::NonZeroI32> {
        std::num::NonZeroI32::new(self.training_mode)
    }

    /// The loading routine selected by the public engine value. Zero and values with no Update case (including
    /// the completed-arrival kind 1) have no routine, as `GameModeLoading::Update` (0x006C9680) dispatches only 2..=8.
    /// Decode on access so assignments through the compatible public field cannot leave typed state stale.
    pub fn load_kind(&self) -> Option<mode_effects::LoadKind> {
        mode_effects::LoadKind::from_i32(self.loading_kind)
    }

    /// The script's sets on `area`'s live atmosphere: [`Self::atmosphere`] where it is that area's, none for any other
    /// area (whose live block is its layout's own).
    pub fn atmosphere_of(&self, area: Option<u32>) -> &[(i32, [f32; 3])] {
        if area.is_some() && self.atmosphere_area == area {
            &self.atmosphere
        } else {
            &[]
        }
    }

    /// A creature's auto level-up setting as `CCCreatureStats::GetAutoLevelUp` (0x0071A1F0) reads it: its party data's
    /// attribute (+0x30, which `CCParty::Add` writes at 0x0063A0C1), 0 for a creature without party data (+0x1B4 null,
    /// the `JZ` at 0x0071A1F8; the quick bars here), whatever value was kept for the id.
    pub fn auto_level_up_of(&self, o: u32) -> i32 {
        if !self.quickbars.contains_key(&o) {
            return 0;
        }
        self.auto_level_up.get(&o).copied().unwrap_or(0)
    }

    /// `DragonAgeGUISystem::OnGameModeChanged` (0x0060BC60): the HUD for the mode just entered.
    /// `GameModeController::SwitchMode` (0x00641D30) calls the GUI system at the switch itself, after the new mode's
    /// enter, so the HUD is closed before the new mode's first event runs (a load's POSTLOADEXIT, which the loading
    /// mode runs and leaves within one frame); `SetTrainingMode` (0x00692E90) calls it after every change too
    /// (0x0069316A).
    pub fn on_game_mode_changed(&mut self, mode: GameMode) {
        self.hud = views::hud_on_mode(mode, self.full_screen_panel, self.popup_up, self.loading_kind);
        self.hud_closed = views::hud_closed_on_mode(mode, self.hud);
    }

    /// `GUIMainMenu::OnShow` (0x0072E130) → `HideHud` (0x00606D50): the Escape menu's show hides the HUD whatever the
    /// last switch left, the movies kept; nothing undoes that until the next switch.
    pub fn hide_hud(&mut self) {
        self.hud = views::Hud::Down;
        self.hud_closed = false;
    }

    /// `GUISystem::DisplayStatusMessage` (0x005239D0, slot 0x5C of the GUI system at `ClientExoApp`+0x158, which the
    /// script command 747 calls too, at 0x00662482): the floaty layer's status line.
    /// `GUIFloatyLayer::DisplayStatusMessage` (0x0063C260) invokes the movie only if `ScaleformManager::FindMovie`
    /// (0x00511730, the loaded movies' set) finds the floaty layer's (0x0063C26E); with the HUD closed
    /// ([`Interface::hud_closed`]) there is none, and the line is lost, not kept for later: area_core's line of the
    /// area's name at every load's POSTLOADEXIT (event 39, in the loading mode) is never seen.
    pub fn display_status_message(&mut self, text: &str, colour: u32) {
        if self.hud_closed {
            return;
        }
        self.floaties.push(FloatyRequest::Status {
            text: text.to_owned(),
            colour,
        });
    }

    /// The head of `GameModeExplore::BeginTargeting` (0x0070BA30): with the debug option EnableController set
    /// ([`Interface::target_required`], 0x0070BA69) it shows "Target Required" and returns without beginning the aim;
    /// whether it did.
    pub fn refuses_targeting(&mut self) -> bool {
        if self.target_required {
            self.display_status_message("Target Required", TARGET_REQUIRED_COLOUR);
        }
        self.target_required
    }

    /// The achievements held, sorted so a profile written of them is the same for the same state: the names unlocked
    /// (`UnlockAchievement`, `HasAchievement`), the rows unlocked by id (`UnlockAchievementByID`,
    /// `GetHasAchievementByID`) and each row's count (`IncrementAchievementCountByID`, `GetAchievementCountByID`).
    pub fn achievements_sorted(&self) -> (Vec<String>, Vec<i32>, Vec<(i32, i32)>) {
        let mut names: Vec<String> = self.achievement_names.iter().cloned().collect();
        let mut ids: Vec<i32> = self.achievements.iter().copied().collect();
        let mut counts: Vec<(i32, i32)> = self.achievement_counts.iter().map(|(k, v)| (*k, *v)).collect();
        names.sort_unstable();
        ids.sort_unstable();
        counts.sort_unstable();
        (names, ids, counts)
    }

    /// The achievements a profile holds: the sets become the profile's, not added to, so an achievement the original's
    /// profile gave and the profile does not have is not kept (the profile was written from a world that began with
    /// them).
    pub fn set_achievements(&mut self, names: &[String], ids: &[i32], counts: &[(i32, i32)]) {
        self.achievement_names.clear();
        self.achievement_names.extend(names.iter().cloned());
        self.achievements.clear();
        self.achievements.extend(ids.iter().copied());
        self.achievement_counts.clear();
        self.achievement_counts.extend(counts.iter().copied());
    }

    /// `OnlineFeatures::HasAchievementByName` (0x0047A610): the unlocked byte (+0x10C, 0x0047A6D4) of the first record,
    /// walked from index 0 up, whose name is the string exactly (`std::operator==` 0x004C0DE0, the same walk as
    /// `UnlockAchievementByName`'s, `script_commands::achievement_id`); so of equal names the smallest id's, and a name
    /// no record has, or no records at all (0x0047A628), is false. With no tables the names alone are asked.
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
}

/// Whether the game mode controller lets a save be made now (0x006CB740, DAOLib dev/script_commands/players.md "The
/// slot and the gates"): not while a switch to loading (9) is queued (an area transition asked for and not yet begun),
/// nor in the loading mode with a load of kind 2 (a saved game's load) or 3 (saving), the kind `GetLoadKind`
/// (0x006C58D0) answers. Every other mode lets it, combat, a conversation, a cutscene and GM_DEAD included: the exe
/// refuses none of them (the proxy's +0x5C, which GM_DEAD turns off, gates manual and quick saves only).
///
/// `SaveLoadProxy::CanSaveOrLoad` (0x006CB740): shut while `GameModeController::HasLoadingRequest` (0x00640360, the
/// CALL at 0x006CB755) finds a request for 9 on the controller's stack (+0xA0, any entry: the loop at 0x00640370 does
/// not stop at the first), an area transition asked for and not yet begun being such a request; open away from loading
/// (`IsLoading` 0x00640070, the current mode +0x78 is 9); in loading, shut where the loading mode's kind (its slot
/// +0x34, called at 0x006CB77D) is 2 or 3 (`CMP AX` at 0x006CB782, 0x006CB788), open for any other.
pub fn may_autosave(world: &crate::world::World) -> bool {
    use crate::gui::mode_effects::LoadKind;

    let ui = world.interface();
    let has_loading_request = world.game_mode_controller().has_loading_request(); // CALL 0x00640360
    if has_loading_request {
        return false;
    }
    // IsLoading, CALL 0x00640070 at 0x006CB760.
    // The kind, `GetLoadKind` 0x006C58D0 through slot +0x34; 2 and 3 refused (`CMP AX` at 0x006CB782, 0x006CB788).
    let kind = ui.load_kind();
    world.game_mode_controller().mode() != GameMode::Loading
        || !matches!(kind, Some(LoadKind::GameLoad | LoadKind::Save))
}

impl Default for Interface {
    fn default() -> Self {
        Self {
            marked_target: None,
            highlighted_object: None,
            movies: Vec::new(),
            training_mode: 0,
            saving_flag: true,
            completed_training: 0,
            party_picker: 0,
            gui_shown: HashSet::new(),
            time_scale: crate::app::time_scale::TimeScale::default(),
            camera_followed: Vec::new(),
            can_level_up: HashSet::new(),
            auto_level_up: HashMap::new(),
            auto_level_requests: Vec::new(),
            target_request: None,
            explored: HashMap::new(),
            minimap_links: Vec::new(),
            quickbars: HashMap::new(),
            quickbar_cursor: HashMap::new(),
            selected_char: None,
            achievements: HashSet::new(),
            achievement_names: HashSet::new(),
            achievement_counts: HashMap::new(),
            cheat_used: false,
            completion: 0.0,
            atmosphere: Vec::new(),
            atmosphere_area: None,
            general_scoreboard: Vec::new(),
            championship_scoreboard: vec![BracketEntry::default(); CHAMPIONSHIP_SLOTS],
            tournament_scoreboard: vec![BracketEntry::default(); TOURNAMENT_SLOTS],
            gui_highlights: [None; GUI_HIGHLIGHTS],
            story_so_far: Default::default(),
            revealed_maps: Vec::new(),
            auto_pause_combat: false,
            target_required: false,
            show_special_move_floaties: false,
            plot_assist: 0,
            floaties: Vec::new(),
            store: None,
            screen_asks: Vec::new(),
            open_container: None,
            open_container_can_add: false,
            open_container_sound: None,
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
            popup_pending: None,
            death_hint: None,
            captured_on_death: false,
            tutorials: Default::default(),
            movie: Default::default(),
            picker_finished: false,
            chargen: Default::default(),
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
            pregame: PregameData::default(),
            hud: Default::default(),
            hud_closed: false,
            full_screen_panel: false,
            popup_up: false,
            map_zoom: 0.0,
            legend_visible: false,
        }
    }
}

/// The creature local SetPhysicsController writes: the engine's well-known script variable 11, key {0, 0xB} (DAOLib
/// dev/COMBAT.md, "CREATURE_SPAWN_DEAD and PHYSICS_DISABLED in the engine").
pub const PHYSICS_DISABLED: &str = "PHYSICS_DISABLED";

/// The module local the console's runscript writes: the engine's well-known script variable 15.
/// `Console::Command_RunScript` (0x006D8130) builds the key {0, 0xF} (0x006D83DD, 0x006D83E5) for its
/// `ForScript_SetLocalString` (DAOLib dev/COMBAT.md, "CREATURE_SPAWN_DEAD and PHYSICS_DISABLED in the engine": the
/// names registered at 0x004E85D8 to 0x004E8700, id 15 `RUNSCRIPT_VAR`).
pub const RUNSCRIPT_VAR: &str = "RUNSCRIPT_VAR";

#[cfg(test)]
mod load_kind_tests {
    use super::{Interface, mode_effects::LoadKind};

    #[test]
    fn typed_kind_tracks_public_field_writes_and_unknown_values() {
        let mut ui = Interface::default();
        assert_eq!(ui.load_kind(), None);
        for kind in [
            LoadKind::GameLoad,
            LoadKind::Save,
            LoadKind::AreaListSwap,
            LoadKind::LightLoading,
            LoadKind::AreaLoadSteps,
            LoadKind::AreaTransition,
            LoadKind::NewGame,
        ] {
            ui.loading_kind = kind as i32;
            assert_eq!(ui.load_kind(), Some(kind));
        }
        for raw in [0, 1, -1, 9, i32::MIN, i32::MAX] {
            ui.loading_kind = raw;
            assert_eq!(ui.load_kind(), None);
            assert_eq!(ui.loading_kind, raw);
        }
    }
}
