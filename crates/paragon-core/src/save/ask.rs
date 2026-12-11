//! Asking for a save or a load: the save proxy's rules (`SaveLoadProxy`, one instance at `CClientExoApp`+0x150), which
//! decide whether a save or a load may begin and at which slot. The proxy holds no state of its own that a save or a
//! load keeps; everything it does is a message's answer.
//!
//! A save asked for (`HandleMessage_SaveGameMessage` 0x006D1C60), in order:
//! 1. the kind read from the message: manual, auto, quick or post-campaign ([`SaveKind`]); another number does nothing;
//! 2. the controller's gate ([`crate::gui::may_autosave`], `CanSaveOrLoad` 0x006CB740: no load or save under way),
//!    which the post-campaign save alone passes by;
//! 3. the click of a manual or a quick save, heard whatever the tests after it answer;
//! 4. the slot: the message's or the proxy's next of the kind ([`SaveKind::slot`]);
//! 5. `SavingEnabled` for a manual or a quick save ([`saving_enabled`]);
//! 6. then the save is begun (`CClientExoApp::BeginSave` 0x005D7FC0): the module's EVENT_TYPE_MODULE_PRESAVE run at
//!    once ([`raise_module_presave`]), then the loading mode asked for with the save's request (the worker,
//!    [`crate::save::worker`]).
//!
//! A load asked for (`HandleMessage_LoadGameMessage` 0x006D1E60): the same gate, a click, the hero chosen again unless
//! the load screen is up, then a slot inside its kind's bounds ([`load_game_message`]); a quick load of slot -1 is the
//! proxy's Resume ([`resume_game`]), which loads the last game played or the newest save.

use crate::game::Game;
use crate::scripting::events::EventData;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;

/// A save's kind, as the proxy's messages, the loading state (`GameModeLoadingState`+0xC) and the slot folders carry
/// it. The numbers are the message's (the handler's switch, `JMP [EBX*4 + 0x6D1E4C]` at 0x006D1CB3) and are seen by the
/// interface's messages and the script commands that ask for a save; [`SaveKind::from_message`] is the one way in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum SaveKind {
    /// The save screen's, into `Slot_<n>`.
    Manual = 0,
    /// A script's `DoAutoSave`, an area transition's, into `AutoSave_1` to `_4`.
    Auto = 1,
    /// The quicksave key's, into `QuickSave_1`.
    Quick = 2,
    /// The campaign's end, `SaveGamePostCampaign`, into `PostCampaign_1`.
    PostCampaign = 3,
}

/// The `sound_gui` row of a manual save's click (`PlayGUISound(0x46, "Click")`, the PUSH at 0x006D1CCD).
pub const MANUAL_SAVE_CLICK: i32 = 0x46;
/// The `sound_gui` row of a quick save's click (`PlayGUISound(0x47, "Click")`, the PUSH at 0x006D1D62).
pub const QUICK_SAVE_CLICK: i32 = 0x47;
/// The `sound_gui` row of a load's click (`PlayGUISound(0x45, "Click")` in `HandleMessage_LoadGameMessage` 0x006D1E60).
pub const LOAD_CLICK: i32 = 0x45;
/// The last slot a manual save may go to (`CMP EBP, 0x1F4; JA` at 0x006D1D02, compared unsigned): 0 is taken, a
/// negative slot is not. A manual load's slots are 0 to it as well (0x006D1E60).
pub const MANUAL_SAVE_SLOT_MAX: u32 = 0x1F4;
/// The one slot of the quick save and of the post-campaign save: the proxy's next slot of the kind must be it
/// (`LEA EDX, [EBP - 1]` at 0x006D1D9D, and 0x006D1DBB).
pub const SINGLE_SAVE_SLOT: i32 = 1;

/// The kind offset Paragon adds to read-only original-profile saves in the catalog and save screen (`10..=13` vs
/// `0..=3` for Paragon's own saves; [`crate::gui::panels::saves::FOLDER_KINDS`]).
pub const ORIGINAL_KIND_OFFSET: i32 = 10;

impl SaveKind {
    /// The kind a message's number names, none for any other number (the handler's `JA` at 0x006D1CAD does nothing for
    /// it).
    pub fn from_message(kind: i32) -> Option<Self> {
        Some(match kind {
            0 => Self::Manual,
            1 => Self::Auto,
            2 => Self::Quick,
            3 => Self::PostCampaign,
            _ => return None,
        })
    }

