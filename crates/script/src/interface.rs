//! Script functions of the interface, sound and music, the world map, achievements and the
//! game's own meta state (dev/plan.md, workstream 3): messages on screen, the GUIs scripts open,
//! the level-up and party picker flags, the game mode, the clock.
//!
//! Paragon has no interface, sound, music, cutscenes, movies, world map, achievements or saves
//! yet. Their functions take their arguments and do nothing, and a getter answers "not shown,
//! not unlocked, nothing"; where a setter has a getter, the state is kept here so the two agree.
//! What a player would read on screen goes to the log, as `DEBUG_PrintToScreen` does.

use crate::events::EventData;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::functions::Functions;
use crate::machine::Machine;
use crate::value::{OBJECT_INVALID, Value};
use crate::world::ObjectType;

/// A sound function's request for the host's audio (DAOLib dev/script_commands/sounds.md),
/// queued in `Interface::sounds` in the order made; the host takes them.
#[derive(Clone, Debug, PartialEq)]
pub enum SoundRequest {
    /// PlaySound (0x0065CEB0): an FMOD event path started once at the position its object had at
    /// the call (it does not follow the object); an unknown event fails silently.
    Play {
        event: String,
        area: u32,
        position: [f32; 3],
    },
    /// StopSound (0x00651190): every instance PlaySound started whose full path (the event's group
    /// path and name) equals it, exactly; a sound object's own event is not among them.
    Stop { event: String },
    /// SetMusicIntensity (0x0065D070): the music event's parameter (its +0x8C), the transition 0;
    /// nothing where no music event plays. SetMusicVolumeStateByTag writes the same parameter;
    /// the last writer wins.
    MusicIntensity(f32),
    /// SetMusicVolumeStateByTag (0x0065D1B0): a music-volume trigger's state changed; applied
    /// to the music event at once (with the trigger's transition) only while the player is in
    /// the trigger, else when the player enters it.
    MusicVolumeState { trigger: u32, state: i32 },
    /// A sound object's event started (again, if it plays: no check), at its position with its
    /// area's reverb there (PlaySoundObject, ActivateSoundByTag); nothing where it has no event
    /// instance (not in the world).
    StartObject(u32),
    /// A sound object's event stopped (StopSoundObject, ActivateSoundByTag).
    StopObject(u32),
    /// PlaySoundSet (0x006624C0): a line of a creature's soundset, for the host to choose and
    /// play as the backend does (0x006B5740): see `Interface::sounds`.
    SoundSet {
        creature: u32,
        entry: i32,
        probability: f32,
    },
}

/// A sound object's Active (+0x4A0, the template's `Active`, saved) and playing (+0x4A1) flags,
/// keys in its `Object.state`. Active is taken as 1 where the host gives none.
pub const SOUND_ACTIVE: &str = "sound_active";
pub const SOUND_PLAYING: &str = "sound_playing";
/// A trigger that is a music-volume trigger (`CCTriggerAudioMusicVolume`), where the host says
/// so (1), and its music state (+0x510), keys in its `Object.state`.
pub const MUSIC_VOLUME_TRIGGER: &str = "music_volume_trigger";
pub const MUSIC_VOLUME_STATE: &str = "music_volume_state";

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
}

/// A request on the game-mode controller's stack (16 bytes: the mode, the mode it was asked in, the force, the mode's data;
/// `GameModeController::SetGameMode` 0x006414A0): the mode and its force, and for a script's cutscene its data
/// (`GameModeCutsceneData`: here the cut's name and LoadCutscene's replacements), which the take hands to the mode.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModeRequest {
    pub mode: i32,
    pub force: bool,
    pub cutscene: Option<(String, Vec<(String, u32)>)>,
}

/// What the interface and the game's meta functions keep, in the world.
#[derive(Clone, Debug)]
pub struct Interface {
    /// `SetGameMode`'s `GM_*` (script.ldf), `GM_EXPLORE` (0) at first.
    pub game_mode: i32,
    /// The mode the last switch left (the mode controller's +0x88), GM_INVALID (-1) before any.
    pub previous_game_mode: i32,
    /// The movies a script queued (PlayMovie), in order, which the host plays and takes.
    pub movies: Vec<String>,
    /// `SetTrainingMode`'s mode, 0 for off.
    pub training_mode: i32,
    /// The plot `SetStoryPlot` named the story's, empty for none.
    pub story_plot: String,
    /// The highest level a creature reaches (`GetMaxLevel`). The exe reads it off the module
    /// (+0xC4); the campaign's 25 until the host gives the module's own.
    pub max_level: i32,
    /// The party picker's `PP_GUI_STATUS_*`, 0 at first.
    pub party_picker: i32,
    /// The GUI scenes shown (the scene's shown byte, +0xBC), by `GUI_*` id: what `gui_opened` raises
    /// EVENT_TYPE_GUI_OPENED once for, and `gui_closed` lets go.
    pub gui_shown: HashSet<i32>,
    /// Party members flagged able to level up, and each one's auto level-up setting.
    pub can_level_up: HashSet<u32>,
    pub auto_level_up: HashMap<u32, i32>,
    /// The journal's plot destinations (`Journal+0x118`, exe 0x006F58E0): the tag of each object the map points to and the
    /// GUIDs (lower case) of the plots naming it, in the order they were added. A plot flag's setting adds a tag of its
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
    /// The world map: its maps and pins, GUI status and travel (worldmap.rs).
    pub world_map: crate::worldmap::WorldMap,
    /// Achievements unlocked, by id and by name, and the counts scripts added to.
    pub achievements: HashSet<i32>,
    pub achievement_names: HashSet<String>,
    pub achievement_counts: HashMap<i32, i32>,
    /// Objects given a name from the talk table (`SetLocName`), by string id.
    pub names: HashMap<u32, i32>,
    /// Whether a cheat was used, the game's completion (0 to 100) and whether it is paused.
    pub cheat_used: bool,
    pub completion: f32,
    pub paused: bool,
    /// The sound functions' requests to the host's audio, in order, until the host takes them.
    /// A soundset line (`SoundRequest::SoundSet`) is chosen by the host as the exe's backend does
    /// (0x006B5740, sounds.md): COMBAT DEATH (18) forced, any other not while the creature speaks;
    /// the creature's soundset's `sst_<name>` Count by entry and `sse_<name>` StrID at row
    /// entry*100 + variation, a shuffle bag per soundset and entry when Count > 1; the probability
    /// the override where not 0, else ss_types' Probability (times ss_probabilitymodif's at the
    /// Count where BUseProbablityModifier is set), played when at least (rand(100) + 1) / 100.
    pub sounds: Vec<SoundRequest>,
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
    /// SetLoadHint's row and table (default 206, `loadhints`): the loading screen's hint, which the host resolves through
    /// the table's `StrRef` (0x00660EE0; DAOLib dev/script_commands/spells_combat.md). Kept until the next load shows it.
    pub load_hint: Option<(i32, i32)>,
    /// The game's difficulty option (`GameOptions.DifficultyLevel`, 0 casual to 3 nightmare), which the host sets from its options;
    /// `GetGameDifficulty` answers it.
    pub game_difficulty: i32,
    /// The graphics detail option (`VideoOptions.GraphicsDetailLevel`, the ClientOptions attribute at +0x4F0 that
    /// `GetGraphicsDetailLevel`, 0x00654CE0, answers; DAOLib dev/script_commands/actionsys.md), which the host sets from its
    /// options. `_EffectDOT` (effect_dot2_h.nss:154) puts a damage over time's crust (fire's 10) in its EFFECT_INTEGER_VFX
    /// only above 0. Until the host sets it, 3, the game's highest ([I]: CClientOptions' own default is not read).
    pub graphics_detail_level: i32,
    /// StartCharGen's creature and mode (0 creation, 1 level-up), for the host's screen: creation's is the creation screen
    /// over its stage, which the host opens and takes.
    pub start_chargen: Option<(u32, i32)>,
    /// The message boxes scripts asked for (ShowPopup), in order, until the host shows them: one at a time, a box asked for
    /// in a conversation held until it ends (DAOLib src/dao/Gui.cpp, seen in play).
    pub popups: Vec<Popup>,
    /// ShowPartyPickerGUI asked for the party picker (GameModePartyPicker), until the host opens it.
    pub party_picker_asked: bool,
    /// SetDeathHint's row and table (205 `deathhints` unless given; player_core gives 272, `deathhintsrandom`): the death
    /// screen's `GUIDeath.DeathHint`, the row's StrRef (0x00660DC0, DAOLib dev/script_commands/spells_combat.md).
    pub death_hint: Option<(i32, i32)>,
    /// The party's CapturedOnDeath, which ShowDeathScreen sets: the death screen shows its "captured" page.
    pub captured_on_death: bool,
    /// The approval notices AdjustFollowerApproval(bNotify) queued for a pool member (party+0x330's type 8, the floating
    /// "approval changed" text): the follower and the amount, one per follower, until the host's interface takes them.
    pub approval_notices: Vec<(u32, i32)>,
    /// The party's "Items received" alert (`Party.Alerts`' type 3, notifications.gfx's ALERT_ITEMS): raised by an item
    /// added to the party's inventory outside the loading mode and without the global flags 0x2 and 0x4 (`CCParty`'s
    /// OnItemAdded 0x006313A0, then 0x00629620), at most one at a time (0x00628500(3)); until the host's
    /// interface takes it (`take_items_alert`).
    pub items_alert: bool,
    /// The tutorials' control (+0x498 of the module): the pages waiting, `Tutorials.Enabled`, the pause (tutorials.rs).
    pub tutorials: crate::tutorials::TutorialControl,
    /// The standing base mode: the last request for Explore, Combat, Dead, FlyCam or Fixed, which the controller's base slot
    /// (+0x8C) keeps and does not clear when taken (DAOLib dev/TURN_BASED.md). `GameModeGUI`'s leave goes back to it.
    pub base_mode: i32,
    /// The controller's stack of requests (+0x9C), first in first out (0x00641220 inserts at the front, the take reads the
    /// back, 0x00640AB0/0x00640D0F): a stack mode's request and its force, waiting while the current mode takes none (a
    /// script's cutscene: `World::set_game_mode`). Taken before the base slot when the mode is left.
    pub mode_requests: std::collections::VecDeque<ModeRequest>,
    /// Whether the game was already paused when `GameModeGUI` was entered (the mode's +0x94, 0x00718870): its leave unpauses
    /// only if it was not (0x007189A4).
    pub gui_was_paused: bool,
    /// DoAutoSave (513) asked for an autosave: the engine's `SaveGameMessage` (slot -1, kind 1) sent to the save proxy, which the
    /// host answers once (the options' `AutoSave` setting is the host's: the handler tests it before sending).
    pub autosave_asked: bool,
    /// The kind of the loading request the loading mode (GM_LOADING, 9) runs, which is also its state: 2 a saved game's
    /// load, 3 saving, 7 an area transition or character creation's end, 8 a new game (`GameModeLoadingData`, DAOLib
    /// dev/LOAD_EVENTS.md "A request's kind"); 0 for none. DoAutoSave's gate reads it ([`may_autosave`]).
    pub loading_kind: i32,
    /// ShowStartMenu's flag on the music object (`[soundmgr+0x120]`+0x94, written at 0x0066A61D): "end-of-game credits",
    /// set to bShowCredits. The credits' start (0x005BBA20) then plays `music/_EndOfGameCredits`, and their end
    /// (0x005BBB00) puts `music/_menu` back and clears it (DAOLib dev/script_commands/game_modes.md). The host's music
    /// reads it.
    pub end_credits_music: bool,
    /// The GUI scene ShowStartMenu's `GameModePregameData` (+4) has the pregame mode push: 62 (the credits) with
    /// bShowCredits, else -1 for none (0x005DD310). The host's pregame mode takes it.
    pub pregame_scene: i32,
}

/// GM_LOADING, script.ldf's loading mode.
const GM_LOADING: i32 = 9;

/// Whether the game mode controller lets a save be made now (0x006CB740, DAOLib dev/script_commands/players.md "The slot
/// and the gates"): not while a switch to loading (9) is queued (an area transition asked for and not yet begun), nor in
/// the loading mode's state 2 (a saved game's load) or 3 (saving). Every other mode lets it, combat, a conversation, a
/// cutscene and GM_DEAD included: the exe refuses none of them (the proxy's +0x5C, which GM_DEAD turns off, gates manual
/// and quick saves only).
pub fn may_autosave(world: &crate::world::World) -> bool {
    world.area_transition.is_none()
        && !(world.interface.game_mode == GM_LOADING && matches!(world.interface.loading_kind, 2 | 3))
}

impl Default for Interface {
    fn default() -> Self {
        Self {
            game_mode: 0,
            previous_game_mode: -1,
            movies: Vec::new(),
            training_mode: 0,
            story_plot: String::new(),
            max_level: 25,
            party_picker: 0,
            gui_shown: HashSet::new(),
            can_level_up: HashSet::new(),
            auto_level_up: HashMap::new(),
            plot_destinations: Vec::new(),
            explored: HashMap::new(),
            minimap_links: Vec::new(),
            quickbars: HashMap::new(),
            world_map: crate::worldmap::WorldMap::default(),
            achievements: HashSet::new(),
            achievement_names: HashSet::new(),
            achievement_counts: HashMap::new(),
            names: HashMap::new(),
            cheat_used: false,
            completion: 0.0,
            paused: false,
            sounds: Vec::new(),
            store: None,
            crafting: None,
            open_container: None,
            open_container_can_add: false,
            item_upgrade_asked: false,
            fade_map_asked: false,
            slideshow: None,
            party_picker_area: "char_stage".into(),
            party_picker_table: "partypicker".into(),
            load_hint: None,
            game_difficulty: 1,
            graphics_detail_level: 3,
            start_chargen: None,
            popups: Vec::new(),
            party_picker_asked: false,
            death_hint: None,
            captured_on_death: false,
            approval_notices: Vec::new(),
            items_alert: false,
            tutorials: Default::default(),
            base_mode: 0,
            mode_requests: Default::default(),
            gui_was_paused: false,
            autosave_asked: false,
            loading_kind: 0,
            end_credits_music: false,
            pregame_scene: -1,
        }
    }
}

/// Functions of systems Paragon does not have, by number and argument count: their arguments
/// taken, nothing done, nothing returned.
/// A creature's quickbars as its stats' party data keeps them (DAOLib dev/script_commands/inventory.md, SetQuickslot 748 to
/// LockQuickslotBar 329): five bars of 50 slots, each an ability and the item it is used from (OBJECT_INVALID for none),
/// the current bar (+0x1B0) and the lock (the party data's own attribute).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Quickbar {
    /// (bar, slot) to the slot's one record.
    pub slots: HashMap<(i32, i32), QuickSlot>,
    pub current: i32,
    pub locked: bool,
}

