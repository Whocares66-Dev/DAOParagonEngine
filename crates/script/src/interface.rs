//! Script functions of the interface, sound and music, the world map, achievements and the
//! game's own meta state (dev/plan.md, workstream 3): messages on screen, the GUIs scripts open,
//! the level-up and party picker flags, the game mode, the clock.
//!
//! Paragon has no interface, sound, music, cutscenes, movies, world map, achievements or saves
//! yet. Their functions take their arguments and do nothing, and a getter answers "not shown,
//! not unlocked, nothing"; where a setter has a getter, the state is kept here so the two agree.
//! What a player would read on screen goes to the log, as `DEBUG_PrintToScreen` does.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::functions::Functions;
use crate::machine::Machine;
use crate::value::{OBJECT_INVALID, Value};
use crate::world::ObjectType;

/// What the interface and the game's meta functions keep, in the world.
#[derive(Clone, Debug)]
pub struct Interface {
    /// `SetGameMode`'s `GM_*` (script.ldf), `GM_EXPLORE` (0) at first.
    pub game_mode: i32,
    /// `SetTrainingMode`'s mode, 0 for off.
    pub training_mode: i32,
    /// The plot `SetStoryPlot` named the story's, empty for none.
    pub story_plot: String,
    /// The highest level a creature reaches (`GetMaxLevel`). The exe reads it off the module
    /// (+0xC4); the campaign's 25 until the host gives the module's own.
    pub max_level: i32,
    /// The party picker's `PP_GUI_STATUS_*`, 0 at first.
    pub party_picker: i32,
    /// Party members flagged able to level up, and each one's auto level-up setting.
    pub can_level_up: HashSet<u32>,
    pub auto_level_up: HashMap<u32, i32>,
    /// Map pins by object, enabled or not; one never set is off (the template's own state is not
    /// read).
    pub map_pins: HashMap<u32, bool>,
    /// Map patches' states by object (-1 invisible); one never set is invisible, as a pin is off.
    pub map_patches: HashMap<u32, i32>,
    /// The abilities in each creature's quickslots (`SetQuickslot`), by creature and slot.
    pub quickslots: HashMap<(u32, i32), i32>,
    /// The world map: its GUI status (`WM_GUI_STATUS_*`), the primary and secondary maps, where
    /// the party stands on it, each location's `WM_LOCATION_*`, and whether it is open.
    pub world_map_gui: i32,
    pub world_map_primary: u32,
    pub world_map_secondary: u32,
    pub world_map_player: (u32, u32),
    pub world_map_locations: HashMap<u32, i32>,
    pub world_map_open: bool,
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
}

impl Default for Interface {
    fn default() -> Self {
        Self {
            game_mode: 0,
            training_mode: 0,
            story_plot: String::new(),
            max_level: 25,
            party_picker: 0,
            can_level_up: HashSet::new(),
            auto_level_up: HashMap::new(),
            map_pins: HashMap::new(),
            map_patches: HashMap::new(),
            quickslots: HashMap::new(),
            world_map_gui: 0,
            world_map_primary: OBJECT_INVALID,
            world_map_secondary: OBJECT_INVALID,
            world_map_player: (OBJECT_INVALID, OBJECT_INVALID),
            world_map_locations: HashMap::new(),
            world_map_open: false,
            achievements: HashSet::new(),
            achievement_names: HashSet::new(),
            achievement_counts: HashMap::new(),
            names: HashMap::new(),
            cheat_used: false,
            completion: 0.0,
            paused: false,
        }
    }
}