    /// The kind a `LoadGameMessage` names, accepting both Paragon's own kinds (`0..=3`) and read-only original-profile
    /// kinds (`10..=13`). Returns the normalized engine [`SaveKind`] and whether the incoming kind was an original
    /// profile save (`true` for `10..=13`).
    pub fn from_load_message(kind: i32) -> Option<(Self, bool)> {
        if let Some(own) = Self::from_message(kind) {
            return Some((own, false));
        }
        Self::from_message(kind.checked_sub(ORIGINAL_KIND_OFFSET)?).map(|orig| (orig, true))
    }

    /// The number a message, the loading state and a slot folder's prefix carry.
    pub fn number(self) -> i32 {
        self as i32
    }

    /// Whether the save passes a shut controller gate: the post-campaign save alone (`CMP EBX, 3` at 0x006D1C9E), so
    /// the campaign's end is saved whatever is under way.
    pub fn ignores_gate(self) -> bool {
        self == Self::PostCampaign
    }

    /// Whether the save needs `SavingEnabled` ([`saving_enabled`], 0x006D1D11): the player's own saves, manual and
    /// quick; an autosave is made in a conversation or in combat as a script asks.
    pub fn needs_saving_enabled(self) -> bool {
        matches!(self, Self::Manual | Self::Quick)
    }

    /// The click the save plays before its own tests, so it is heard where the save is then refused.
    fn click(self) -> Option<i32> {
        match self {
            Self::Manual => Some(MANUAL_SAVE_CLICK),
            Self::Quick => Some(QUICK_SAVE_CLICK),
            Self::Auto | Self::PostCampaign => None,
        }
    }

    /// The slot a save of the kind goes to: a manual save the message's slot, or the proxy's next one (`proxy_slot`,
    /// its +0x6C, [`crate::gui::views::SaveView::open_slot`]) for a negative one (`JGE` at 0x006D1CF6), up to
    /// [`MANUAL_SAVE_SLOT_MAX`] compared unsigned; an autosave the proxy's next autosave slot (+0x7C), 1 to
    /// [`crate::gui::panels::saves::AUTOSAVE_SLOTS`] (0x006D1D38, 0x006D1D41); a quick and a post-campaign save the one
    /// slot, where the proxy's next of the kind (+0x8C, +0x9C) is it. None where the slot is not one of the kind's.
    pub fn slot(self, asked: i32, proxy_slot: i32) -> Option<i32> {
        match self {
            Self::Manual => {
                let slot = if asked < 0 { proxy_slot } else { asked };
                (slot as u32 <= MANUAL_SAVE_SLOT_MAX).then_some(slot)
            }
            Self::Auto => (1..=crate::gui::panels::saves::AUTOSAVE_SLOTS as i32)
                .contains(&proxy_slot)
                .then_some(proxy_slot),
            Self::Quick | Self::PostCampaign => (proxy_slot == SINGLE_SAVE_SLOT).then_some(SINGLE_SAVE_SLOT),
        }
    }

    /// The slots a load of the kind may name (0x006D1E60): manual 0 to 500, auto 0 to 4, quick and post-campaign 0
    /// and 1.
    fn load_slots(self) -> std::ops::RangeInclusive<i32> {
        match self {
            Self::Manual => 0..=MANUAL_SAVE_SLOT_MAX as i32,
            Self::Auto => 0..=crate::gui::panels::saves::AUTOSAVE_SLOTS as i32,
            Self::Quick | Self::PostCampaign => 0..=SINGLE_SAVE_SLOT,
        }
    }

    /// The description a save of the kind is begun with (`BeginSave`'s last argument, the proxy's +0x10C): what the
    /// save screen wrote there for a manual save alone; every other kind empties it first (`TEST EBX, EBX; JZ` at
    /// 0x006D1DD4), so no description is left over from the screen.
    pub fn description(self, written: String) -> String {
        if self == Self::Manual { written } else { String::new() }
    }

    /// Whether the save's folder gets the frame's picture (`screen.dds`; the worker's step 10, 0x006C6B0B): every kind
    /// but the post-campaign save.
    pub fn takes_picture(self) -> bool {
        self != Self::PostCampaign
    }
}