/// A quickbar slot, the GUI ability record's one record (DAOLib dev/GUI.md, "The quickbar: ... a slot's item"): its
/// ability, the item it is used from by object id (`SourceItem` +0xB8), and an item slot's copies of that item's tag
/// (+0xC8) and template (+0x118). 0x0062D760 rewrites the copies only while the item exists, so a gone item's stay and
/// its id is kept; the icon (+0x140) and name (+0xF0) the record also copies are the template's (its .uti), read by the
/// interface from `template`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuickSlot {
    pub ability: i32,
    /// `OBJECT_INVALID` for none, or for a loaded slot whose item was not found.
    pub item: u32,
    /// Empty for an ability not an item's.
    pub tag: String,
    pub template: String,
    /// Whether the slot is written with its number: a slot loaded without one (keyed by its index in its list, as the
    /// load 0x0062C3D0 keys it; DAOLib #248) is written back without one; a slot made here always has one, as the
    /// game's writer 0x0062B1E0 writes it.
    pub numbered: bool,
}

impl QuickSlot {
    /// A slot of `ability` used from no item.
    pub fn ability(ability: i32) -> Self {
        Self {
            ability,
            item: OBJECT_INVALID,
            tag: String::new(),
            template: String::new(),
            numbered: true,
        }
    }

    /// Whether the slot is an item's (it has its item's copies), the item there or gone.
    pub fn is_item(&self) -> bool {
        !self.tag.is_empty()
    }
}

/// Whether the slot `slot` of `o`'s current bar may be used now, as the quickbar's refresh asks it (0x0071D1B0 for one
/// record, stepped round-robin by 0x0071D4A0; DAOLib dev/GUI.md, "Which slots are usable"): `CanUseAbility` for the
/// slot's ability with the slot's own item, by its object id only ([`crate::ability::can_use_ability`], whose order is
/// the exe's). Err is the reason the record keeps at +0x64 (a talk-table id; none for a refusal without text, such as a
/// cooldown); an empty slot, or a creature without bars, answers Err(None). `conjuring` is the ability the creature's use
/// is conjuring (the host's).
pub fn quickslot_usable(
    world: &crate::world::World,
    data: Option<&dyn crate::game::Data>,
    o: u32,
    slot: i32,
    conjuring: Option<i32>,
) -> Result<(), Option<i32>> {
    let bar = world.interface.quickbars.get(&o).ok_or(None)?;
    let s = bar.slots.get(&(bar.current, slot)).ok_or(None)?;
    if s.ability == 0 {
        return Err(None);
    }
    crate::ability::can_use_ability(
        world,
        data,
        o,
        s.ability,
        crate::ability::ItemFrom::Slot(s.item),
        conjuring,
    )
    .map(|_| ())
    .map_err(|r| r.reason)
}

/// Whether a creature has the party's per-member data (`CCCreatureStats`+0x1B4: its quickbars, and what IsAbilityAvailable
/// asks for): made when it joins the pool (0x0071CCD0 from `CCParty` 0x0063A020, DAOLib dev/script_commands/inventory.md
/// and stats.md), and kept after, as its quickbars here (whether leaving the pool deletes it was not read).
pub(crate) fn has_party_data(world: &crate::world::World, o: u32) -> bool {
    world.get(o).is_some_and(|c| c.kind == ObjectType::Creature)
        && (world.interface.quickbars.contains_key(&o) || crate::party::in_pool(world, o))
}

/// SetQuickslot's rule (CCCreatureStats 0x0071F230), the script command's (748, 0x0066B690) and the interface's
/// (`GUI.SelectedChar.SetQuickslot`, CCCreature::HandleMessage(SetQuickslotMessage) 0x006A74B0) alike: on the creature's
/// current bar, `slot` (-1 the first free) holds `ability`, used from the item of `tag` in its backpack (empty: none).
pub fn set_quickslot(
    world: &mut crate::world::World,
    data: Option<&dyn crate::game::Data>,
    o: u32,
    slot: i32,
    ability: i32,
    tag: &str,
) {
    // A tag finds the item in the creature's backpack (0x006A6400, by ability and tag); none, nothing.
    let item = if tag.is_empty() {
        OBJECT_INVALID
    } else {
        let found = world.backpack(o).iter().copied().find(|&i| {
            world.get(i).is_some_and(|i| {
                i.tag.eq_ignore_ascii_case(tag) && i.item.as_ref().is_some_and(|d| d.ability == ability)
            })
        });
        match found {
            Some(i) => i,
            None => return,
        }
    };
    // abi_base's UseType 3 (passive) is refused; AbilityType 3 (a skill) is put from slot 9.
    let int = |c: &str| data.and_then(|d| d.m2da_int(1, c, ability, "")).unwrap_or(0);
    let (passive, skill) = (int("UseType") == 3, int("AbilityType") == 3);
    // The item's copies (none for an ability not an item's).
    let mut record = QuickSlot::ability(ability);
    if let Some(i) = (item != OBJECT_INVALID).then(|| world.get(item)).flatten() {
        record.tag = i.tag.clone();
        record.template = i.resref.clone();
    }
    record.item = item;
    let Some(bar) = party_quickbar(world, o) else { return };
    let current = bar.current;
    if ability == 0 {
        // Ability 0 empties the slot (0x0062C0F0).
        bar.slots.remove(&(current, slot));
        return;
    }
    if passive {
        return;
    }
    let slot = if slot == -1 {
        // Nothing if the ability (and item) is on the bar already, else the first free slot.
        if bar
            .slots
            .iter()
            .any(|(&(b, _), v)| b == current && (v.ability, v.item) == (ability, item))
        {
            return;
        }
        let from = if skill { 9 } else { 0 };
        match (from..QUICKSLOTS).find(|s| !bar.slots.contains_key(&(current, *s))) {
            Some(s) => s,
            None => return,
        }
    } else if slot as u32 >= QUICKSLOTS as u32 {
        return;
    } else {
        slot
    };
    bar.slots.insert((current, slot), record);
}

/// A creature's quickbars, where it has them (`has_party_data`).
fn party_quickbar(world: &mut crate::world::World, o: u32) -> Option<&mut Quickbar> {
    if !has_party_data(world, o) {
        return None;
    }
    Some(world.interface.quickbars.entry(o).or_default())
}

/// The bars and the slots in each (party data +0x14C + 20 x bar, `jge 5`; a slot above 49 refused).
pub const QUICKBARS: i32 = 5;
pub const QUICKSLOTS: i32 = 50;

/// The creature local SetPhysicsController writes: the engine's well-known script variable 11, key {0, 0xB} (DAOLib
/// dev/COMBAT.md, "CREATURE_SPAWN_DEAD and PHYSICS_DISABLED in the engine").
pub const PHYSICS_DISABLED: &str = "PHYSICS_DISABLED";

const NOTHING_YET: &[(u16, u8)] = &[
    (599, 5), // TakeScreenshot: the achievement screenshots
    (820, 3), // Screenshot
    (837, 1), // LogStoryEvent: the game's telemetry
    (174, 1), // SendToRunDatabase: the game's telemetry
    (832, 0), // SaveGamePostCampaign
    (322, 2), // SetLoadHint: kept in `load_hint` (the arguments are popped there, before this list)
    // PlayMusic and StopMusic: one handler (0x0065CFD0) that pops the name and does nothing
    // (sounds.md); music is the area's and its music-volume triggers'.
    (484, 1), // PlayMusic
    (332, 0), // RevealCurrentMap: no area map yet
    (364, 2), // ShowAsAllyOnMap
    (805, 2), // SetLookAtEnabled: heads do not track yet
    (803, 3), // FB_SetEffectResource: no post effects driven by scripts yet
    (804, 2), // FB_SetEffectEnabled
    (800, 2), // SetAtmosphere: the atmosphere is the area's alone yet
    (801, 4), // SetAtmosphereRGB: its parameter checked (interface_function)
    (802, 0), // ResetAtmosphere
    (390, 0), // PreloadCharGen: no character generation yet
    (320, 2), // CharGen_ClearAbilityList: done in interface_function
    (846, 1), // CloseQuestGroup: no journal yet
    (843, 3), // BeginTrainingStep: no tutorial GUI
    (848, 2), // HighlightGuiElement
    (849, 1), // SetZoomLevel: the camera is Paragon's own
    (485, 1), // StopMusic
    (361, 1), // SetLoadImage: no loading screen
    (619, 0), // ShowAllCodexEntries: no codex yet
    (850, 1), // RemoveQuest: no journal yet
    (630, 3), // SendOnlineTelemetry: no online services
    (631, 3), // SendOnlineScreenShot
    (639, 5), // UpdateOnlineStatistic
    (852, 1), // OpenJournalPRCTab: no DLC store
    (791, 6), // AddGeneralScoreboardEntry: the scoreboards are shown by no GUI, read by no getter
    (792, 4), // SetChampionshipScoreboardEntry
    (793, 4), // SetTournamentScoreboardEntry
    (16, 0),  // DebugSpawnScriptDebugger: no script debugger
    (338, 2), // DEBUG_SendRawInputEvent: no input is faked
    (339, 2), // DEBUG_SetCursorPosition
];

/// GUIs a script opens, by number, argument count and name: their arguments taken and the GUI
/// named in the log (the screens are the host's, which shows them and tells `gui_opened`; ShowChantersGUI also builds
/// the board, chanters.rs).
const GUIS: &[(u16, u8, &str)] = &[
    (410, 3, "inventory"),               // OpenInventory
    (779, 1, "chanter's board"),         // ShowChantersGUI
    (355, 1, "crafting"),                // ShowCraftingGUI
    (636, 0, "item upgrade"),            // OpenItemUpgradeGUI
    (362, 1, "start menu"),              // ShowStartMenu
    (173, 1, "movie"),                   // PlayMovie
    (632, 1, "slideshow"),               // BeginSlideshow
    (647, 6, "cutscene"),                // LoadCutscene
    (722, 1, "specialization"),          // ShowSpecUnlockedNotification
    (723, 2, "area unlocked"),           // ShowAreaUnlockedNotification
    (749, 2, "floaty icon"),             // ShowFloatyIcon
    (648, 1, "cutscene played"),         // PlayCutscene
    (788, 0, "general scoreboard"),      // ShowGeneralScoreboardGUI
    (789, 0, "championship scoreboard"), // ShowChampionshipScoreboardGUI
    (790, 0, "tournament scoreboard"),   // ShowTournamentScoreboardGUI
];

/// The sound functions `sound_function` answers.
const SOUNDS: &[u16] = &[477, 478, 480, 481, 486, 487, 488, 479];

/// script.ldf's `EVENT_TYPE_GUI_OPENED`, raised with the scene's `GUI_*` id as int 0.
pub const GUI_OPENED: i32 = 84;
const TRAINING_GUI_TACTICS_OPENED: i32 = 1061;
const TRAINING_GUI_LEVELUP_OPENED: i32 = 1062;
const TRAINING_GUI_INVENTORY_OPENED: i32 = 1063;
/// script.ldf's `GUI_INVENTORY`, `GUI_LEVEL_UP` and `GUI_TACTICS`.
const GUI_INVENTORY: i32 = 8;
const GUI_LEVEL_UP: i32 = 46;
const GUI_TACTICS: i32 = 23;

/// The training event a scene raises after EVENT_TYPE_GUI_OPENED, to the player's object
/// (`ShowScene`, 0x0060AEB0, DAOLib dev/GUI.md): the inventory's unless it is a container view, the level-up's,
/// the tactics'.
fn training_event(scene: i32, container: bool) -> Option<i32> {
    match scene {
        GUI_INVENTORY if !container => Some(TRAINING_GUI_INVENTORY_OPENED),
        GUI_LEVEL_UP => Some(TRAINING_GUI_LEVELUP_OPENED),
        GUI_TACTICS => Some(TRAINING_GUI_TACTICS_OPENED),
        _ => None,
    }
}

/// The int 0 of EVENT_TYPE_GUI_OPENED: the scene's id, except the inventory (8) as a container's view, which sends 2
/// (`ShowScene` 0x0060AEB0, GUI.md).
fn gui_opened_int(scene: i32, container: bool) -> i32 {
    if scene == GUI_INVENTORY && container { 2 } else { scene }
}

/// A GUI scene has been shown: the one place a screen opening is told to the scripts. The host calls this where its
/// screen goes up (the engine's `ShowScene(id)`, 0x0060AEB0, which every opening goes through: a script's
/// ShowChantersGUI/OpenStore/OpenInventory, a key's toggle, a mode's own screen). Does nothing for a scene already shown;
/// otherwise raises EVENT_TYPE_GUI_OPENED (84), `scene` its int 0 (script.ldf's `GUI_*`, 22 for the Chanter's board),
/// delivered at once (`AIMaster::DeliverNow`, 0x0064AD80) with the module as sender and receiver and the event's field +4 the
/// module (DAOLib dev/GUI.md, "ShowScene"), then the scene's training event to the
/// controlled creature. Scene 8 (the inventory) as a container view sends int 0 = 2, not 8 ([`gui_opened_int`]). `container` says the inventory is a container's view. Returns whether it was raised.
pub fn gui_opened(f: &mut Functions<'_>, scene: i32, container: bool) -> bool {
    if scene < 0 || !f.world.interface.gui_shown.insert(scene) {
        return false;
    }
    let module = f.world.module();
    let mut e = EventData::new(GUI_OPENED);
    e.creator = module;
    e.target = module;
    e.ints = vec![gui_opened_int(scene, container)];
    if let Err(error) = f.run_on_object(module, e) {
        f.log.push(format!("GUI_OPENED {scene}: {error}"));
    }
    if let Some(kind) = training_event(scene, container) {
        let player = crate::party::controlled(f.world);
        let mut e = EventData::new(kind);
        e.creator = player;
        e.target = player;
        if let Err(error) = f.run_on_object(player, e) {
            f.log.push(format!("training event {kind}: {error}"));
        }
    }
    true
}

/// A GUI scene has been closed or hidden: its shown byte is clear, so opening it again raises the event again.
pub fn gui_closed(world: &mut crate::world::World, scene: i32) {
    world.interface.gui_shown.remove(&scene);
}