/// Functions of systems Paragon does not have, by number and argument count: their arguments
/// taken, nothing done, nothing returned.
const NOTHING_YET: &[(u16, u8)] = &[
    (599, 5), // TakeScreenshot: the achievement screenshots
    (820, 3), // Screenshot
    (837, 1), // LogStoryEvent: the game's telemetry
    (174, 1), // SendToRunDatabase: the game's telemetry
    (513, 0), // DoAutoSave: no saves yet
    (832, 0), // SaveGamePostCampaign
    (322, 2), // SetLoadHint: no loading screen
    (321, 2), // SetDeathHint: no death screen
    (696, 3), // WorldMapStartTravelling: no travel or random encounters yet
    (697, 0), // WorldMapCompleteRandomEncounter
    (477, 2), // PlaySound: no sound yet
    (480, 1), // PlaySoundObject
    (481, 1), // StopSoundObject
    (182, 2), // SetSoundSet
    (488, 2), // SetMusicVolumeStateByTag: no music yet
    (486, 1), // SetMusicIntensity
    (484, 1), // PlayMusic
    (332, 0), // RevealCurrentMap: no area map yet
    (309, 0), // OpenFadeMap
    (364, 2), // ShowAsAllyOnMap
    (839, 2), // SetPhysicsController: no physics yet
    (328, 2), // SetQuickslotBar: no quickbar
    (805, 2), // SetLookAtEnabled: heads do not track yet
    (803, 3), // FB_SetEffectResource: no post effects driven by scripts yet
    (804, 2), // FB_SetEffectEnabled
    (800, 2), // SetAtmosphere: the atmosphere is the area's alone yet
    (801, 4), // SetAtmosphereRGB
    (802, 0), // ResetAtmosphere
    (390, 0), // PreloadCharGen: no character generation yet
    (320, 2), // CharGen_ClearAbilityList
    (846, 1), // CloseQuestGroup: no journal yet
    (185, 2), // EnableWeaponTrail: no trails yet
    (843, 3), // BeginTrainingStep: no tutorial GUI
    (848, 2), // HighlightGuiElement
    (849, 1), // SetZoomLevel: the camera is Paragon's own
    (329, 2), // LockQuickslotBar: no quickbar
    (478, 1), // StopSound: no sound yet
    (485, 1), // StopMusic: no music yet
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
    (858, 2), // SetPartyPickerStage: no party picker GUI to stage
    (16, 0),  // DebugSpawnScriptDebugger: no script debugger
    (338, 2), // DEBUG_SendRawInputEvent: no input is faked
    (339, 2), // DEBUG_SetCursorPosition
];

/// GUIs a script opens, by number, argument count and name: their arguments taken and the GUI
/// named in the log, none being shown.
const GUIS: &[(u16, u8, &str)] = &[
    (794, 0, "party picker"),            // ShowPartyPickerGUI
    (447, 1, "store"),                   // OpenStore
    (410, 3, "inventory"),               // OpenInventory
    (779, 1, "chanter's board"),         // ShowChantersGUI
    (355, 1, "crafting"),                // ShowCraftingGUI
    (636, 0, "item upgrade"),            // OpenItemUpgradeGUI
    (746, 3, "character creation"),      // StartCharGen
    (362, 1, "start menu"),              // ShowStartMenu
    (173, 1, "movie"),                   // PlayMovie
    (632, 1, "slideshow"),               // BeginSlideshow
    (647, 6, "cutscene"),                // LoadCutscene
    (722, 1, "specialization"),          // ShowSpecUnlockedNotification
    (723, 2, "area unlocked"),           // ShowAreaUnlockedNotification
    (749, 2, "floaty icon"),             // ShowFloatyIcon
    (648, 1, "cutscene played"),         // PlayCutscene
    (771, 1, "death screen"),            // ShowDeathScreen
    (788, 0, "general scoreboard"),      // ShowGeneralScoreboardGUI
    (789, 0, "championship scoreboard"), // ShowChampionshipScoreboardGUI
    (790, 0, "tournament scoreboard"),   // ShowTournamentScoreboardGUI
];

