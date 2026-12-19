use super::GameMode;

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
    /// A box with its button 0 label and callback set by the engine rather than by a popups.gda row (`PopupData`'s
    /// first button string at +0x28 and the callback string at +0xC8: [`super::load_slot::failed_popup`]).
    pub notice: Option<Notice>,
    /// What the text's one `%ls` is filled with, for a box the engine words itself (`ECBase::ECString::Format` on the
    /// string's text, then `LocString::AssignText` on the box: [`super::load_slot::module_missing_popup`]); none for a plain
    /// string.
    pub argument: Option<String>,
    /// Lines appended to the resolved message text, each preceded by `\n` (`CClientExoApp::LoadModule`
    /// `CClientExoApp.cpp:1929-1956`).
    pub appended_lines: Vec<String>,
    /// Additional engine-built buttons starting at slot 1 beyond [`Self::notice`] (`PopupData::locs28[1..]` and
    /// `slots[1..]`).
    pub extra_buttons: Vec<Notice>,
}

impl Default for Popup {
    fn default() -> Self {
        Self {
            message: 0,
            kind: 0,
            owner: crate::scripting::value::OBJECT_INVALID,
            input: false,
            default_input: 0,
            notice: None,
            argument: None,
            appended_lines: Vec::new(),
            extra_buttons: Vec::new(),
        }
    }
}

impl Popup {
    /// The box's text from its string's text: the string as it is, or with its `%ls` filled by the argument
    /// (`ECBase::ECString::Format` with the one wide-string argument, as `LoadModule` 0x005D95C0 formats its box at
    /// 0x005DA3CF), followed by any `\n`-prefixed [`Self::appended_lines`].
    pub fn text(&self, string: &str) -> String {
        let base = match &self.argument {
            Some(argument) if self.message == 0 && string.is_empty() => argument.clone(),
            Some(argument) => string.replacen("%ls", argument, 1),
            None => string.to_owned(),
        };
        self.format_message(&base)
    }

    /// Appends every line in [`Self::appended_lines`] preceded by `\n` to `base` (`CClientExoApp.cpp:1929-1956`).
    pub fn format_message(&self, base: &str) -> String {
        let mut out = base.to_owned();
        for line in &self.appended_lines {
            out.push('\n');
            out.push_str(line);
        }
        out
    }
}

/// The one button of a box the engine builds itself: its label's string id and the message the button sends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub label: i32,
    pub callback: String,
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
    /// (the change), for a member of the active party, `bNotify` set and the amount not 0. Its loading-mode test
    /// (`GetGameMode() == GM_LOADING` at its head, asked inside the command) is made where the command raises this, in
    /// the mode the command runs in: one told was raised outside the loading mode, and the host's interface asks no
    /// mode of its own when it takes it.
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

/// A party made anew, told the interface: `CCParty::CCParty` (0x0063A3C0) has run, so the party the world holds now has
/// the alert container its constructor built empty (`Notifications::Notifications` 0x00629520, the CALL at 0x0063A81E
/// on +0x330), whatever its object id. A save's load makes its party under the id the save holds
/// (`GameModeLoading::UpdateGameLoad` 0x006C76F0, the create-party step: `CCPlayer::CreateParty` 0x0069D200 given the
/// party list's ObjectID), which is the id of the party it replaces wherever the save is of the game being played, so
/// the id does not tell a new party from the old one. The host's interface empties its alerts on it
/// (`Tree::set_party`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::message::Message)]
pub struct PartyMade;

/// A run of `GameModeDialog::ShowResponses` (0x00690B70), told the interface: the run empties the replies and clears
/// the ready flag (`ClearResponses` 0x00690700), fills the list, tells the list's observers whatever it holds
/// (`responses.NotifyObservers()`) and sets the flag again (`responsesReady.Set(true)`), so the movie's observers of
/// `Conversation.Responses` and `Conversation.ResponsesReady` are told at every run, though the list and the flag may
/// end as they were (an offer made while the flag is still set from the one before). Told for a shown line's empty list
/// (`PlayLine` 0x007F1EF0) as for an offer (`OfferReplies` 0x007F1A40); the host's interface tells the observers on it
/// (`Tree::responses_shown`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::message::Message)]
pub struct ResponsesShown;

/// A creature whose portrait renderer `CCCreature::ReleasePortrait` (0x0069F470) deletes, told to the host's portrait
/// studio, which holds the renderers: the next `UpdatePortrait` sets one up anew (`PortraitRenderer::Setup`
/// 0x007F3E20).
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::message::Message)]
pub struct PortraitRelease {
    pub creature: u32,
}

/// Deferred `DragonAgeGUISystem::PopAllFullScreens` (0x0060F240) request from core code without a
/// [`crate::game_modes::game_mode_controller::FrameHost`] (such as `~CCPlaceable` 0x00751160 ->
/// `HideFullScreenGUIMessage` 0x0060B2E0 when destroying an open container): pops every full-screen
/// screen, the top first, each closed with what it held of the world. `GameModeGUI::Leave`
/// (0x007188C0) pops synchronously through `FrameHost::leave_gui` instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::message::Message)]
pub struct PopAllFullScreens;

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