impl Functions<'_> {
    /// The objects of a kind and a tag in the controlled creature's area, as the exe walks that
    /// area's object list for ActivateSoundByTag and SetMusicVolumeStateByTag (sounds.md); the
    /// tag compared as the engine compares one: ordinal and case-sensitive over the whole string (`0x004C0DE0` over
    /// std::wstring::compare 0x00414170, whose loop 0x00413800 folds nothing; sounds.md). None with no controlled creature.
    fn in_players_area(&self, kind: ObjectType, tag: &str) -> Vec<u32> {
        let Some(area) = self.world.get(crate::party::controlled(self.world)).map(|o| o.area) else {
            return Vec::new();
        };
        self.world
            .ids()
            .into_iter()
            .filter(|&id| {
                self.world
                    .get(id)
                    .is_some_and(|o| o.kind == kind && o.area == area && o.tag == tag)
            })
            .collect()
    }

    /// A sound function (DAOLib dev/script_commands/sounds.md): what it changes kept on the
    /// objects, what the audio should do queued for the host (`Interface::sounds`). None fails the
    /// script.
    fn sound_function(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        let mut queue = Vec::new();
        match command {
            477 => {
                // PlaySound: at the object's position now; nothing for no object, an area, the
                // module or the party (not CCObjects), or an empty name.
                let o = m.pop_object()?;
                let event = m.pop_string()?.to_string();
                if let Some(x) = self
                    .world
                    .get(o)
                    .filter(|x| !matches!(x.kind, ObjectType::Area | ObjectType::Module | ObjectType::Party))
                    && !event.is_empty()
                {
                    queue.push(SoundRequest::Play {
                        event,
                        area: x.area,
                        position: x.position,
                    });
                }
            }
            478 => {
                let event = m.pop_string()?.to_string();
                queue.push(SoundRequest::Stop { event });
            }
            480 | 481 => {
                // PlaySoundObject (0x0065BD40), StopSoundObject (0x0065BD90): a sound object's
                // playing flag, its Active left as it is (so not saved as on; and an Active sound
                // stopped this way the sound object's tick may start again: the host's).
                let o = m.pop_object()?;
                let play = command == 480;
                if let Some(x) = self.world.get_mut(o).filter(|x| x.kind == ObjectType::Sound) {
                    x.state.insert(SOUND_PLAYING, play.into());
                    queue.push(if play {
                        SoundRequest::StartObject(o)
                    } else {
                        SoundRequest::StopObject(o)
                    });
                }
            }
            486 => {
                let intensity = m.pop_int()?;
                queue.push(SoundRequest::MusicIntensity(intensity as f32));
            }
            487 => {
                // ActivateSoundByTag (0x0065D0C0 over 0x007C2190): each sound object of the tag in
                // the controlled creature's area given Active, any non-zero as 1, and played or
                // stopped where that changes it; the same value again restarts nothing. Sound
                // objects of other areas are not touched.
                let tag = m.pop_string()?;
                let active = m.pop_int()? != 0;
                for id in self.in_players_area(ObjectType::Sound, &tag) {
                    let Some(x) = self.world.get_mut(id) else { continue };
                    if (x.state.get(SOUND_ACTIVE).copied().unwrap_or(1) != 0) == active {
                        continue;
                    }
                    x.state.insert(SOUND_ACTIVE, active.into());
                    x.state.insert(SOUND_PLAYING, active.into());
                    queue.push(if active {
                        SoundRequest::StartObject(id)
                    } else {
                        SoundRequest::StopObject(id)
                    });
                }
            }
            488 => {
                // SetMusicVolumeStateByTag (0x0065D1B0 over 0x00799350): each music-volume
                // trigger of the tag in the controlled creature's area given the state, unchecked.
                let tag = m.pop_string()?;
                let state = m.pop_int()?;
                for id in self.in_players_area(ObjectType::Trigger, &tag) {
                    let Some(x) = self.world.get_mut(id) else { continue };
                    if x.state.get(MUSIC_VOLUME_TRIGGER).copied().unwrap_or(0) == 0 {
                        continue;
                    }
                    x.state.insert(MUSIC_VOLUME_STATE, state);
                    queue.push(SoundRequest::MusicVolumeState { trigger: id, state });
                }
            }
            _ => {
                // PlaySoundSet (0x006624C0): a creature alone; fProbabilityOverride 0 for the
                // tables' probability. Whether a GUI stage's stand-in speaks it instead is the
                // host's.
                let o = m.pop_object()?;
                let entry = m.pop_int()?;
                let probability = m.pop_float()?;
                if self.world.get(o).is_some_and(|x| x.kind == ObjectType::Creature) {
                    queue.push(SoundRequest::SoundSet {
                        creature: o,
                        entry,
                        probability,
                    });
                }
            }
        }
        self.world.interface.sounds.extend(queue);
        Ok(())
    }

    /// An interface, sound or meta function by its number (one `arity` lists).
    /// A creature's quickbars, where it has them (`has_party_data`).
    fn quickbar(&mut self, o: u32) -> Option<&mut Quickbar> {
        if !has_party_data(self.world, o) {
            return None;
        }
        Some(self.world.interface.quickbars.entry(o).or_default())
    }

    /// SetQuickslot (748), GetQuickslot (330), SetQuickslotBar (328) and LockQuickslotBar (329), as DAOLib
    /// dev/script_commands/inventory.md reads them; a creature that never joined the pool (no party data) is ignored.
    fn quickslot_command(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        match command {
            748 => {
                // SetQuickslot (0x0066B690 to CCCreatureStats 0x0071F230): object, slot, ability, the item's tag.
                let o = m.pop_object()?;
                let slot = m.pop_int()?;
                let ability = m.pop_int()?;
                let tag = m.pop_string()?;
                set_quickslot(self.world, self.data, o, slot, ability, &tag);
            }
            330 => {
                // GetQuickslot (0x0066B800, ForScript_GetQuickslot 0x0071C620): the current bar's ability, 0 if none.
                let o = m.pop_object()?;
                let slot = m.pop_int()?;
                let ability = self
                    .quickbar(o)
                    .and_then(|b| b.slots.get(&(b.current, slot)).map(|v| v.ability))
                    .unwrap_or(0);
                m.push(Value::Int(ability));
            }
            328 => {
                // SetQuickslotBar (0x0066BE50 case 0x148, 0x00719AE0): the current bar, when it differs and is below 5
                // (a signed test: a negative bar is stored).
                let o = m.pop_object()?;
                let n = m.pop_int()?;
                if let Some(b) = self.quickbar(o)
                    && n != b.current
                    && n < QUICKBARS
                {
                    b.current = n;
                }
            }
            _ => {
                // LockQuickslotBar (0x0066BE50 case 0x149, 0x00719AC0): locked when bLock > 0.
                let o = m.pop_object()?;
                let lock = m.pop_int()?;
                if let Some(b) = self.quickbar(o) {
                    b.locked = lock > 0;
                }
            }
        }
        Ok(())
    }

    /// The console's Execute (slot 4, 0x008425C0, the console 0x008445D0; DAOLib dev/script_commands/actionsys.md,
    /// DEBUG_ConsoleCommand, read 2026-10-29 by lib-agent-2): an empty line answers ""; otherwise the line is split at its
    /// first whitespace (space, tab or newline, 0x00AF029C), the command word lower-cased and looked up among the registered ones,
    /// which the shipped exe has three of (`RegisterConsoleCommand` 0x00844920's call sites): `refreshmoduleresources`,
    /// `addrecipe` and `runscript`, each handed the text after the whitespace. Any other answers
    /// `ERROR: Cannot execute function "<the whole line>"` (0x00B2B128 and 0x00B2B16C, joined at 0x008427D4). With the
    /// flag 0 the console prints the answer (its slot 12): there is no console here, so it is logged.
    pub(crate) fn console_command(&mut self, line: &str) -> Result<String, String> {
        const SPACE: [char; 3] = [' ', '\t', '\n'];
        if line.is_empty() {
            return Ok(String::new());
        }
        let (word, rest) = line.split_once(SPACE).unwrap_or((line, ""));
        let answer = match word.to_ascii_lowercase().as_str() {
            // 0x00616A90: answers its line. The module's resources are not cached here (the host reads the install's on
            // each load), so there is nothing to refresh [I: the refresh itself was not read].
            "refreshmoduleresources" => "Module Resources Refreshed".to_owned(),
            // 0x00616C70: the answer is first the usage; with a non-empty argument (0x004C0E80) and the party's inventory
            // (party +0x20C) the argument's int (ForScript_StringToInt) is learnt (`Inventory::LearnRecipe` 0x007408B0:
            // appended unless known) and the answer is "Added recipe %d".
            "addrecipe" => {
                if rest.is_empty() || self.world.get(self.world.party()).is_none() {
                    "AddRecipe [recipe ID]".to_owned()
                } else {
                    let id = crate::functions::leading_int(rest);
                    if !self.world.recipes.contains(&id) {
                        self.world.recipes.push(id);
                    }
                    format!("Added recipe {id}")
                }
            }
            // 0x006D8130 (read here, GOG): the script is the argument up to its first whitespace; "<it>.ncs" not found
            // (Resources::Find 0x004C5E40 at 0x006D8277) answers "Failure: No such script" (0x00B11444); else it is run
            // at once (`CVirtualMachine::RunScript` 0x00A31E70 at 0x006D8409) on the controlled creature
            // (`[[app+0xD0]+0x5C]`, valid when not -1), with no event, and the answer is "Success" (0x00ADE42C) whatever
            // the run did. With no module (0x005D4FC0) it answers "FAILURE" (0x00B03B0C), which a running script never
            // meets. Not done: the text after the script's name is set as a module local string (0x00703E30 at
            // 0x006D83ED) [I: the variable's name was not read].
            "runscript" => {
                let name = rest.split_once(SPACE).map_or(rest, |(name, _)| name);
                let caller = crate::party::controlled(self.world);
                let found = self
                    .scripts
                    .as_deref_mut()
                    .and_then(|scripts| scripts.load(name).map(|script| (script, scripts)));
                match found {
                    None => "Failure: No such script".to_owned(),
                    Some((script, scripts)) => {
                        let mut inner = Functions {
                            world: &mut *self.world,
                            log: Vec::new(),
                            event: None,
                            scripts: Some(scripts),
                            data: self.data,
                        };
                        let mut machine = Machine::default();
                        machine.caller = caller;
                        let result = machine.run(&script, &mut inner);
                        self.log.append(&mut inner.log);
                        result.map_err(|e| format!("in {e}"))?;
                        "Success".to_owned()
                    }
                }
            }
            _ => format!("ERROR: Cannot execute function \"{line}\""),
        };
        self.log.push(format!("console: {line}: {answer}"));
        Ok(answer)
    }

    pub(crate) fn interface_function(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        if command == 801 {
            // SetAtmosphereRGB (0x00664D60, DAOLib dev/script_commands/Party.md): the sun's (20),
            // the clouds' (21) and the fog's (23) colour on the controlled creature's area, which
            // the atmosphere here does not take yet; any other parameter fails the script (the
            // handler returns -640).
            let param = m.pop_int()?;
            for _ in 0..3 {
                m.pop_float()?;
            }
            if !matches!(param, 20 | 21 | 23) {
                return Err(format!("SetAtmosphereRGB: parameter {param} is not a colour"));
            }
            return Ok(());
        }
        if command == 385 {
            // SetAutoLevelUp (0x00719B10, DAOLib dev/script_commands/inventory.md): the int as
            // given on the creature's party data, which only a member of the party pool has: the pool join
            // 0x0063A020 calls SetAutoLevelUp at 0x0063A0C1, before EnsurePartyData at 0x0063A11C makes the data, so on a
            // first join it does nothing (inventory.md); nothing for a creature not of the pool.
            let o = m.pop_object()?;
            let auto = m.pop_int()?;
            if crate::party::pool(self.world).contains(&o) {
                self.world.interface.auto_level_up.insert(o, auto);
            }
            return Ok(());
        }
        if command == 840 {
            // GetMaxLevel (0x00662F00, inventory.md): the last row index of the experience table
            // (164) whose XP is at most properties.gda's (98) Max for experience (row 19), as the
            // party's constructor works it out; the interface's 25 with no tables at hand.
            let level = self.data.and_then(|d| {
                let cap = d.m2da_float(98, "Max", 19, "")?;
                let rows = d.m2da_rows(164, "")?;
                (0..rows).rev().find(|&i| {
                    d.m2da_row_id(164, i, "")
                        .and_then(|id| d.m2da_int(164, "XP", id, ""))
                        .is_some_and(|xp| xp as f32 <= cap)
                })
            });
            m.push(Value::Int(level.unwrap_or(self.world.interface.max_level)));
            return Ok(());
        }
        if command == 844 {
            // SetGameCompletionPercentage (0x0073BF80, inventory.md): clamped to 0..100, NaN 100.
            let p = m.pop_float()?;
            self.world.interface.completion = if p.is_nan() { 100.0 } else { p.clamp(0.0, 100.0) };
            return Ok(());
        }
        if command == 320 {
            // CharGen_ClearAbilityList (0x0071F160, DAOLib dev/script_commands/spells_combat.md):
            // a creature's abilities of a type removed, by abi_base's AbilityType: 0 for talents,
            // spells and skills (1 to 3), 1 to 3 that one alone; items (4) and any other type
            // nothing. With no tables at hand an ability's type is not known and it is kept.
            let o = m.pop_object()?;
            let kind = m.pop_int()?;
            let types: &[i32] = match kind {
                0 => &[1, 2, 3],
                1 => &[1],
                2 => &[2],
                3 => &[3],
                _ => &[],
            };
            let data = self.data;
            let type_of = |a: i32| data.and_then(|d| d.m2da_int(1, "AbilityType", a, ""));
            if let Some(c) = self.world.get_mut(o).filter(|c| c.kind == ObjectType::Creature) {
                c.abilities.retain(|&a| !type_of(a).is_some_and(|t| types.contains(&t)));
            }
            return Ok(());
        }
        if command == 185 {
            // EnableWeaponTrail (0x006A01B0): the flag kept on a creature with a model; the host switches its weapons'
            // trails by it.
            let o = m.pop_object()?;
            let on = m.pop_int()?;
            if let Some(c) = self.world.get_mut(o).filter(|c| c.kind == ObjectType::Creature) {
                c.creature.weapon_trail = on != 0;
            }
            return Ok(());
        }
        if matches!(command, 748 | 330 | 328 | 329) {
            return self.quickslot_command(m, command);
        }
        if command == 839 {
            // SetPhysicsController (0x0066BE50, case at 0x0066C01D; DAOLib dev/script_commands/effect_access.md, the key
            // read in dev/COMBAT.md "PHYSICS_DISABLED"): on a creature alone, its local PHYSICS_DISABLED (the engine's
            // well-known variable {0, 0xB}) set to !bEnable through ForScript_SetLocalInt (0x0066C046), then the
            // capsule controller (+0x770) built or destroyed: Paragon has no physics controller, so the variable is all.
            // The write's create flag is 0 (effect_access.md "The create flag": the finder 0x00703BF0 adds a record
            // only on a miss with create set, 0x00703C08), so 839 never creates PHYSICS_DISABLED: it writes it only
            // where the creature already has it (the template loader 0x00704240 and the engine's 0x007BC4DB and
            // 0x007F457A create it), and builds or removes the controller either way.
            let o = m.pop_object()?;
            let enable = m.pop_int()?;
            if let Some(v) = self
                .world
                .get_mut(o)
                .filter(|c| c.kind == ObjectType::Creature)
                .and_then(|c| c.locals.ints.get_mut(PHYSICS_DISABLED))
            {
                *v = i32::from(enable == 0);
            }
            return Ok(());
        }
        if command == 182 {
            // SetSoundSet(oCreature, sSoundSet) (`ScriptCommand::SETSOUNDSET` 0x00664350): the object, then the string;
            // a creature (GetCreatureById) takes it as its set and its default (`ForScript_SetSoundSet`, flag 1).
            let o = m.pop_object()?;
            let name = m.pop_string()?.to_string();
            crate::creature::set_sound_set(self.world, o, &name, true);
            return Ok(());
        }
        if command == 322 {
            let hint = m.pop_int()?;
            let table = m.pop_int()?;
            self.world.interface.load_hint = Some((hint, table));
            return Ok(());
        }
        if let Some(&(_, args)) = NOTHING_YET.iter().find(|n| n.0 == command) {
            for _ in 0..args {
                m.pop()?;
            }
            return Ok(());
        }
        if command == 530 {
            let mode = m.pop_int()?;
            self.world.set_game_mode(mode, false);
            return Ok(());
        }
        if command == 647 {
            // LoadCutscene(rCutscene, oPlayer, bPlayImmediately, aTags, aReplacements,
            // bActorsHaveWeapons): the cutscene is loaded and plays at once, in GM_CUTSCENE (5),
            // PlayCutscene doing nothing after (DAOLib dev/CUTSCENES.md); the host plays it and runs
            // its end script. oPlayer, bPlayImmediately and bActorsHaveWeapons are popped and not
            // used; each tag of aTags is the actor whose mapping tag it is, played by the object
            // at the same place of aReplacements (lib-agent-2's reading, 0x007E3390).
            let cutscene = m.pop_string()?.to_string();
            m.pop()?;
            m.pop()?;
            let tags = m.pop()?;
            let objects = m.pop()?;
            m.pop()?;
            let replacements = match (tags, objects) {
                (Value::Array(_, tags), Value::Array(_, objects)) => tags
                    .iter()
                    .zip(&objects)
                    .filter_map(|(t, o)| match (t, o) {
                        (Value::String(t), Value::Object(o)) => Some((t.to_string(), *o)),
                        _ => None,
                    })
                    .collect(),
                _ => Vec::new(),
            };
            self.world.load_cutscene(cutscene, replacements);
            return Ok(());
        }
        if command == 746 {
            // StartCharGen(oCreature, nMode, bImportEnabled) (0x0066B0E0, DAOLib dev/CHARGEN.md): mode 0 publishes the
            // creature as `CharGenCreature`, opens the creation screen (GUI screen 1) and asks for game mode 11 (character
            // creation); mode 1 opens the level-up screen (0x2E). The screen and the mode are the host's, which takes the
            // request (a creation already made, as PARAGON_NEW_GAME makes one, leaves it unanswered).
            let creature = m.pop_object()?;
            let mode = m.pop_int()?;
            m.pop_int()?;
            self.world.interface.start_chargen = Some((creature, mode));
            self.log.push(format!("gui: character creation, mode {mode}"));
            return Ok(());
        }
        if command == 362 {
            // ShowStartMenu (0x0066A5A0, DAOLib dev/script_commands/game_modes.md): the game
            // unpaused (0x005DD310, SetPaused(false, false)), then SetGameMode(8) asked for, unforced; entering
            // GameModePregame (0x0064CB50) tears the module down first (0x005D6A50). The music object's byte +0x94
            // (0x0066A61D) is set to bShowCredits: "end-of-game credits", which the credits' start (0x005BBA20) plays
            // `music/_EndOfGameCredits` for (`end_credits_music`). The pregame data's scene (+4) is 62, the credits, with
            // bShowCredits, else -1 (`pregame_scene`). A pending module (g_eclipseGame+0xF0) would be loaded in
            // PREGAME's place, but only `-autologin` or command.ini writes it (0x00404B10), so a normal game always
            // takes the PREGAME path (game_modes.md "Byte and pending module"); the telemetry is not sent. The
            // credits' scene and the main menu are the host's.
            let credits = m.pop_int()? != 0;
            self.world.interface.end_credits_music = credits;
            self.world.interface.pregame_scene = if credits { 62 } else { -1 };
            self.world.interface.paused = false;
            self.world.set_game_mode(8, false);
            self.log.push(if credits {
                "gui: start menu, credits first".to_owned()
            } else {
                "gui: start menu".to_owned()
            });
            return Ok(());
        }
        if command == 410 {
            // OpenInventory(oObject, oPlayer, bCanAddItems) (0x0065FA40, DAOLib dev/PLACEABLES.md, "Containers and the
            // loot panel"; dev/script_commands/inventory.md): nothing unless oObject is an object (GetObjectById
            // 0x005D5BE0), oPlayer a creature (GetCreatureById 0x005D58C0) and oObject has an inventory (its vtable +0x34,
            // 0x00750EC0 = this+0x440 for a creature, a placeable or a store; null for the rest). A placeable (vtable
            // +0x24) gets +0x618 = !bCanAddItems, what the emptied-container check reads (loot.rs). Then
            // `GUI::ShowContainerGUIMessage(oObject, bCanAddItems != 0)` (0x0064DC00) to the GUI system: the inventory
            // (scene 8) as the container's view (0x0060C670), the host's.
            let container = m.pop_object()?;
            let player = m.pop_object()?;
            let can_add = m.pop_int()? != 0;
            let opener = self.world.get(player).is_some_and(|p| p.kind == ObjectType::Creature);
            let kind = self.world.get(container).map(|o| o.kind);
            let inventory = matches!(
                kind,
                Some(ObjectType::Creature | ObjectType::Placeable | ObjectType::Store)
            );
            if opener && inventory {
                if kind == Some(ObjectType::Placeable)
                    && let Some(o) = self.world.get_mut(container)
                {
                    o.state.insert(crate::loot::CANNOT_ADD, i32::from(!can_add));
                }
                self.world.interface.open_container = Some(container);
                self.world.interface.open_container_can_add = can_add;
            }
            self.log.push("gui: inventory".to_owned());
            return Ok(());
        }
        if command == 636 {
            // OpenItemUpgradeGUI (0x0065AC40, DAOLib dev/script_commands/stores.md): no arguments, no conditions:
            // `SetFullScreenGUIMessage("ItemUpgrade")` to the GUI system (0x0060B260: the scene by name, 0x25, GUI mode 3,
            // the scene opened), the host's.
            self.world.interface.item_upgrade_asked = true;
            self.log.push("gui: item upgrade".to_owned());
            return Ok(());
        }
        if command == 309 {
            // OpenFadeMap (0x00665010, DAOLib dev/script_commands/arrays.md): only with a module (0x005D57E0), then
            // `ForScript_OpenFadeMap` (0x007000A0): `SetFullScreenGUIMessage("FadeMap")` (scene 0x1F, GUI mode 3), the
            // host's.
            if self.world.get(self.world.module()).is_some() {
                self.world.interface.fade_map_asked = true;
            }
            self.log.push("gui: fade map".to_owned());
            return Ok(());
        }
        if command == 632 {
            // BeginSlideshow(rConversation) (0x0065DC30, DAOLib dev/script_commands/dialog.md, dev/PLOTS.md): the name cut
            // at the first '.', a conversation built from it with no participants and forced (0x0068CEE0(-1, -1, name,
            // 1)) and game mode 4 asked for with it (0x006414A0); building it is the host's, which drops a conversation it
            // cannot build (nothing happens, the script goes on).
            let name = m.pop_string()?;
            let stem = name.split('.').next().unwrap_or_default().to_owned();
            self.log.push(format!("gui: slideshow {stem}"));
            self.world.interface.slideshow = Some(stem);
            return Ok(());
        }
        if command == 173 {
            // PlayMovie(sMovie) (0x0065ECB0, ForScript_PlayMovie 0x006DC680, DAOLib
            // dev/script_commands/cutscene.md): the name as given is queued when it is not empty
            // and the game asks for mode 10; the host plays the queue (paragon's video.rs) and puts
            // the mode back as it empties.
            let name = match m.pop()? {
                Value::String(s) | Value::Resource(s) => s.to_string(),
                _ => String::new(),
            };
            if !name.is_empty() {
                self.world.interface.movies.push(name.clone());
                self.world.set_game_mode(10, false);
            }
            self.log.push(format!("gui: movie {name}"));
            return Ok(());
        }
        if command == 355 {
            // ShowCraftingGUI(nCraftingSkillID) (0x00663AB0, crafting.rs): a skill of 0 does nothing; any other is the
            // crafting scene's Skill, and the screen is opened unless it is up already (the host's).
            let skill = m.pop_int()?;
            if skill != 0 {
                self.world.interface.crafting = Some(skill);
            }
            self.log.push(format!("gui: crafting {skill}"));
            return Ok(());
        }
        if command == 779 {
            // ShowChantersGUI(nBoard): the board is built for the screen (chanters.rs).
            let board = m.pop_int()?;
            self.show_chanters(board);
            self.log.push(format!("gui: chanter's board {board}"));
            return Ok(());
        }
        if let Some(&(_, args, name)) = GUIS.iter().find(|g| g.0 == command) {
            // The first argument, where it is a name, says which (the movie, the cutscene, ...).
            let mut what = String::new();
            for i in 0..args {
                if let (0, Value::String(s) | Value::Resource(s)) = (i, m.pop()?) {
                    what = s.to_string();
                }
            }
            self.log.push(if what.is_empty() {
                format!("gui: {name}")
            } else {
                format!("gui: {name} {what}")
            });
            return Ok(());
        }
        if SOUNDS.contains(&command) {
            return self.sound_function(m, command);
        }
        if command == 321 {
            // SetDeathHint(nDeathHint, n2DAReference = 205): kept for the death screen, which resolves it.
            let hint = m.pop_int()?;
            let table = m.pop_int()?;
            self.world.interface.death_hint = Some((hint, table));
            return Ok(());
        }
        if command == 771 {
            // ShowDeathScreen(bCaptured) (0x00660D60, DAOLib dev/script_commands/spells_combat.md): CapturedOnDeath is
            // 1 alone, then the game mode dead (2) always; the screen is the host's (GameModeDead shows GUIDeath).
            let captured = m.pop_int()? == 1;
            self.world.interface.captured_on_death = captured;
            self.world.set_game_mode(2, false);
            self.log
                .push(format!("gui: death screen{}", if captured { ", captured" } else { "" }));
            return Ok(());
        }
        if command == 513 {
            // DoAutoSave (0x00660B20, DAOLib dev/script_commands/players.md): nothing popped, 0 returned; with the options'
            // AutoSave on a SaveGameMessage (slot -1, kind 1: autosave, empty name) goes straight to the save proxy
            // (Messages::Send), which asks the mode controller at once (0x006CB740, `may_autosave`: refused only around
            // loading) and writes later. The setting is the host's; it takes the request (`take_autosave`), tests it and
            // picks the slot (players.md "The slot and the gates").
            if may_autosave(self.world) {
                self.world.interface.autosave_asked = true;
            }
            return Ok(());
        }
        if command == 794 {
            // ShowPartyPickerGUI (0x006635E0, DAOLib dev/script_commands/inventory.md "Which modes take it", corrected
            // 2026-10-23): ShowPartyPickerMessage always goes to the mode at index 0 (explore), whatever the mode, whose
            // handler (0x007183A0) only asks SetGameMode(12, 0, 0), with no test of the mode: taken at once from explore,
            // combat or GUI, and under a conversation or a cutscene (not interruptible) it waits until they end [I].
            // Asked for here; the host's party picker (GameModePartyPicker) opens it when it may, keeping the request.
            self.world.interface.party_picker_asked = true;
            self.log.push("gui: party picker".into());
            return Ok(());
        }
        if command == 447 {
            // OpenStore (0x0065A8B0, DAOLib dev/script_commands/stores.md): a store object alone
            // is sent OpenStoreMessage, which opens the full-screen GUI `Store` (GUI mode, which
            // pauses) over it; anything else nothing. The GUI, its prices and its buying and
            // selling are the host's.
            let store = m.pop_object()?;
            if self.world.get(store).is_some_and(|o| o.kind == ObjectType::Store) {
                self.world.interface.store = Some(store);
                self.log.push("gui: store".into());
            }
            return Ok(());
        }
        if command == 858 {
            // SetPartyPickerStage (0x0065F8F0, DAOLib dev/script_commands/plotman.md): the stage
            // area's name, then the table's, into the module, unchecked. The party picker's GUI
            // and stage are the host's.
            let area = m.pop_string()?.to_string();
            let table = m.pop_string()?.to_string();
            self.world.interface.party_picker_area = area;
            self.world.interface.party_picker_table = table;
            return Ok(());
        }
        if command == 750 {
            // SetStoryPlot (0x00663DA0, plotman.md): the plot's resref, by GUID or resref, as the
            // journal's story plot; "" for a plot not known, which clears it.
            let plot = m.pop_string()?;
            let resref = self.plot(&plot).map(|p| p.resref.clone()).unwrap_or_default();
            self.world.interface.story_plot = resref;
            return Ok(());
        }
        if command == 307 {
            // SetLocName (0x00664440, DAOLib dev/script_commands/bio_appearance.md): the object's
            // name attribute (+0xD4) given the string id with its text empty, so a name SetName
            // gave it is gone; the strref is not checked. Nothing for no object. GetNameStrref (838,
            // 0x00669370) reads the dword at object+0xE4, the strref of the same +0xD4 attribute (objects.md; that it is
            // the LocName is inferred there).
            let o = m.pop_object()?;
            let id = m.pop_int()?;
            if let Some(x) = self.world.get_mut(o) {
                x.strings.remove("name");
                x.state.insert("name_strref", id);
                self.world.interface.names.insert(o, id);
            }
            return Ok(());
        }
        if self.world_map_command(command, m)? {
            return Ok(());
        }
        if command == 704 {
            // DEBUG_ConsoleCommand (0x0064E990): the console's Execute (slot 4, 0x008425C0) with the flag 0, its answer
            // pushed.
            let line = m.pop_string()?;
            let answer = self.console_command(&line)?;
            m.push(Value::String(Arc::from(answer)));
            return Ok(());
        }
        let ui = &mut self.world.interface;
        match command {
            179 => {
                let id = m.pop_int()?;
                let s = self.data.and_then(|d| d.string(id)).unwrap_or_default();
                m.push(Value::String(Arc::from(s)));
            }
            744 => {
                // DisplayFloatyMessage (oCreature, sMessage, nStyle, nColour, nDuration).
                m.pop_object()?;
                let text = m.pop_string()?;
                m.pop_int()?;
                m.pop_int()?;
                m.pop_float()?;
                self.log.push(format!("floaty: {text}"));
            }
            770 => {
                // DisplayPortraitMessage (oPlayerCreature, sMessage, nColour).
                m.pop_object()?;
                let text = m.pop_string()?;
                m.pop_int()?;
                self.log.push(format!("portrait: {text}"));
            }
            747 => {
                // DisplayStatusMessage (sMessage, nColour).
                let text = m.pop_string()?;
                m.pop_int()?;
                self.log.push(format!("status: {text}"));
            }
            323 => {
                // ShowPopup(nMessageStrRef, nPopupType, oOwner, bShowInputField, nDefaultInputStrRef) (0x00663810,
                // DAOLib dev/script_commands/inventory.md): type 0 shows nothing; any other is queued for the host's popup
                // layer, which answers it with EVENT_TYPE_POPUP_RESULT on the module (`Popup`).
                let message = m.pop_int()?;
                let kind = m.pop_int()?;
                let owner = m.pop_object()?;
                let input = m.pop_int()? != 0;
                let default_input = m.pop_int()?;
                let text = self
                    .data
                    .and_then(|d| d.string(message))
                    .unwrap_or_else(|| message.to_string());
                self.log.push(format!("popup: {text}"));
                if kind != 0 {
                    ui.popups.push(Popup {
                        message,
                        kind,
                        owner,
                        input,
                        default_input,
                    });
                }
            }
            809 => {
                // ReadIniEntry: DragonAge.ini is not read; every entry is empty.
                m.pop_string()?;
                m.pop_string()?;
                m.push(Value::String(Arc::from("")));
            }
            842 => ui.training_mode = m.pop_int()?,
            760 => {
                let o = m.pop_object()?;
                if m.pop_int()? != 0 {
                    ui.can_level_up.insert(o);
                } else {
                    ui.can_level_up.remove(&o);
                }
            }
            633 => {
                let o = m.pop_object()?;
                m.push(Value::Int(ui.can_level_up.contains(&o).into()));
            }
            384 => {
                let o = m.pop_object()?;
                m.push(Value::Int(ui.auto_level_up.get(&o).copied().unwrap_or(0)));
            }
            311 => ui.party_picker = m.pop_int()?,
            312 => m.push(Value::Int(ui.party_picker)),
            652 => {
                // SetMapPinState (0x0065ED90, DAOLib dev/script_commands/waypatches.md): a
                // waypoint's MapNoteEnabled, any non-zero as 1; anything not a waypoint, nothing.
                // Whether the map shows it (the engine's shown-pins list: HasMapNote set, in the
                // player's area) is the map's to judge.
                let pin = m.pop_object()?;
                let on = m.pop_int()? != 0;
                // The waypoint's own MapNoteEnabled (+0x444), which the area's placing and a save set as it loads.
                if let Some(o) = self.world.get_mut(pin).filter(|o| o.kind == ObjectType::Waypoint) {
                    o.state.insert("map_note_enabled", on.into());
                }
            }
            653 => {
                // GetMapPinState (0x0065EE00, waypatches.md): a waypoint's MapNoteEnabled as set,
                // else its template's ("map_note_enabled" where the host gives it, else 0); -1 for
                // anything not a waypoint.
                let pin = m.pop_object()?;
                let v = match self.world.get(pin).filter(|o| o.kind == ObjectType::Waypoint) {
                    None => -1,
                    Some(o) => o.state.get("map_note_enabled").copied().unwrap_or(0),
                };
                m.push(Value::Int(v));
            }
            616 => {
                let id = m.pop_int()?;
                ui.achievements.insert(id);
            }
            603 => {
                let id = m.pop_int()?;
                m.push(Value::Int(ui.achievements.contains(&id).into()));
            }
            617 => {
                // The count is kept; the thresholds are the platform's and not read, so an
                // increment never unlocks one.
                let id = m.pop_int()?;
                let by = m.pop_int()?;
                *ui.achievement_counts.entry(id).or_default() += by;
                m.push(Value::Int(0));
            }
            638 => {
                let name = m.pop_string()?;
                ui.achievement_names.insert(name.to_string());
            }
            629 => {
                let name = m.pop_string()?;
                m.push(Value::Int(ui.achievement_names.contains(&*name).into()));
            }
            627 => ui.cheat_used = true,
            188 => ui.paused = m.pop_int()? != 0,
            // GetTime: the timer's running total in seconds (the scripts' AI timers count seconds). A load leaves it
            // alone (`WorldTimer::Load` sets the day and ms offsets, not the total: DAOLib dev/SAVES.md).
            705 => m.push(Value::Int(self.world.now as i32)),
            // GetPlayTime: this playthrough's seconds, from the save's time played.
            830 => m.push(Value::Int(self.world.play_time() as i32)),
            // GetPRCEnabled (0x0066D6D0, DAOLib dev/script_commands/item_prop.md): the add-in of that UID
            // (exactly as given) installed, enabled and authorised. Here: installed, enabled in AddIns.xml and its
            // content readable (core's Index::Whole), Paragon's stand-in for "authorised": an add-in whose archives
            // can't be read can't be played. "" or an unknown UID: 0.
            828 => {
                let uid = m.pop_string()?;
                let whole = !uid.is_empty() && self.data.is_some_and(|d| d.addin_whole(&uid));
                m.push(Value::Int(whole.into()));
            }
            // LinkAreaMiniMaps (`CCModule::ForScript_LinkAreaMiniMaps` 0x00602AF0): the pair is kept, as the module keeps
            // it (+0x340), for the explored ground to be shared (the host reads the pairs as an area loads); FALSE.
            357 => {
                let a = m.pop_string()?.to_ascii_lowercase();
                let b = m.pop_string()?.to_ascii_lowercase();
                let links = &mut self.world.interface.minimap_links;
                if !links.contains(&(a.clone(), b.clone())) {
                    links.push((a, b));
                }
                m.push(Value::Int(0));
            }
            // CreatePool: no pools; FALSE, the creatures being placed as the area places them.
            213 => {
                m.pop()?;
                m.pop_int()?;
                m.push(Value::Int(0));
            }
            310 => {
                let id = m.pop_int()?;
                self.log.push(format!("tutorial: {id}"));
            }
            // SetMapPatchState, GetMapPatchState: the exe registers a null function for 649 and
            // 650 (as COMMAND_SETAREAPROPERTIES and COMMAND_SETMAXITEMSTACKSIZE), so its
            // ExecuteCommand (0x0064DD60) answers -642 before popping anything and the calling
            // script aborts, whatever the arguments (DAOLib dev/script_commands/waypatches.md).
            // No shipped script calls them; there are no map patches.
            649 | 650 => {
                return Err(format!(
                    "script function {command} has no implementation in the game (-642): the script aborts"
                ));
            }
            // GetPlayerMapPatch, GetPlayerMapPin: the nth object of the tag, the one player's
            // areas being the world's.
            651 | 654 => {
                m.pop_object()?;
                let tag = m.pop_string()?;
                let nth = m.pop_int()?;
                let found = usize::try_from(nth).ok().and_then(|n| self.world.by_tag(&tag, n));
                m.push(Value::Object(found.unwrap_or(OBJECT_INVALID)));
            }
            618 => {
                let id = m.pop_int()?;
                m.push(Value::Int(ui.achievement_counts.get(&id).copied().unwrap_or(0)));
            }
            // GetPlatform: PLATFORM_PC.
            694 => m.push(Value::Int(1)),
            // GetOnlineStatistic: no online services; nothing counted.
            640 => {
                m.pop_string()?;
                m.pop_int()?;
                m.push(Value::Float(0.0));
            }
            // BuyDownload, IsPRC: no DLC store to send to, no add-in loaded; FALSE.
            831 => {
                m.pop_string()?;
                m.push(Value::Int(0));
            }
            857 => {
                m.pop_string()?;
                m.pop_int()?;
                m.push(Value::Int(0));
            }
            // GetGraphicsDetailLevel: the host's option.
            851 => m.push(Value::Int(self.world.interface.graphics_detail_level)),
            // The options, not kept: debug helpers off, auto-pause off, special move floaties not shown, plot assist off
            // (GAME_PLOT_ASSIST_OFF); no DLC store (IsPRCAvailable).
            331 | 189 | 601 | 602 | 836 => m.push(Value::Int(0)),
            _ => unreachable!("arity() lists only these"),
        }
        Ok(())
    }
}