impl Functions<'_> {
    /// An interface, sound or meta function by its number (one `arity` lists).
    pub(crate) fn interface_function(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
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
            // its end script.
            let cutscene = m.pop_string()?.to_string();
            for _ in 0..5 {
                m.pop()?;
            }
            self.world.set_game_mode(5, true);
            self.world.cutscene = Some(cutscene);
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
                // ShowPopup: its message from the talk table; no popup answers, so its event
                // never comes.
                let id = m.pop_int()?;
                for _ in 0..4 {
                    m.pop()?;
                }
                let text = self.data.and_then(|d| d.string(id)).unwrap_or_else(|| id.to_string());
                self.log.push(format!("popup: {text}"));
            }
            704 => {
                // DEBUG_ConsoleCommand: there is no console; logged, and nothing answers.
                let command = m.pop_string()?;
                self.log.push(format!("console: {command}"));
                m.push(Value::String(Arc::from("")));
            }
            809 => {
                // ReadIniEntry: DragonAge.ini is not read; every entry is empty.
                m.pop_string()?;
                m.pop_string()?;
                m.push(Value::String(Arc::from("")));
            }
            842 => ui.training_mode = m.pop_int()?,
            750 => ui.story_plot = m.pop_string()?.to_string(),
            840 => m.push(Value::Int(ui.max_level)),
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
            385 => {
                let o = m.pop_object()?;
                let auto = m.pop_int()?;
                ui.auto_level_up.insert(o, auto);
            }
            311 => ui.party_picker = m.pop_int()?,
            312 => m.push(Value::Int(ui.party_picker)),
            652 => {
                let pin = m.pop_object()?;
                let on = m.pop_int()? != 0;
                ui.map_pins.insert(pin, on);
            }
            653 => {
                let pin = m.pop_object()?;
                m.push(Value::Int(ui.map_pins.get(&pin).copied().unwrap_or(false).into()));
            }
            753 => {
                let location = m.pop_object()?;
                let status = m.pop_int()?;
                m.pop_int()?; // bSuppressActiveFlash
                ui.world_map_locations.insert(location, status);
            }
            755 => ui.world_map_primary = m.pop_object()?,
            756 => ui.world_map_secondary = m.pop_object()?,
            754 => {
                let map = m.pop_object()?;
                let location = m.pop_object()?;
                ui.world_map_player = (map, location);
            }
            752 => ui.world_map_gui = m.pop_int()?,
            757 => ui.world_map_open = true,
            387 => ui.world_map_open = false,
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
            844 => ui.completion = m.pop_float()?,
            188 => ui.paused = m.pop_int()? != 0,
            307 => {
                let o = m.pop_object()?;
                let id = m.pop_int()?;
                ui.names.insert(o, id);
            }
            487 => {
                // ActivateSoundByTag: every sound object of the tag made active or not.
                let tag = m.pop_string()?;
                let active = m.pop_int()? != 0;
                let ids: Vec<u32> = (0..).map_while(|n| self.world.by_tag(&tag, n)).collect();
                for id in ids {
                    if let Some(o) = self.world.get_mut(id).filter(|o| o.kind == ObjectType::Sound) {
                        o.active = active;
                    }
                }
            }
            // GetTime: the game's clock in seconds (the scripts' AI timers count seconds).
            705 => m.push(Value::Int(self.world.now as i32)),
            // GetPlayTime: this playthrough's seconds; the session's until saves are kept.
            830 => m.push(Value::Int(self.world.now as i32)),
            // GetPRCEnabled: no add-in (DLC) is loaded, as with IsPackageLoaded.
            828 => {
                m.pop_string()?;
                m.push(Value::Int(0));
            }
            // LinkAreaMiniMaps: there are no minimaps to link; FALSE.
            357 => {
                m.pop_string()?;
                m.pop_string()?;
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
            748 => {
                // SetQuickslot (oCreature, nSlot, nAbilityID, sItemTag): kept for GetQuickslot; the
                // item's tag is not.
                let o = m.pop_object()?;
                let slot = m.pop_int()?;
                let ability = m.pop_int()?;
                m.pop_string()?;
                ui.quickslots.insert((o, slot), ability);
            }
            330 => {
                let o = m.pop_object()?;
                let slot = m.pop_int()?;
                m.push(Value::Int(ui.quickslots.get(&(o, slot)).copied().unwrap_or(0)));
            }
            // The map patches. The exe registers no implementation of 649 and 650, nor 651 and
            // 654 at all (DAOLib dev/script_commands.csv): no shipped script calls them.
            649 => {
                let patch = m.pop_object()?;
                let state = m.pop_int()?;
                ui.map_patches.insert(patch, state);
            }
            650 => {
                let patch = m.pop_object()?;
                m.push(Value::Int(ui.map_patches.get(&patch).copied().unwrap_or(-1)));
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
            600 => {
                // SetWorldMapLocationLocName: the location's name, as SetLocName keeps one.
                let location = m.pop_object()?;
                let id = m.pop_int()?;
                ui.names.insert(location, id);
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
            // The options, not kept: debug helpers off, the lowest graphics detail (the scripts'
            // effects' VFX are not played), auto-pause off, special move floaties not shown, plot assist off
            // (GAME_PLOT_ASSIST_OFF); no DLC store (IsPRCAvailable).
            331 | 851 | 189 | 601 | 602 | 836 => m.push(Value::Int(0)),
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
        840 | 312 | 757 | 387 | 627 | 705 | 830 | 331 | 851 | 189 | 601 | 602 | 836 | 694 => 0,
        179 | 704 | 530 | 842 | 750 | 633 | 384 | 311 | 653 | 755 | 756 | 752 | 616 | 603 | 638 | 629 | 844 | 188
        | 828 | 310 | 650 | 618 | 831 => 1,
        809 | 747 | 760 | 385 | 652 | 754 | 617 | 307 | 487 | 357 | 213 | 330 | 649 | 600 | 640 | 857 => 2,
        770 | 753 | 651 | 654 => 3,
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

    #[test]
    fn the_world_map_and_story_are_kept() {
        let mut world = World::default();
        let map = world.add(ObjectType::Waypoint, "wm", "wm", world.module(), [0.0; 3]);
        let lothering = world.add(ObjectType::Waypoint, "wml", "wml", world.module(), [0.0; 3]);
        run(
            &mut world,
            vec![
                Op::Const(Value::Object(map)),
                Op::Action { command: 755, args: 1 },
                int(0),
                int(2),
                Op::Const(Value::Object(lothering)),
                Op::Action { command: 753, args: 3 },
                Op::Const(Value::Object(lothering)),
                Op::Const(Value::Object(map)),
                Op::Action { command: 754, args: 2 },
                Op::Action { command: 757, args: 0 },
                s("plt_main"),
                Op::Action { command: 750, args: 1 },
                Op::Retn,
            ],
        );
        let ui = &world.interface;
        assert_eq!(ui.world_map_primary, map);
        assert_eq!(ui.world_map_locations[&lothering], 2);
        assert_eq!(ui.world_map_player, (map, lothering));
        assert!(ui.world_map_open);
        assert_eq!(ui.story_plot, "plt_main");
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
                // OpenStore(hero).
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
        assert_eq!(log, ["floaty: Hello", "gui: store"]);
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
    fn quickslots_patches_and_counts_are_kept() {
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
                // GetMapPatchState(patch) before and after SetMapPatchState(patch, 2).
                Op::Const(Value::Object(patch)),
                Op::Action { command: 650, args: 1 },
                int(2),
                Op::Const(Value::Object(patch)),
                Op::Action { command: 649, args: 2 },
                Op::Const(Value::Object(patch)),
                Op::Action { command: 650, args: 1 },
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
                Value::Int(-1),
                Value::Int(2),
                Value::Object(patch),
                Value::Int(6),
                Value::Int(1),
                Value::Int(0),
            ]
        );
        assert_eq!(log, ["tutorial: 12", "gui: death screen"]);
    }
}