/// The proxy's `SavingEnabled` attribute (+0x5C, the data path `SaveLoad.SavingEnabled` the main menu greys Save by):
/// the word the last entered game mode left ([`crate::game_modes::screens::mode_saving`]), off while a training session
/// runs (`PublishSavingEnabled` 0x006CB6F0: the module's +0x498 object, the `ScriptBackend` `SETTRAININGMODE` writes,
/// has its mode at +0x88).
pub fn saving_enabled(world: &World) -> bool {
    world.interface().saving_flag && world.interface().training_mode == 0
}

/// A save the proxy begins: its kind, its slot and the description it is written with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveAsked {
    pub kind: SaveKind,
    pub slot: i32,
    pub description: String,
}

/// A `SaveGameMessage` of `kind` and `slot` answered (`SaveLoadProxy::HandleMessage_SaveGameMessage` 0x006D1C60), in
/// the order of the module's head: the save the caller begins, none where it is refused. `proxy_slot` is the proxy's
/// next slot of the kind once its saves are listed again (`ChooseHeroAndRefreshSaves` 0x006D15D0 for the kinds but
/// manual); `description` is what the save screen wrote. A refusal is silent: the player's cue is the greyed Save.
pub fn ask_for_save(
    world: &mut World,
    kind: i32,
    slot: i32,
    proxy_slot: i32,
    description: String,
) -> Option<SaveAsked> {
    let kind = SaveKind::from_message(kind)?;
    if !kind.ignores_gate() && !crate::gui::may_autosave(world) {
        return None;
    }
    if let Some(row) = kind.click() {
        world.tell(crate::gui::sound::SoundRequest::Gui { row, column: "Click" });
    }
    let slot = kind.slot(slot, proxy_slot)?;
    if kind.needs_saving_enabled() && !saving_enabled(world) {
        return None;
    }
    Some(SaveAsked {
        kind,
        slot,
        description: kind.description(description),
    })
}

/// The event a save's start gives the module (`CClientExoApp::RaiseModulePresave` 0x005D6C40, from `BeginSave`
/// 0x005D7FC0 for every kind, before the loading mode is asked for): EVENT_TYPE_MODULE_PRESAVE from the controlled
/// creature, to the module. The script's name for type 62 is `EVENT_TYPE_MODULE_PRESAVE` (script.ldf).
pub const MODULE_PRESAVE: i32 = crate::scripting::event_types::module_presave::KIND;

/// [`MODULE_PRESAVE`] as the save's start makes it: creator the controlled creature (the event's +4), target the
/// module; none without a controlled creature (0x005D6C73) or a module (0x005D6CCA), so a save in no game raises none.
pub fn module_presave_event(world: &World) -> Option<EventData> {
    let player = crate::game::party::selection::controlled(world.party_state());
    let module = world.module();
    if player == OBJECT_INVALID
        || world.get(player).is_none()
        || module == OBJECT_INVALID
        || world.get(module).is_none()
    {
        return None;
    }
    Some(crate::scripting::event_types::module_presave::begin_save(
        player, module,
    ))
}

/// The module told a save begins ([`module_presave_event`]), its script run inside the call (`AIMaster::DeliverNow`
/// 0x0064AD80), so what it changes is in the save. Whether it was raised.
pub fn raise_module_presave(game: &mut Game<'_>) -> bool {
    let Some(e) = module_presave_event(game.world) else {
        return false;
    };
    let module = e.target;
    if let Err(error) = crate::scripting::delivery::run_on_object(game, module, e) {
        game.print(format!("MODULE_PRESAVE: {error}"));
    }
    true
}

/// What a `LoadGameMessage` comes to (`SaveLoadProxy::HandleMessage_LoadGameMessage` 0x006D1E60).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadGameAsk {
    /// The gate is shut, or the slot is not one of the kind's: nothing is done, and the handler still answers handled.
    Nothing,
    /// A quick load of slot -1: the proxy's Resume (0x006D15E0, [`resume_game`]).
    Resume,
    /// The save at `slot` of `kind` loaded (`CClientExoApp::LoadGameFromSlot` 0x005DA500, the call at 0x006D1FCE). The
    /// handler's `SetMode(0)` after it is never run (`LoadGameFromSlot` answers 0 on its one exit, 0x005DA784), so the
    /// save screen's mode and list stay as they are, loaded or not.
    Slot { slot: i32, kind: SaveKind },
}