/// The arguments the interface and meta functions take (script.ldf).
pub(crate) fn arity(command: u16) -> Option<u8> {
    if let Some(&(_, args)) = NOTHING_YET.iter().find(|n| n.0 == command) {
        return Some(args);
    }
    if let Some(&(_, args, _)) = GUIS.iter().find(|g| g.0 == command) {
        return Some(args);
    }
    Some(match command {
        840 | 312 | 513 | 794 | 757 | 309 | 387 | 697 | 627 | 705 | 830 | 331 | 851 | 189 | 601 | 602 | 836 | 694 => 0,
        // StartCharGen
        746 => 3,
        // OpenStore, StopSound, PlaySoundObject, StopSoundObject, SetMusicIntensity
        447 | 478 | 480 | 481 | 486 | 771 => 1,
        // PlaySound, SetMusicVolumeStateByTag, SetPartyPickerStage
        477 | 488 | 858 | 321 => 2,
        182 => 2, // SetSoundSet
        479 => 3, // PlaySoundSet
        179 | 704 | 530 | 842 | 750 | 633 | 384 | 311 | 653 | 755 | 756 | 752 | 616 | 603 | 638 | 629 | 844 | 188
        | 828 | 310 | 650 | 618 | 831 => 1,
        185 | 809 | 747 | 760 | 385 | 652 | 754 | 617 | 307 | 487 | 357 | 213 | 330 | 649 | 600 | 640 | 857 | 328
        | 329 | 839 => 2,
        770 | 753 | 651 | 654 | 696 => 3,
        748 => 4,
        744 | 323 => 5,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::machine::{Op, Script};
    use crate::world::World;

    #[test]
    fn a_scene_raises_gui_opened_once_until_closed() {
        let mut w = World::default();
        let mut f = Functions::new(&mut w);
        assert!(gui_opened(&mut f, 22, false));
        assert!(!gui_opened(&mut f, 22, false));
        assert!(gui_opened(&mut f, 9, false));
        gui_closed(f.world, 22);
        assert!(gui_opened(&mut f, 22, false));
        assert!(!gui_opened(&mut f, -1, false));
        assert_eq!(
            (
                gui_opened_int(8, true),
                gui_opened_int(8, false),
                gui_opened_int(9, true)
            ),
            (2, 8, 9)
        );
        assert_eq!(training_event(8, false), Some(1063));
        assert_eq!(training_event(8, true), None);
        assert_eq!(
            (training_event(46, false), training_event(23, false)),
            (Some(1062), Some(1061))
        );
        assert_eq!(training_event(22, false), None);
    }

    fn run(world: &mut World, ops: Vec<Op>) -> (Vec<String>, Vec<Value>) {
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let mut functions = Functions::new(world);
        machine.run(&script, &mut functions).unwrap();
        let log = functions.log;
        (log, machine.stack().to_vec())
    }

    fn int(i: i32) -> Op {
        Op::Const(Value::Int(i))
    }

    fn s(text: &str) -> Op {
        Op::Const(Value::String(Arc::from(text)))
    }

    struct Bark;

    impl crate::events::Scripts for Bark {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            (name == "bark").then(|| {
                Arc::new(Script::assemble(
                    "bark",
                    vec![int(0), s("barked"), Op::Action { command: 2, args: 2 }, Op::Retn],
                ))
            })
        }
    }

    /// #44: DEBUG_ConsoleCommand (704) answers as the console's Execute (0x008425C0): an unknown command the error with
    /// the whole line, the three registered ones their own answers (0x00616A90, 0x00616C70, 0x006D8130).
    #[test]
    fn console_commands_answer_as_the_exe_registers_them() {
        let mut world = World::default();
        let (_, stack) = run(
            &mut world,
            vec![s("textfield 1 2 hello"), Op::Action { command: 704, args: 1 }, Op::Retn],
        );
        assert_eq!(
            stack,
            [Value::String(Arc::from(
                "ERROR: Cannot execute function \"textfield 1 2 hello\""
            ))]
        );
        let (_, stack) = run(&mut world, vec![s(""), Op::Action { command: 704, args: 1 }, Op::Retn]);
        assert_eq!(stack, [Value::String(Arc::from(""))]);
        let mut f = Functions::new(&mut world);
        assert_eq!(
            f.console_command("RefreshModuleResources").unwrap(),
            "Module Resources Refreshed"
        );
        assert_eq!(f.console_command("addrecipe").unwrap(), "AddRecipe [recipe ID]");
        assert_eq!(f.console_command("addrecipe 12").unwrap(), "Added recipe 12");
        assert_eq!(f.console_command("AddRecipe 12").unwrap(), "Added recipe 12");
        assert_eq!(f.world.recipes, [12]);
        let mut bark = Bark;
        f.scripts = Some(&mut bark);
        assert_eq!(f.console_command("runscript howl").unwrap(), "Failure: No such script");
        assert_eq!(
            f.console_command("runscript bark.ncs").unwrap(),
            "Failure: No such script"
        );
        f.log.clear();
        assert_eq!(f.console_command("runscript bark loudly").unwrap(), "Success");
        assert_eq!(f.log, ["barked", "console: runscript bark loudly: Success"]);
    }

    #[test]
    fn set_sound_set_gives_a_creature_its_set_and_default_and_a_save_only_its_set() {
        let mut world = World::default();
        let hero = world.hero();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), [0.0; 3]);
        let chest = world.add(ObjectType::Placeable, "chest", "chest", area, [0.0; 3]);
        // The template load: both (0x006C06F0).
        crate::creature::load_sound_set(&mut world, hero, "ss_pc_default");
        assert_eq!(crate::creature::sound_set(&world, hero), "ss_pc_default");
        // SetSoundSet(oCreature, sSoundSet): the object popped first, the name as given, set and default.
        let set = |o: u32, name: &str| {
            vec![
                s(name),
                Op::Const(Value::Object(o)),
                Op::Action { command: 182, args: 2 },
                Op::Retn,
            ]
        };
        let (log, stack) = run(&mut world, set(hero, "ss_pc_mHuman_wise"));
        assert!(log.is_empty() && stack.is_empty(), "{log:?} {stack:?}");
        let strings = &world.get(hero).unwrap().strings;
        assert_eq!(strings[crate::creature::SOUND_SET], "ss_pc_mHuman_wise");
        assert_eq!(strings[crate::creature::DEFAULT_SOUND_SET], "ss_pc_mHuman_wise");
        // Not a creature: nothing.
        run(&mut world, set(chest, "ss_x"));
        assert!(
            !world
                .get(chest)
                .unwrap()
                .strings
                .contains_key(crate::creature::SOUND_SET)
        );
        // The save load's 16951 (and the GUI's message): the set alone, the default kept.
        crate::creature::set_sound_set(&mut world, hero, "ss_pc_mhuman_cocky", false);
        let strings = &world.get(hero).unwrap().strings;
        assert_eq!(strings[crate::creature::SOUND_SET], "ss_pc_mhuman_cocky");
        assert_eq!(strings[crate::creature::DEFAULT_SOUND_SET], "ss_pc_mHuman_wise");
        // The template's name cut at its first '.' (0x006C0972).
        crate::creature::load_sound_set(&mut world, hero, "ss_pc_mhuman_cocky.fev");
        assert_eq!(crate::creature::sound_set(&world, hero), "ss_pc_mhuman_cocky");
        // The template load stores its default even when the set is the same name (+0x988 before the call).
        crate::creature::set_sound_set(&mut world, hero, "ss_pc_default", false);
        crate::creature::load_sound_set(&mut world, hero, "ss_pc_default");
        assert_eq!(
            world.get(hero).unwrap().strings[crate::creature::DEFAULT_SOUND_SET],
            "ss_pc_default"
        );
    }

    /// An install with one whole add-in, DAO_PRC_CP_1.
    struct AddIns;

    impl crate::game::Data for AddIns {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn addin_whole(&self, uid: &str) -> bool {
            uid.eq_ignore_ascii_case("DAO_PRC_CP_1")
        }
    }

    #[test]
    fn get_prc_enabled_asks_the_install_and_is_package_loaded_the_campaigns_packages() {
        let mut world = World::default();
        world.set_packages(["Core_EP1".to_owned()]);
        let ops = vec![
            s("DAO_PRC_CP_1"),
            Op::Action { command: 828, args: 1 },
            s("DAO_PRC_CP_2"),
            Op::Action { command: 828, args: 1 },
            s(""),
            Op::Action { command: 828, args: 1 },
            s("dao_prc_cp_1"),
            Op::Action { command: 862, args: 1 },
            s("CORE_ep1"),
            Op::Action { command: 862, args: 1 },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let mut functions = Functions::new(&mut world);
        functions.data = Some(&AddIns);
        machine.run(&script, &mut functions).unwrap();
        assert_eq!(
            machine.stack(),
            [
                Value::Int(1),
                Value::Int(0),
                Value::Int(0),
                Value::Int(0),
                Value::Int(1)
            ]
        );
    }

    /// GetGameMode hides FlyCam behind the mode it followed; ShowStartMenu unpauses and asks for
    /// GM_PREGAME (game_modes.md).
    #[test]
    fn flycam_hidden_and_the_start_menu() {
        let mut world = World::default();
        world.set_game_mode(1, false);
        world.set_game_mode(6, false);
        let mode = vec![Op::Action { command: 529, args: 0 }, Op::Retn];
        let (_, stack) = run(&mut world, mode.clone());
        assert_eq!(stack, [Value::Int(1)]);
        world.set_game_mode(6, true);
        let (_, stack) = run(&mut world, mode);
        assert_eq!(stack, [Value::Int(6)]);
        world.interface.paused = true;
        let (log, _) = run(&mut world, vec![int(1), Op::Action { command: 362, args: 1 }, Op::Retn]);
        assert_eq!(log, ["gui: start menu, credits first"]);
        assert!(!world.interface.paused);
        assert_eq!(world.interface.game_mode, 8);
        // The music object's +0x94 (end-of-game credits) and the pregame data's scene: 62 with credits, -1 without.
        assert!(world.interface.end_credits_music);
        assert_eq!(world.interface.pregame_scene, 62);
        let _ = run(&mut world, vec![int(0), Op::Action { command: 362, args: 1 }, Op::Retn]);
        assert!(!world.interface.end_credits_music);
        assert_eq!(world.interface.pregame_scene, -1);
    }

    /// abi_base's row 500 as an item ability (AbilityType 4).
    struct PotionRow;

    impl crate::game::Data for PotionRow {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            (table == 1 && row == 500).then_some(if column == "AbilityType" { 4 } else { 0 })
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// An item slot holds its item by object id with copies of its tag and template (DAOLib dev/GUI.md, "The quickbar:
    /// ... a slot's item"): the item gone, the slot stays with its copies, greyed with CanUseAbility's 244342; another item
    /// of the same tag does not take its place (the item is resolved by id only); ability 0 empties the slot and its copies.
    #[test]
    fn an_item_slot_keeps_its_copies_when_the_item_is_gone() {
        let mut world = World::default();
        let hero = world.hero();
        let potion = |w: &mut World| {
            let item = w.add(
                ObjectType::Item,
                "gen_im_potion",
                "gen_im_cns_pot",
                OBJECT_INVALID,
                [0.0; 3],
            );
            let mut data = crate::items::ItemData::of(&crate::items::ItemTemplate {
                stack: 1,
                ..Default::default()
            });
            data.ability = 500;
            data.owner = w.pack_of(hero);
            w.get_mut(item).unwrap().item = Some(data);
            let pack = w.pack_of(hero);
            w.get_mut(pack).unwrap().inventory.push(item);
            item
        };
        let item = potion(&mut world);
        set_quickslot(&mut world, Some(&PotionRow), hero, 7, 500, "GEN_IM_POTION");
        let bar = &world.interface.quickbars[&hero];
        assert_eq!(
            bar.slots[&(0, 7)],
            QuickSlot {
                ability: 500,
                item,
                tag: "gen_im_potion".into(),
                template: "gen_im_cns_pot".into(),
                numbered: true,
            }
        );
        assert_eq!(quickslot_usable(&world, Some(&PotionRow), hero, 7, None), Ok(()));
        world.destroy(item);
        let bar = &world.interface.quickbars[&hero];
        assert_eq!(
            (bar.slots[&(0, 7)].ability, bar.slots[&(0, 7)].item),
            (500, item),
            "the id stays"
        );
        assert_eq!(bar.slots[&(0, 7)].tag, "gen_im_potion", "the copies stay");
        assert_eq!(
            quickslot_usable(&world, Some(&PotionRow), hero, 7, None),
            Err(Some(crate::ability::REASON_NO_ITEM))
        );
        potion(&mut world);
        assert_eq!(
            quickslot_usable(&world, Some(&PotionRow), hero, 7, None),
            Err(Some(crate::ability::REASON_NO_ITEM)),
            "resolved by id only"
        );
        assert_eq!(
            quickslot_usable(&world, Some(&PotionRow), hero, 8, None),
            Err(None),
            "an empty slot"
        );
        set_quickslot(&mut world, Some(&PotionRow), hero, 7, 0, "");
        let bar = &world.interface.quickbars[&hero];
        assert!(!bar.slots.contains_key(&(0, 7)));
    }

    /// The quickbars (inventory.md, 748 / 330 / 328 / 329): only a pool member has them; slot -1 takes the first free
    /// slot and nothing for an ability already there, a slot above 49 is refused, ability 0 empties, the getter reads the
    /// current bar, a bar of 5 is not taken, a negative lock unlocks; SetPhysicsController writes PHYSICS_DISABLED.
    #[test]
    fn quickbars_are_the_party_datas() {
        let mut world = World::default();
        let hero = world.hero();
        let stranger = world.add(ObjectType::Creature, "x", "x", world.module(), [0.0; 3]);
        let o = |o: u32| Op::Const(Value::Object(o));
        let set = |c: u32, slot: i32, ability: i32| {
            vec![
                s(""),
                int(ability),
                int(slot),
                o(c),
                Op::Action { command: 748, args: 4 },
            ]
        };
        let get = |c: u32, slot: i32| vec![int(slot), o(c), Op::Action { command: 330, args: 2 }];
        let two = |command: u16, c: u32, n: i32| vec![int(n), o(c), Op::Action { command, args: 2 }];
        let ops: Vec<Op> = [
            set(hero, -1, 200),
            set(hero, -1, 201),
            set(hero, -1, 200),
            set(hero, 50, 300),
            get(hero, 0),
            get(hero, 1),
            get(hero, 2),
            two(328, hero, 5),
            get(hero, 0),
            two(328, hero, 2),
            get(hero, 0),
            two(328, hero, 0),
            set(hero, 0, 0),
            get(hero, 0),
            get(hero, 1),
            set(stranger, 0, 7),
            get(stranger, 0),
            two(329, hero, 1),
            two(839, hero, 0),
            two(839, stranger, 0),
            vec![Op::Retn],
        ]
        .concat();
        // The hero has PHYSICS_DISABLED (as a template's load makes it); 839 writes it, and never makes it where there
        // is none (create 0, effect_access.md "The create flag").
        world
            .get_mut(hero)
            .unwrap()
            .locals
            .ints
            .insert(PHYSICS_DISABLED.to_owned(), 0);
        let (_, stack) = run(&mut world, ops);
        let ints: Vec<i32> = stack
            .iter()
            .map(|v| if let Value::Int(i) = v { *i } else { -99 })
            .collect();
        assert_eq!(ints, [200, 201, 0, 200, 0, 0, 201, 0]);
        assert!(world.interface.quickbars[&hero].locked);
        assert!(!world.interface.quickbars.contains_key(&stranger));
        assert_eq!(world.get(hero).unwrap().locals.ints.get(PHYSICS_DISABLED), Some(&1));
        assert_eq!(world.get(stranger).unwrap().locals.ints.get(PHYSICS_DISABLED), None);
        let _ = run(&mut world, [two(329, hero, -1), vec![Op::Retn]].concat());
        assert!(!world.interface.quickbars[&hero].locked);
    }

    /// ShowPartyPickerGUI is asked whatever the mode (inventory.md "Which modes take it"): no test of the mode; the host
    /// opens it when it may.
    #[test]
    fn the_party_picker_is_asked_in_any_mode() {
        let mut world = World::default();
        for mode in [0, 1, 3, 4, 5] {
            world.set_game_mode(mode, true);
            world.interface.party_picker_asked = false;
            let _ = run(&mut world, vec![Op::Action { command: 794, args: 0 }, Op::Retn]);
            assert!(world.interface.party_picker_asked, "mode {mode}");
        }
    }

    /// DoAutoSave pops nothing and leaves its request for the host, once (players.md); 0x006CB740 refuses it only around
    /// loading: an area transition queued, or the loading mode in state 2 (a saved game's load) or 3 (saving). Combat,
    /// a conversation, a cutscene, GM_DEAD and a transition's own loading (7) let it.
    #[test]
    fn do_auto_save_asks_the_host_once_and_only_away_from_a_load() {
        let mut world = World::default();
        let save = vec![Op::Action { command: 513, args: 0 }, Op::Retn];
        let (_, stack) = run(&mut world, save.clone());
        assert!(stack.is_empty());
        assert!(crate::take_autosave(&mut world));
        assert!(!crate::take_autosave(&mut world));
        for mode in [1, 2, 4, 5] {
            world.set_game_mode(mode, true);
            let _ = run(&mut world, save.clone());
            assert!(crate::take_autosave(&mut world), "mode {mode}");
        }
        world.begin_loading(7);
        let _ = run(&mut world, save.clone());
        assert!(crate::take_autosave(&mut world));
        for kind in [2, 3] {
            world.begin_loading(kind);
            let _ = run(&mut world, save.clone());
            assert!(!crate::take_autosave(&mut world), "loading state {kind}");
        }
        world.set_game_mode(0, true);
        world.area_transition = Some(("a".into(), "w".into()));
        let _ = run(&mut world, save);
        assert!(!crate::take_autosave(&mut world));
    }

    #[test]
    fn popups_pickers_and_death_are_asked_of_the_host() {
        let mut world = World::default();
        let owner = world.add(ObjectType::Placeable, "exit", "exit", world.module(), [0.0; 3]);
        let (log, _) = run(
            &mut world,
            vec![
                // ShowPopup(321167, 1, exit, FALSE, 0); a type 0 one shows nothing.
                int(0),
                int(0),
                Op::Const(Value::Object(owner)),
                int(1),
                int(321167),
                Op::Action { command: 323, args: 5 },
                int(0),
                int(0),
                Op::Const(Value::Object(owner)),
                int(0),
                int(5),
                Op::Action { command: 323, args: 5 },
                // ShowPartyPickerGUI(); SetDeathHint(3, 272); ShowDeathScreen(TRUE).
                Op::Action { command: 794, args: 0 },
                int(272),
                int(3),
                Op::Action { command: 321, args: 2 },
                int(1),
                Op::Action { command: 771, args: 1 },
                Op::Retn,
            ],
        );
        let ui = &world.interface;
        assert_eq!(
            ui.popups,
            [Popup {
                message: 321167,
                kind: 1,
                owner,
                input: false,
                default_input: 0,
            }]
        );
        assert!(ui.party_picker_asked);
        assert!(!ui.autosave_asked);
        assert_eq!(ui.death_hint, Some((3, 272)));
        assert!(ui.captured_on_death);
        assert_eq!(ui.game_mode, 2);
        assert!(log.contains(&"gui: party picker".to_owned()));
    }

    #[test]
    fn setters_and_their_getters_agree() {
        let mut world = World::default();
        let hero = world.hero();
        let pin = world.add(ObjectType::Waypoint, "mp_pin", "mp_pin", world.module(), [0.0; 3]);
        let (_, stack) = run(
            &mut world,
            vec![
                // SetGameMode(GM_COMBAT); GetGameMode().
                int(1),
                Op::Action { command: 530, args: 1 },
                Op::Action { command: 529, args: 0 },
                // SetCanLevelUp(hero, TRUE); GetCanLevelUp(hero).
                int(1),
                Op::Const(Value::Object(hero)),
                Op::Action { command: 760, args: 2 },
                Op::Const(Value::Object(hero)),
                Op::Action { command: 633, args: 1 },
                // SetAutoLevelUp(hero, 2); GetAutoLevelUp(hero).
                int(2),
                Op::Const(Value::Object(hero)),
                Op::Action { command: 385, args: 2 },
                Op::Const(Value::Object(hero)),
                Op::Action { command: 384, args: 1 },
                // GetMapPinState(pin) before and after SetMapPinState(pin, TRUE).
                Op::Const(Value::Object(pin)),
                Op::Action { command: 653, args: 1 },
                int(1),
                Op::Const(Value::Object(pin)),
                Op::Action { command: 652, args: 2 },
                Op::Const(Value::Object(pin)),
                Op::Action { command: 653, args: 1 },
                // SetPartyPickerGUIStatus(2); GetPartyPickerGUIStatus().
                int(2),
                Op::Action { command: 311, args: 1 },
                Op::Action { command: 312, args: 0 },
                // UnlockAchievementByID(7); GetHasAchievementByID(7), (8).
                int(7),
                Op::Action { command: 616, args: 1 },
                int(7),
                Op::Action { command: 603, args: 1 },
                int(8),
                Op::Action { command: 603, args: 1 },
                // UnlockAchievement("ACH_X"); GetHasAchievement("ACH_X").
                s("ACH_X"),
                Op::Action { command: 638, args: 1 },
                s("ACH_X"),
                Op::Action { command: 629, args: 1 },
                Op::Retn,
            ],
        );
        let ints: Vec<i32> = stack.iter().map(|v| v.int().unwrap()).collect();
        assert_eq!(ints, [1, 1, 2, 0, 1, 2, 1, 0, 1]);
        assert_eq!(world.interface.game_mode, 1);
    }

    #[test]
    fn a_game_mode_change_is_told_to_the_module() {
        let mut world = World::default();
        let module = world.module();
        // SetGameMode(GM_COMBAT) twice, then SetGameMode(GM_EXPLORE): two changes.
        run(
            &mut world,
            vec![
                int(1),
                Op::Action { command: 530, args: 1 },
                int(1),
                Op::Action { command: 530, args: 1 },
                int(0),
                Op::Action { command: 530, args: 1 },
                Op::Retn,
            ],
        );
        let mut told = Vec::new();
        while let Some((to, q)) = world.next_due_to() {
            told.push((to, q.event.kind, q.event.ints));
        }
        let change = crate::world::GAMEMODE_CHANGE;
        assert_eq!(told, [(module, change, vec![1, 0]), (module, change, vec![0, 1])]);
        assert_eq!(world.interface.game_mode, 0);
    }

    fn told(world: &mut World) -> Vec<(i32, i32, Vec<i32>)> {
        let module = world.module();
        let mut told = Vec::new();
        while let Some((to, q)) = world.next_due_to() {
            assert_eq!(to, module);
            told.push((q.event.kind, q.event.ints[0], q.event.ints[1]));
        }
        told.into_iter().map(|(k, a, b)| (k, a, vec![b])).collect()
    }

    /// A full-screen screen is GameModeGUI (#202): GetGameMode answers 3, the event goes to the module on enter and on leave
    /// (new, old), the standing base mode comes back, a second screen is no switch and the pause is given back only if the
    /// mode took it (0x007189A4).
    #[test]
    fn a_full_screen_screen_is_the_gui_mode() {
        let mut world = World::default();
        let change = crate::world::GAMEMODE_CHANGE;
        world.set_game_mode(1, false);
        told(&mut world);
        world.enter_gui_mode(false);
        let ask = vec![Op::Action { command: 529, args: 0 }, Op::Retn];
        assert_eq!(run(&mut world, ask.clone()).1, [Value::Int(3)]);
        world.enter_gui_mode(false);
        assert_eq!(told(&mut world), [(change, 3, vec![1])]);
        assert_eq!(world.interface.previous_game_mode, 1);
        // A script's request for explore waits under the screen: it is the standing base the leave goes to.
        world.set_game_mode(0, false);
        assert_eq!(world.interface.game_mode, 3);
        assert!(told(&mut world).is_empty());
        assert!(world.leave_gui_mode());
        assert_eq!(world.interface.game_mode, 0);
        assert_eq!(world.interface.previous_game_mode, 3);
        assert_eq!(told(&mut world), [(change, 0, vec![3])]);
        // Leaving again is nothing; a game paused before the screen stays paused.
        assert!(!world.leave_gui_mode());
        world.enter_gui_mode(true);
        assert!(!world.leave_gui_mode());
    }

    /// A conversation (a stacked mode) takes the mode from the screen at once; the host's later close is nothing.
    #[test]
    fn a_conversation_interrupts_the_gui_mode() {
        let mut world = World::default();
        let change = crate::world::GAMEMODE_CHANGE;
        world.enter_gui_mode(false);
        told(&mut world);
        world.set_game_mode(4, true);
        assert_eq!(told(&mut world), [(change, 4, vec![3])]);
        assert!(!world.leave_gui_mode());
        assert_eq!(world.interface.game_mode, 4);
        world.set_game_mode(0, true);
        assert_eq!(told(&mut world), [(change, 0, vec![4])]);
    }

    /// A script's cutscene takes no request while it plays (GameModeCutscene's slots 10 and 12 false, 11 only once ended:
    /// DAOLib dev/CUTSCENES.md "Who takes it"): a conversation asked during it waits on the stack, the world stays held, and
    /// the cut's end takes it before the base slot, cutscene to dialogue with no explore between (event 60: 4, 5). A base
    /// request is filed and waits; with nothing on the stack the end takes the standing base.
    #[test]
    fn a_request_made_in_a_cutscene_waits_for_its_end() {
        let mut world = World::default();
        let change = crate::world::GAMEMODE_CHANGE;
        world.set_game_mode(0, true);
        world.set_game_mode(crate::world::GM_CUTSCENE, true);
        told(&mut world);
        assert!(world.mode_request_waits(4) && !world.mode_request_waits(crate::world::GM_CUTSCENE));
        world.set_game_mode(4, true);
        world.set_game_mode(1, false);
        assert_eq!(world.interface.game_mode, crate::world::GM_CUTSCENE);
        assert!(world.world_held(), "the hold stands");
        assert!(told(&mut world).is_empty());
        // The cut's end (the host's).
        world.set_game_mode(0, true);
        assert_eq!(world.interface.game_mode, 4);
        assert!(!world.world_held());
        assert_eq!(told(&mut world), [(change, 4, vec![crate::world::GM_CUTSCENE])]);
        assert!(!world.mode_request_waits(4));
        // The conversation's end (a cut asked in it would wait for it), to the base asked meanwhile (combat).
        world.set_game_mode(0, true);
        assert_eq!(told(&mut world), [(change, 1, vec![4])]);
        // A cut with only a base request filed: its end goes to the base asked meanwhile (combat).
        world.set_game_mode(crate::world::GM_CUTSCENE, true);
        world.set_game_mode(1, false);
        told(&mut world);
        world.set_game_mode(0, true);
        assert_eq!(told(&mut world), [(change, 1, vec![crate::world::GM_CUTSCENE])]);
        // A host's load is made at once, and what waited goes with it.
        world.set_game_mode(crate::world::GM_CUTSCENE, true);
        world.set_game_mode(4, true);
        world.begin_loading(7);
        assert_eq!(world.interface.game_mode, 9);
        assert!(world.interface.mode_requests.is_empty() && !world.world_held());
    }

    /// A conversation takes no request until it is over (GameModeDialog's slots 10 and 12 false, 11 its +0x2BC; the
    /// controller's take 0x00640C60): ShowStartMenu's unforced GM_PREGAME asked from the epilogue's last reply waits on the
    /// stack, and the conversation's end takes it before the base slot (event 60: 8, 4), so the host sees mode 8 and goes
    /// to the credits (#251). A base request made meanwhile is filed and waits; with nothing on the stack the end takes it.
    #[test]
    fn a_request_made_in_a_conversation_waits_for_its_end() {
        use crate::world::GM_DIALOG;
        let mut world = World::default();
        let change = crate::world::GAMEMODE_CHANGE;
        world.set_game_mode(0, true);
        world.set_game_mode(GM_DIALOG, true);
        told(&mut world);
        assert!(world.mode_request_waits(8) && world.mode_request_waits(10) && world.mode_request_waits(9));
        let (log, _) = run(&mut world, vec![int(1), Op::Action { command: 362, args: 1 }, Op::Retn]);
        assert_eq!(log, ["gui: start menu, credits first"]);
        world.set_game_mode(1, false);
        assert_eq!(world.interface.game_mode, GM_DIALOG, "the conversation holds the mode");
        assert!(told(&mut world).is_empty());
        // The conversation's end (the host's: dialogue.rs).
        world.leave_dialogue();
        assert_eq!(world.interface.game_mode, 8);
        assert_eq!(world.interface.previous_game_mode, GM_DIALOG);
        assert_eq!(told(&mut world), [(change, 8, vec![GM_DIALOG])]);
        assert!(world.interface.mode_requests.is_empty());
        assert_eq!(world.interface.base_mode, 1, "the base slot is kept");
        // A conversation with only a base request filed: its end goes to the base asked meanwhile (combat); a forced base
        // request (a host's end) is the same take.
        world.set_game_mode(0, true);
        world.set_game_mode(GM_DIALOG, true);
        world.set_game_mode(1, false);
        told(&mut world);
        world.set_game_mode(0, true);
        assert_eq!(told(&mut world), [(change, 1, vec![GM_DIALOG])]);
        // Nothing filed: back to the standing base; leaving again is nothing.
        world.set_game_mode(GM_DIALOG, true);
        told(&mut world);
        world.leave_dialogue();
        assert_eq!(told(&mut world), [(change, 1, vec![GM_DIALOG])]);
        world.leave_dialogue();
        assert!(told(&mut world).is_empty());
        // A cutscene a reply loads (LoadCutscene's forced 5) waits too, its cut with it, and so does a request for the
        // conversation's own mode: at the end the unforced 4 is dropped (the same mode) and the take goes on to the next,
        // the cut, handed to the host as the mode is entered (event 60: 5, 4); the request behind it stays for the cut's
        // end, which takes it before the base slot.
        world.set_game_mode(GM_DIALOG, true);
        told(&mut world);
        let cut = crate::world::GM_CUTSCENE;
        world.set_game_mode(GM_DIALOG, false);
        world.load_cutscene("intro_cutscene".into(), vec![("ALISTAIR".into(), 7)]);
        world.set_game_mode(8, false);
        assert_eq!(world.interface.game_mode, GM_DIALOG);
        assert!(world.cutscene.is_none(), "the cut waits for the conversation's end");
        assert!(!world.world_held());
        world.leave_dialogue();
        assert_eq!(world.interface.game_mode, cut);
        assert_eq!(world.cutscene.as_deref(), Some("intro_cutscene"));
        assert_eq!(world.cutscene_replacements, [("ALISTAIR".to_owned(), 7)]);
        assert!(world.world_held());
        assert_eq!(told(&mut world), [(change, cut, vec![GM_DIALOG])]);
        assert_eq!(world.interface.mode_requests.len(), 1);
        world.set_game_mode(0, true);
        assert_eq!(world.interface.game_mode, 8);
        assert_eq!(told(&mut world), [(change, 8, vec![cut])]);
        // Outside a conversation the cut is the host's at once.
        world.set_game_mode(0, true);
        world.load_cutscene("other".into(), Vec::new());
        assert_eq!(world.interface.game_mode, cut);
        assert_eq!(world.cutscene.as_deref(), Some("other"));
    }

    #[test]
    fn the_story_plot_is_kept() {
        let mut world = World::default();
        run(
            &mut world,
            vec![s("plt_main"), Op::Action { command: 750, args: 1 }, Op::Retn],
        );
        // No plots at hand: a plot not known clears the story plot.
        assert_eq!(world.interface.story_plot, "");
    }

    #[test]
    fn sounds_kept_on_their_objects_and_queued_for_the_host() {
        let mut world = World::default();
        let hero = world.hero();
        let area = world.add(ObjectType::Area, "here", "here", world.module(), [0.0; 3]);
        world.get_mut(hero).unwrap().area = area;
        let other = world.add(ObjectType::Area, "other", "other", world.module(), [0.0; 3]);
        let fire = world.add(ObjectType::Sound, "fire", "fire", area, [1.0, 2.0, 3.0]);
        let far = world.add(ObjectType::Sound, "fire", "fire", other, [0.0; 3]);
        let music = world.add(ObjectType::Trigger, "mus", "mus", area, [0.0; 3]);
        let plain = world.add(ObjectType::Trigger, "mus", "mus", area, [0.0; 3]);
        world.get_mut(music).unwrap().state.insert(MUSIC_VOLUME_TRIGGER, 1);
        run(
            &mut world,
            vec![
                // PlaySound(fire, "amb/fire"); PlaySound(fire, ""); StopSound("amb/fire").
                s("amb/fire"),
                Op::Const(Value::Object(fire)),
                Op::Action { command: 477, args: 2 },
                s(""),
                Op::Const(Value::Object(fire)),
                Op::Action { command: 477, args: 2 },
                s("amb/fire"),
                Op::Action { command: 478, args: 1 },
                // ActivateSoundByTag("fire", FALSE) twice: the player's area alone, once.
                int(0),
                s("fire"),
                Op::Action { command: 487, args: 2 },
                int(0),
                s("fire"),
                Op::Action { command: 487, args: 2 },
                // PlaySoundObject(fire): playing, Active left off.
                Op::Const(Value::Object(fire)),
                Op::Action { command: 480, args: 1 },
                // SetMusicIntensity(3); SetMusicVolumeStateByTag("mus", 2).
                int(3),
                Op::Action { command: 486, args: 1 },
                int(2),
                s("mus"),
                Op::Action { command: 488, args: 2 },
                // PlaySoundSet(hero, 18, 0.0); on a sound object, nothing.
                Op::Const(Value::Float(0.0)),
                int(18),
                Op::Const(Value::Object(hero)),
                Op::Action { command: 479, args: 3 },
                Op::Const(Value::Float(0.0)),
                int(18),
                Op::Const(Value::Object(fire)),
                Op::Action { command: 479, args: 3 },
                Op::Retn,
            ],
        );
        assert_eq!(
            world.interface.sounds,
            [
                SoundRequest::Play {
                    event: "amb/fire".into(),
                    area,
                    position: [1.0, 2.0, 3.0]
                },
                SoundRequest::Stop {
                    event: "amb/fire".into()
                },
                SoundRequest::StopObject(fire),
                SoundRequest::StartObject(fire),
                SoundRequest::MusicIntensity(3.0),
                SoundRequest::MusicVolumeState {
                    trigger: music,
                    state: 2
                },
                SoundRequest::SoundSet {
                    creature: hero,
                    entry: 18,
                    probability: 0.0
                },
            ]
        );
        let state = |id: u32, key| world.get(id).unwrap().state.get(key).copied();
        assert_eq!(
            (state(fire, SOUND_ACTIVE), state(fire, SOUND_PLAYING)),
            (Some(0), Some(1))
        );
        assert_eq!(state(far, SOUND_ACTIVE), None);
        assert_eq!(
            (state(music, MUSIC_VOLUME_STATE), state(plain, MUSIC_VOLUME_STATE)),
            (Some(2), None)
        );
    }

    #[test]
    fn plot_givers_names_stores_and_the_party_picker() {
        let mut world = World::default();
        let hero = world.hero();
        let area = world.get(hero).unwrap().area;
        let wp = world.add(ObjectType::Waypoint, "wp", "wp", area, [0.0; 3]);
        let store = world.add(ObjectType::Store, "st", "st", area, [0.0; 3]);
        world.get_mut(hero).unwrap().strings.insert("name", "Named".into());
        let (log, _) = run(
            &mut world,
            vec![
                // SetPlotGiver(hero, 2); SetPlotGiver(wp, 1): a creature's, as 1; a waypoint's not.
                int(2),
                Op::Const(Value::Object(hero)),
                Op::Action { command: 751, args: 2 },
                int(1),
                Op::Const(Value::Object(wp)),
                Op::Action { command: 751, args: 2 },
                // SetLocName(hero, 1234): SetName's name gone.
                int(1234),
                Op::Const(Value::Object(hero)),
                Op::Action { command: 307, args: 2 },
                // OpenStore(hero): nothing; OpenStore(store).
                Op::Const(Value::Object(hero)),
                Op::Action { command: 447, args: 1 },
                Op::Const(Value::Object(store)),
                Op::Action { command: 447, args: 1 },
                // SetPartyPickerStage("stage", "picker").
                s("picker"),
                s("stage"),
                Op::Action { command: 858, args: 2 },
                Op::Retn,
            ],
        );
        let h = world.get(hero).unwrap();
        assert_eq!(h.state.get("plot_giver"), Some(&1));
        assert_eq!(h.strings.get("name"), None);
        assert_eq!(h.state.get("name_strref"), Some(&1234));
        assert_eq!(world.get(wp).unwrap().state.get("plot_giver"), None);
        assert_eq!(log, ["gui: store"]);
        let ui = &world.interface;
        assert_eq!(ui.store, Some(store));
        assert_eq!(
            (ui.party_picker_area.as_str(), ui.party_picker_table.as_str()),
            ("stage", "picker")
        );
    }

    #[test]
    fn messages_go_to_the_log_and_defaults_answer_nothing() {
        let mut world = World::default();
        world.now = 12.5;
        let hero = world.hero();
        let (log, stack) = run(
            &mut world,
            vec![
                // DisplayFloatyMessage(hero, "Hello", FLOATY_MESSAGE, white, 0.5).
                Op::Const(Value::Float(0.5)),
                int(16777215),
                int(0),
                s("Hello"),
                Op::Const(Value::Object(hero)),
                Op::Action { command: 744, args: 5 },
                // OpenStore(hero): not a store, nothing.
                Op::Const(Value::Object(hero)),
                Op::Action { command: 447, args: 1 },
                // PlayMusic("x"): nothing.
                s("x"),
                Op::Action { command: 484, args: 1 },
                // GetStringByStringId(100) with no talk table, ReadIniEntry, GetTime,
                // GetPlayTime, GetMaxLevel, IncrementAchievementCountByID(3, 1), GetPRCEnabled.
                int(100),
                Op::Action { command: 179, args: 1 },
                s("SkipCharGen"),
                s("DebugOptions"),
                Op::Action { command: 809, args: 2 },
                Op::Action { command: 705, args: 0 },
                Op::Action { command: 830, args: 0 },
                Op::Action { command: 840, args: 0 },
                int(1),
                int(3),
                Op::Action { command: 617, args: 2 },
                s(""),
                Op::Action { command: 828, args: 1 },
                Op::Retn,
            ],
        );
        assert_eq!(log, ["floaty: Hello"]);
        assert_eq!(
            stack,
            [
                Value::String(Arc::from("")),
                Value::String(Arc::from("")),
                Value::Int(12),
                Value::Int(12),
                Value::Int(25),
                Value::Int(0),
                Value::Int(0),
            ]
        );
        assert_eq!(world.interface.achievement_counts[&3], 1);
    }

    #[test]
    fn the_talk_table_answers_a_string_id() {
        struct Talk;
        impl crate::game::Data for Talk {
            fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
                None
            }
            fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
                None
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                None
            }
            fn string(&self, id: i32) -> Option<String> {
                (id == 42).then(|| "Ostagar".to_owned())
            }
            fn string_of_gender(&self, id: i32, gender: i32) -> Option<String> {
                (id == 42 && gender == 2).then(|| "Ostagar (f)".to_owned())
            }
            fn m2da_columns(&self, table: i32) -> Option<i32> {
                (table == 98).then_some(7)
            }
        }
        let mut world = World::default();
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                int(42),
                Op::Action { command: 179, args: 1 },
                // GetTlkTableString(42, GENDER_FEMALE), (42, GENDER_MALE); GetM2DAColumns(98).
                int(2),
                int(42),
                Op::Action { command: 14, args: 2 },
                int(1),
                int(42),
                Op::Action { command: 14, args: 2 },
                int(98),
                Op::Action { command: 12, args: 1 },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        let mut functions = Functions::new(&mut world);
        functions.data = Some(&Talk);
        machine.run(&script, &mut functions).unwrap();
        assert_eq!(
            machine.stack(),
            [
                Value::String(Arc::from("Ostagar")),
                Value::String(Arc::from("Ostagar (f)")),
                Value::String(Arc::from("Ostagar")),
                Value::Int(7),
            ]
        );
    }

    #[test]
    fn quickslots_map_patches_and_counts_are_kept() {
        let mut world = World::default();
        let hero = world.hero();
        let patch = world.add(ObjectType::Waypoint, "mp_patch", "mp_patch", world.module(), [0.0; 3]);
        let (log, stack) = run(
            &mut world,
            vec![
                // SetQuickslot(hero, 2, 10100, ""); GetQuickslot(hero, 2), (hero, 3).
                s(""),
                int(10100),
                int(2),
                Op::Const(Value::Object(hero)),
                Op::Action { command: 748, args: 4 },
                int(2),
                Op::Const(Value::Object(hero)),
                Op::Action { command: 330, args: 2 },
                int(3),
                Op::Const(Value::Object(hero)),
                Op::Action { command: 330, args: 2 },
                // GetPlayerMapPatch(hero, "mp_patch", 0).
                int(0),
                s("mp_patch"),
                Op::Const(Value::Object(hero)),
                Op::Action { command: 651, args: 3 },
                // IncrementAchievementCountByID(5, 3) twice; GetAchievementCountByID(5).
                int(3),
                int(5),
                Op::Action { command: 617, args: 2 },
                Op::MovSp(-4),
                int(3),
                int(5),
                Op::Action { command: 617, args: 2 },
                Op::MovSp(-4),
                int(5),
                Op::Action { command: 618, args: 1 },
                // GetPlatform, GetGamePlotAssist; ShowTutorial(12), ShowDeathScreen(FALSE).
                Op::Action { command: 694, args: 0 },
                Op::Action { command: 602, args: 0 },
                int(12),
                Op::Action { command: 310, args: 1 },
                int(0),
                Op::Action { command: 771, args: 1 },
                Op::Retn,
            ],
        );
        assert_eq!(
            stack,
            [
                Value::Int(10100),
                Value::Int(0),
                Value::Object(patch),
                Value::Int(6),
                Value::Int(1),
                Value::Int(0),
            ]
        );
        assert_eq!(log, ["tutorial: 12", "gui: death screen"]);
    }

    #[test]
    fn atmosphere_colours_clear_abilities_completion() {
        use crate::combat::tests::call;
        use Value::{Float as F, Int as I, Object as O};
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), [0.0; 3]);
        // SetAtmosphereRGB: the sun's colour taken; any other parameter fails the script.
        call(&mut w, c, 801, &[I(20), F(1.0), F(0.5), F(0.0)]);
        let ops = [I(22), F(1.0), F(0.5), F(0.0)].into_iter().rev().map(Op::Const);
        let mut ops: Vec<Op> = ops.collect();
        ops.extend([Op::Action { command: 801, args: 4 }, Op::Retn]);
        let error = Machine::default()
            .run(&Arc::new(Script::assemble("t", ops)), &mut Functions::new(&mut w))
            .unwrap_err();
        assert!(error.what.contains("parameter 22"), "{error}");
        // SetGameCompletionPercentage clamped.
        call(&mut w, c, 844, &[F(250.0)]);
        assert_eq!(w.interface.completion, 100.0);
        call(&mut w, c, 844, &[F(-3.0)]);
        assert_eq!(w.interface.completion, 0.0);
        // SetAutoLevelUp: a member of the pool alone.
        call(&mut w, c, 385, &[O(c), I(1)]);
        assert_eq!(call(&mut w, c, 384, &[O(c)]), [I(0)]);
        let hero = w.hero();
        call(&mut w, c, 385, &[O(hero), I(1)]);
        assert_eq!(call(&mut w, c, 384, &[O(hero)]), [I(1)]);
        // CharGen_ClearAbilityList with no tables: no ability's type known, all kept.
        w.get_mut(c).unwrap().abilities.insert(10500);
        call(&mut w, c, 320, &[O(c), I(0)]);
        assert!(w.get(c).unwrap().abilities.contains(&10500));
    }

    /// SetMapPinState sets a waypoint's alone, any non-zero as 1; GetMapPinState is -1 for anything
    /// else. SetMapPatchState aborts the script, as the exe's null function does (waypatches.md).
    #[test]
    fn map_pins_are_waypoints_and_patches_abort() {
        use crate::combat::tests::call;
        use Value::{Int as I, Object as O};
        let mut world = World::default();
        let pin = world.add(ObjectType::Waypoint, "wp", "wp", world.module(), [0.0; 3]);
        let c = world.add(ObjectType::Creature, "c", "c", world.module(), [0.0; 3]);
        assert_eq!(call(&mut world, c, 653, &[O(pin)]), [I(0)]);
        call(&mut world, c, 652, &[O(pin), I(5)]);
        assert_eq!(call(&mut world, c, 653, &[O(pin)]), [I(1)]);
        call(&mut world, c, 652, &[O(c), I(1)]);
        assert_eq!(call(&mut world, c, 653, &[O(c)]), [I(-1)]);
        assert!(!world.get(c).unwrap().state.contains_key("map_note_enabled"));
        let ops = vec![
            int(1),
            Op::Const(Value::Object(pin)),
            Op::Action { command: 649, args: 2 },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let error = Machine::default()
            .run(&script, &mut Functions::new(&mut world))
            .unwrap_err();
        assert!(error.what.contains("-642"), "{error}");
    }

    /// OpenInventory(oObject, oPlayer, bCanAddItems), pushed last argument first.
    fn open_inventory(world: &mut World, object: u32, player: u32, can_add: i32) {
        let o = |o: u32| Op::Const(Value::Object(o));
        run(
            world,
            vec![
                int(can_add),
                o(player),
                o(object),
                Op::Action { command: 410, args: 3 },
                Op::Retn,
            ],
        );
    }

    #[test]
    fn open_inventory_keeps_a_container_opened_by_a_creature_as_read() {
        let mut world = World::default();
        let hero = world.hero();
        let chest = world.add(ObjectType::Placeable, "chest", "", OBJECT_INVALID, [0.0; 3]);
        let store = world.add(ObjectType::Store, "store", "", OBJECT_INVALID, [0.0; 3]);
        let waypoint = world.add(ObjectType::Waypoint, "wp", "", OBJECT_INVALID, [0.0; 3]);
        // A placeable, by a creature, can add: kept, +0x618 = 0.
        open_inventory(&mut world, chest, hero, 1);
        assert_eq!(world.interface.open_container, Some(chest));
        assert!(world.interface.open_container_can_add);
        assert_eq!(world.get(chest).unwrap().state.get(crate::loot::CANNOT_ADD), Some(&0));
        // Read-only: the flag set, the message's byte clear.
        open_inventory(&mut world, chest, hero, 0);
        assert!(!world.interface.open_container_can_add);
        assert_eq!(world.get(chest).unwrap().state.get(crate::loot::CANNOT_ADD), Some(&1));
        // A store and a creature have an inventory (vtable +0x34); the flag is a placeable's alone.
        open_inventory(&mut world, store, hero, 0);
        assert_eq!(world.interface.open_container, Some(store));
        assert_eq!(world.get(store).unwrap().state.get(crate::loot::CANNOT_ADD), None);
        open_inventory(&mut world, hero, hero, 1);
        assert_eq!(world.interface.open_container, Some(hero));
        // Refused: an object without an inventory, an opener that is not a creature, an unknown object.
        world.interface.open_container = None;
        open_inventory(&mut world, waypoint, hero, 1);
        open_inventory(&mut world, chest, store, 1);
        open_inventory(&mut world, 9999, hero, 1);
        assert_eq!(world.interface.open_container, None);
        assert_eq!(world.get(chest).unwrap().state.get(crate::loot::CANNOT_ADD), Some(&1));
    }

    #[test]
    fn item_upgrade_and_fade_map_are_asked_of_the_host() {
        let mut world = World::default();
        let (log, stack) = run(
            &mut world,
            vec![
                Op::Action { command: 636, args: 0 },
                Op::Action { command: 309, args: 0 },
                Op::Retn,
            ],
        );
        assert!(stack.is_empty());
        assert!(world.interface.item_upgrade_asked);
        assert!(world.interface.fade_map_asked);
        assert_eq!(log, ["gui: item upgrade", "gui: fade map"]);
    }

    #[test]
    fn begin_slideshow_keeps_the_conversation_cut_at_the_first_dot() {
        let mut world = World::default();
        let r = |n: &str| Op::Const(Value::Resource(Arc::from(n)));
        let (_, stack) = run(
            &mut world,
            vec![r("epi_slides.dlg.bak"), Op::Action { command: 632, args: 1 }, Op::Retn],
        );
        assert!(stack.is_empty());
        assert_eq!(world.interface.slideshow.as_deref(), Some("epi_slides"));
        run(
            &mut world,
            vec![r("cir_slides"), Op::Action { command: 632, args: 1 }, Op::Retn],
        );
        assert_eq!(world.interface.slideshow.as_deref(), Some("cir_slides"));
    }
}