/// A `LoadGameMessage` answered: the click (`sound_gui` [`LOAD_CLICK`]) and the hero chosen again
/// (`ChooseHeroAndRefreshSaves` 0x006D15D0, unless the proxy is in the load screen's mode) where the gate is open, and
/// the load asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoadGameMessage {
    pub click: bool,
    pub choose_hero: bool,
    pub ask: LoadGameAsk,
}

/// A `LoadGameMessage` of `slot` and `kind` in the proxy's `mode` (0x006D1E60): nothing at all behind the controller's
/// gate; else the click, the hero chosen unless the mode is the load screen's, then the load of a slot inside its
/// kind's bounds, Resume for a quick load of slot -1.
pub fn load_game_message(world: &World, mode: i32, slot: i32, kind: i32) -> LoadGameMessage {
    if !crate::gui::may_autosave(world) {
        return LoadGameMessage {
            click: false,
            choose_hero: false,
            ask: LoadGameAsk::Nothing,
        };
    }
    let ask = match SaveKind::from_load_message(kind) {
        Some((SaveKind::Quick, false)) if slot == -1 => LoadGameAsk::Resume,
        Some((normalized, _)) if normalized.load_slots().contains(&slot) => {
            LoadGameAsk::Slot { slot, kind: normalized }
        }
        _ => LoadGameAsk::Nothing,
    };
    LoadGameMessage {
        click: true,
        choose_hero: mode != crate::gui::panels::saves::MODE_LOAD,
        ask,
    }
}

/// Whether the proxy's Resume does anything (`HandleMessage_ResumeGameMessage` 0x006D15E0): the controller's gate is
/// open and the proxy is not in the save screen's mode (`CMP EAX, 0x1` at 0x006D1625).
pub fn resume_game_allowed(world: &World, mode: i32) -> bool {
    crate::gui::may_autosave(world) && mode != crate::gui::panels::saves::MODE_SAVE
}

/// The proxy's Resume (`HandleMessage_ResumeGameMessage` 0x006D15E0: the start menu's Resume, the death screen's Load
/// last save, the quick load): nothing behind [`resume_game_allowed`]; else the hero chosen and its saves listed into
/// the proxy's own view (`ChooseHeroAndRefreshSaves` 0x006D15D0, through `party_hero` and `refresh_saves`), and only
/// where that list has a save (the JZs at 0x006D1641 and 0x006D164B) the path [`find_resume_path`] gives, which the
/// caller loads (`CClientExoApp::LoadGameFromFile` 0x005DA7B0). None where nothing is loaded.
pub fn resume_game(
    world: &World,
    saves: &mut crate::gui::views::SaveView,
    party_hero: Option<crate::gui::views::PartyHero>,
    refresh_saves: impl FnOnce(&mut crate::gui::views::SaveView),
    last_played: impl FnOnce() -> Option<String>,
    can_open_for_read: impl Fn(&str) -> bool,
) -> Option<String> {
    if !resume_game_allowed(world, saves.mode) {
        return None;
    }
    saves.choose_hero_and_refresh_saves(party_hero, refresh_saves);
    if saves.files.is_empty() {
        return None;
    }
    find_resume_path(saves, last_played, can_open_for_read)
}

/// The save Resume loads (`SaveLoadProxy::FindResumePath` 0x006CC8C0): the last game played (`LastPlayedGame`) where it
/// opens for reading (`CanOpenForRead` 0x006CB910), of whatever character; else the head of the listed saves, the
/// newest, where that opens (0x006CC9DF); no later save is tried, and none with an empty list.
pub fn find_resume_path(
    saves: &crate::gui::views::SaveView,
    last_played: impl FnOnce() -> Option<String>,
    can_open_for_read: impl Fn(&str) -> bool,
) -> Option<String> {
    if let Some(last) = last_played().filter(|l| can_open_for_read(l)) {
        return Some(last);
    }
    let head = saves.files.first()?;
    can_open_for_read(&head.load).then(|| head.load.clone())
}
