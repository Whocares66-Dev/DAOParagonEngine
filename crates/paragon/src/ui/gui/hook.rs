//! The engine's side of a movie: its fscommands and ExternalInterface calls answered (GuiFSCommand, GuiExternal).

use crate::conversation::dialogue::talks::Talks;
use crate::ui::gui::SharedTree;
use crate::ui::gui::dispatch::{Cx, dispatch};
use crate::ui::gui::lend::Lend;
use bevy::prelude::*;
use paragon_core::gui::system::first_prereq_of;
use paragon_core::gui::tree::{Invoke, Tree};
use paragon_gui::player::{ExternalValue, Host, Reply};
use std::sync::{Arc, Mutex};

/// `GuiFSCommand::SetCursor` 0x0051C420: the movie's cursor (+0xE4, 0x0051C474) becomes the command's whole argument as it
/// is, empty included, in place of what it last asked for; no other movie's is touched and nothing is answered.
pub(crate) fn gui_fs_command_set_cursor(tree: &mut Tree, movie: &str, args: &str) {
    tree.cursors.insert(movie.to_owned(), args.to_owned());
}

/// `GuiFSCommand::QuitGame` 0x0051BB50: `EclipseGame::Shutdown` (0x004031F0) on the game, whatever the arguments, nothing
/// answered. The exit is asked for ([`quit_asked`] sends the app's exit, with the exit code 0 `s_exitCode` holds,
/// 0x004031FF), and the profile is written on it (`profile::write_at_exit`, 0x004031FA → 0x0048A030).
pub(crate) fn gui_fs_command_quit_game(tree: &mut Tree) {
    tree.quit = true;
}

/// `GuiExternal::SendMessage` 0x0051C800: with a value and the first a string (0x0051C829, 0x0051C832), the message
/// `BuildSendMessage` makes of them (0x0051C83B; messages.rs `from_values`), if it makes one (0x0051C855, 0x0051C859), is
/// handed to `send` before the call returns (`Messages::Send` 0x004D20C0 at 0x0051C85D, which runs the handler inside the
/// call); the function is void, so nothing is answered. Left: the release of the exe's message (0x0051C87C; the text is
/// dropped here), and `BuildSendMessage`'s token for the path before the last dot (0x00524EEB..0x00524F08: no message
/// without a token and its target), which Paragon's handlers do not have: they take their target from the text.
pub(crate) fn gui_external_send_message(args: &[ExternalValue], send: impl FnOnce(&str)) -> ExternalValue {
    if let Some(message) = crate::ui::messages::from_values(args) {
        send(&message);
    }
    ExternalValue::Undefined
}

/// The engine's side of a movie.
pub(super) struct Hook {
    pub(super) install: Arc<daolib_sys::Index>,
    pub(super) talks: Talks,
    pub(super) tree: Arc<Mutex<Tree>>,
    pub(super) calls: Arc<Mutex<Vec<String>>>,
    pub(super) messages: Arc<Mutex<Vec<String>>>,
    /// The interface sounds the movie asked for (`PlayGUISound`).
    pub(super) sounds: crate::audio::gamesound::InterfaceSounds,
    /// The movie's context fscommands, for the input's groups (input/contexts.rs).
    pub(super) contexts: crate::input::contexts::ContextCommands,
    pub(super) movie: String,
    /// `dialog_tags` (table 143): DialogTag, MarkupTag, in row order.
    pub(super) tags: Vec<(String, String)>,
    /// The tactics tables the tactics screen's lists are made from, read on its first ask.
    pub(super) tactics: paragon_core::gui::panels::tactics::Tables,
    /// What the movie's call may reach (see [`Lend`]).
    pub(super) lend: Lend,
    /// The movie's time scale (`GuiMovie` +0x30), shared with its [`Movie`], whose step runs at it.
    pub(super) time_scale: Arc<Mutex<f32>>,
    /// How many `AdvanceFrame`s have stepped the movie (`GuiMovie` +0x104, 0 as it is made: a new player, a new hook).
    pub(super) advanced: i32,
    /// The steps its `AdvanceFrame`s asked for, shared with its [`Movie`], which takes them after its step.
    pub(super) advances: Arc<Mutex<Vec<f32>>>,
}

impl Hook {
    fn log(&self, line: String) {
        debug!("gui {}: {line}", self.movie);
        self.calls.lock().unwrap().push(line);
    }

    /// The text of the attribute a `GetValue`/`GetString`/`GetNumber` path names (`TokenManager::Find` 0x005C6E80), none
    /// for a path the tree lacks, which is logged the first time it is asked for.
    fn tree_value(&self, name: &str, path: &str) -> Option<String> {
        let mut tree = self.tree.lock().unwrap();
        let text = tree.get(path);
        if text.is_none() && tree.missing.insert(path.to_owned()) {
            drop(tree);
            self.log(format!("{name} {path}: nothing"));
        }
        text
    }

    /// A movie's message sent (`Messages::Send` 0x004D20C0), by the fscommand's text or `GuiExternal::SendMessage`'s
    /// values (0x0051C800) made into the same text.
    fn send_message(&mut self, message: &str) {
        // The tactics screen's own messages, taken as they are sent: the movie reads the rows straight after.
        crate::ui::tactics::make(&mut self.tactics, &self.install);
        if crate::ui::tactics::hook_message(
            &mut self.tree.lock().unwrap(),
            &self.tactics,
            Some(&self.install),
            message,
        ) {
            return;
        }
        // Answered as it is sent, as the engine's `Messages::Send` is: the movie reads the result on its next line.
        let tree = SharedTree(self.tree.clone());
        let handled = self.lend.with(|lent| {
            dispatch(
                &mut Cx {
                    tree: &tree,
                    world: &mut lent.world,
                    install: &self.install,
                    cache: &mut lent.cache,
                    talks: &self.talks,
                    job: &mut lent.job,
                    chargen: &mut lent.chargen,
                },
                message,
            )
        });
        if handled != Some(true) {
            self.messages.lock().unwrap().push(message.to_owned());
        }
    }
}

impl Host for Hook {
    fn fscommand(&mut self, name: &str, args: &str) -> Option<Reply> {
        match name {
            // "<id> ...": the talk table's string, empty for an id it lacks (`GuiFSCommand::GetTlkString` 0x0051EAE0, core's
            // `gui_fs_command_get_tlk_string`: the id up to the first space, the rest unread).
            "GetTlkString" => {
                let mut id = 0;
                let text = paragon_core::gui::system::gui_fs_command_get_tlk_string(args, |i| {
                    id = i;
                    self.talks.string(i)
                });
                // The options movie's labels of what Paragon does not act on say so.
                let text = if self.movie == "optionsmenu" {
                    paragon_core::gui::panels::options::annotate(id, text)
                } else {
                    text
                };
                Some(ExternalValue::String(text).into())
            }
            // "<table>": how many rows the table has, 0 with no such table (the table is its m2da number;
            // `GuiFSCommand::GetNum2DARows` 0x0051C4B0, core's `gui_fs_command_get_num_2da_rows`; `GetNumM2DARows`
            // shares its code).
            "GetNum2DARows" | "GetNumM2DARows" => {
                let rows = paragon_core::gui::system::gui_fs_command_get_num_2da_rows(args, |table| {
                    self.install.worksheet_rows(table).ok().map(|r| r.len())
                });
                Some(ExternalValue::Number(rows).into())
            }
            // "<table> <row> <column>" as core reads each form (`gui_fs_command_cell_ask`: `Get2DAValueByColumnName` 0x00521320,
            // `ByRowIndexColumnName` 0x00521120, `ByRowIndexColumnHash` 0x00520F80, `GetM2DAValueByIndex` 0x00520870,
            // `GetM2DAValue` 0x00520AD0, `Get2DAValueByIndex` 0x005215D0). The cell is written by its column's type (core's
            // `gui_fs_command_get_2da_value`); a table, row or column not found answers the empty string (type 5 always:
            // 0x005210B4; `Get2DAValue` 0x00520D30's 0x00520F24; `Get2DAValueByIndex`'s 0x005216F3), the M2DA forms null
            // (type 1, preset at 0x00520945 and 0x00520BA5).
            "Get2DAValue"
            | "Get2DAValueByIndex"
            | "Get2DAValueByColumnName"
            | "Get2DAValueByRowIndexColumnHash"
            | "Get2DAValueByRowIndexColumnName"
            | "GetM2DAValueByIndex"
            | "GetM2DAValue" => {
                let ask = paragon_core::gui::system::gui_fs_command_cell_ask(name, args)?;
                let found = (|| {
                    let row = if ask.row_is_index {
                        *self
                            .install
                            .worksheet_rows(ask.table)
                            .ok()?
                            .get(usize::try_from(ask.row).ok()?)?
                    } else {
                        ask.row
                    };
                    let hash = match ask.column {
                        paragon_core::gui::system::CellColumn::Name(name) => daolib_sys::gda_column_hash(name),
                        paragon_core::gui::system::CellColumn::Hash(hash) => hash,
                        // The column's place, the ID column counted (`Index::worksheet_columns` lists it first).
                        paragon_core::gui::system::CellColumn::Place(place) => *self
                            .install
                            .worksheet_columns(ask.table)
                            .ok()?
                            .get(usize::try_from(place).ok()?)?,
                    };
                    let cell = self.install.worksheet_cell_hashed(ask.table, row, hash).ok()?;
                    Some((row, hash, cell))
                })();
                if ask.typed {
                    // DAOLib's cells say number or text and whether a number's column is a float (type 2). Left: a bool
                    // column's cell (type 3, the exe's bool answer at 0x00520C74) comes from DAOLib as a whole number like
                    // an int's, with nothing to tell the two apart, so it is answered as the number 0 or 1; core's rule
                    // takes the bool once DAOLib gives a cell's column type.
                    let cell = found.as_ref().map(|(row, hash, cell)| match cell {
                        daolib_sys::Cell::Number(v) if self.install.worksheet_cell_is_float(ask.table, *row, *hash) => {
                            paragon_core::gui::system::M2daCell::Float(*v as f32)
                        }
                        daolib_sys::Cell::Number(v) => paragon_core::gui::system::M2daCell::Int(*v as i32),
                        daolib_sys::Cell::Text(t) => paragon_core::gui::system::M2daCell::Text(t),
                    });
                    let value = match paragon_core::gui::system::gui_fs_command_get_m2da_value(cell) {
                        paragon_core::gui::system::M2daValue::Null => ExternalValue::Null,
                        paragon_core::gui::system::M2daValue::Bool(b) => ExternalValue::Bool(b),
                        paragon_core::gui::system::M2daValue::Number(v) => ExternalValue::Number(v),
                        paragon_core::gui::system::M2daValue::String(s) => ExternalValue::String(s),
                    };
                    return Some(value.into());
                }
                let text =
                    paragon_core::gui::system::gui_fs_command_get_2da_value(found.as_ref().map(|(row, hash, cell)| {
                        let number = cell.number();
                        let float = number.is_some() && self.install.worksheet_cell_is_float(ask.table, *row, *hash);
                        (number, cell.text(), float)
                    }));
                Some(ExternalValue::String(text).into())
            }
            // The markup the designers wrote (`<header>`, `<b>`...; FS `ReplaceDesignerTags` 0x0051F410, EI 0x0051F2F0) turned into what a text field takes: left as it is,
            // the text fields' own HTML takes it.
            "ReplaceDesignerTags" => {
                let text = self
                    .tree
                    .lock()
                    .unwrap()
                    .replace_designer_tags(args, &self.tags, |id| self.talks.string(id));
                self.log(format!("ReplaceDesignerTags {args:?} -> {text:?}"));
                // The `<img>` the tooltips' header ends with (FloatingTooltip.as: HTML_HEADER_CLOSE) stays: Paragon's Ruffle (the
                // fork Whocares66-Dev/ruffle, branch paragon-gfx-img: ea24ef78 and our commits) lays it out in the line as
                // Scaleform does (#73).
                Some(ExternalValue::String(text).into())
            }
            // "<decimals> <number>": the number's text formatted as GetNumberFormatW does (core's `format_float`, 0x0051D4B0).
            "FormatFloat" => {
                let text = paragon_core::gui::panels::datetime::format_float(args);
                Some(ExternalValue::String(text).into())
            }
            // `GuiFSCommand::GetItemStat` 0x007152F0, "<item> <stat>" (core's `gui_fs_command_get_item_stat`): the world's
            // item of that id answers its GetItemStat, the number; no such item, or nothing lent, no answer.
            "GetItemStat" => {
                let data = crate::scripting::install_data::InstallData::new(&self.install, None);
                let stat = self.lend.with(|lent| {
                    paragon_core::gui::system::gui_fs_command_get_item_stat(&lent.world.0, &data, args)
                })??;
                Some(ExternalValue::Number(f64::from(stat)).into())
            }
            // A specialization's achievement (HasAchievement 0x007163D0 → `OnlineFeatures::HasAchievementByName` 0x0047A610:
            // the name exact, its record's +0x10C; a name not listed is false), core's `Interface::has_achievement_by_name`
            // asked of the script world's records, which start from the player's profile (scripting.rs `seed_achievements`;
            // see `specialisation_open`). Nothing lent, no answer.
            "HasAchievement" => {
                let data = crate::scripting::install_data::InstallData::new(&self.install, Some(&self.talks));
                let has = self
                    .lend
                    .with(|lent| lent.world.0.interface.has_achievement_by_name(Some(&data), args))?;
                Some(ExternalValue::Bool(has).into())
            }
            // "<creature> <ability>": `GuiFSCommand::HasAbilityPreRequisites` 0x00715E10, asked of the world's creature
            // (`paragon_core::scripting::commands::Functions::has_ability_pre_requisites`); no such creature, no answer.
            "HasAbilityPreRequisites" => {
                let open = self.lend.with(|lent| {
                    crate::scripting::with_functions(
                        &mut lent.world,
                        &self.install,
                        &mut lent.cache,
                        Some(&self.talks),
                        |f| f.has_ability_pre_requisites(args),
                    )
                })??;
                Some(ExternalValue::Bool(open).into())
            }
            // "<ability>" (FirstPrereqOf 0x00715F70): [`first_prereq_of`], answered as a number.
            "FirstPrereqOf" => {
                let data = crate::scripting::install_data::InstallData::new(&self.install, Some(&self.talks));
                Some(ExternalValue::Number(f64::from(first_prereq_of(&data, args))).into())
            }
            // "<creature> <item>": `GuiFSCommand::CreatureCanUseItem` 0x00715180, asked of the world's creature and item
            // (`paragon_core::scripting::commands::Functions::creature_can_use_item`), the number 1 or 0; either missing, no answer.
            "CreatureCanUseItem" => {
                let can = self.lend.with(|lent| {
                    crate::scripting::with_functions(
                        &mut lent.world,
                        &self.install,
                        &mut lent.cache,
                        Some(&self.talks),
                        |f| f.creature_can_use_item(args),
                    )
                })??;
                Some(ExternalValue::Number(f64::from(u8::from(can))).into())
            }
            // "<item> <creature>" (0x00715440): requirements.rs. An item that is not there answers the empty string. Both ids
            // come in turn from one wide stringstream's `operator>>` (`read_unsigned`, 0x00715518 and 0x0071552D), each preset
            // 0xFFFFFFFF (0x00715501), which is no object; after a failed read nothing more is read.
            "GetItemRequirements" => {
                let (item, creature) = paragon_core::game::items::can_use::get_item_requirements_ids(args);
                let creature = i64::from(creature);
                let tree = self.tree.lock().unwrap();
                let answer = crate::ui::requirements::answer(&tree, &self.install, &self.talks, item, creature);
                Some(ExternalValue::String(answer).into())
            }
            // `GuiFSCommand::HasAbility` 0x00715CA0, "<creature> <ability>" (core's `gui_fs_command_has_ability`): whether
            // the world's creature of that id has the ability (`CCCreatureStats::HasAbility` 0x0071BEC0, its own list), the
            // number 1 or 0; no such creature, or nothing lent, no answer.
            "HasAbility" => {
                let has = self.lend.with(|lent| {
                    paragon_core::gui::system::gui_fs_command_has_ability(args, |creature, ability| {
                        lent.world
                            .0
                            .get(creature)
                            .map(|o| o.abilities.contains(&(ability as i32)))
                    })
                })??;
                Some(ExternalValue::Number(f64::from(u8::from(has))).into())
            }
            // `GuiFSCommand::IsModalAbilityActive` 0x00716250, "<creature> <ability>" (core's
            // `gui_fs_command_is_modal_ability_active`): whether the ability is in the creature's active modal list, the number
            // 1 or 0; no such creature, the bool false. Nothing lent, no answer.
            "IsModalAbilityActive" => {
                let active = self.lend.with(|lent| {
                    paragon_core::gui::system::gui_fs_command_is_modal_ability_active(args, |creature, ability| {
                        lent.world
                            .0
                            .get(creature)
                            .map(|o| o.creature.modal.contains(&(ability as i32)))
                    })
                })?;
                Some(
                    match active {
                        Some(active) => ExternalValue::Number(f64::from(u8::from(active))),
                        None => ExternalValue::Bool(false),
                    }
                    .into(),
                )
            }
            // The tactics screen's lists (gui_tactics.rs): `_root.fsc_retval`, and for targets and conditions `fsc_retval2`.
            "ListTacticTargets"
            | "ListTacticBaseConditions"
            | "ListTacticConditions"
            | "ListTacticActions"
            | "ListTacticAbilities"
            | "ListTacticModalAbilities"
            | "ListTacticItems" => {
                crate::ui::tactics::make(&mut self.tactics, &self.install);
                let tree = self.tree.lock().unwrap();
                let ability = |a| crate::ui::tactics::ability_columns(&self.tactics, &self.install, a);
                let lists = paragon_core::gui::panels::tactics::Lists {
                    ability: &ability,
                    tables: &self.tactics,
                    members: &tree.members,
                    pool: &tree.pool,
                    hero: tree.hero,
                    party_items: &tree.party_items,
                };
                let (a, b) = match name {
                    // `GuiFSCommand::ListTacticTargets` 0x00714860: target types as `_root.fsc_retval`, ids as `fsc_retval2`.
                    "ListTacticTargets" => {
                        let (t, ids) = lists.list_tactic_targets(args);
                        (t, Some(ids))
                    }
                    // `GuiFSCommand::ListTacticBaseConditions` 0x00714A00: the base conditions as `_root.fsc_retval`.
                    "ListTacticBaseConditions" => (lists.list_tactic_base_conditions(args), None),
                    // `GuiFSCommand::ListTacticConditions` 0x00714AF0: conditions as `_root.fsc_retval`, ids as
                    // `fsc_retval2`.
                    "ListTacticConditions" => {
                        let (c, ids) = lists.list_tactic_conditions(args);
                        (c, Some(ids))
                    }
                    // `GuiFSCommand::ListTacticActions` 0x00714E20: the command types as `_root.fsc_retval`.
                    "ListTacticActions" => (lists.list_tactic_actions(args), None),
                    "ListTacticAbilities" => (lists.list_tactic_abilities(args), None),
                    // `GuiFSCommand::ListTacticModalAbilities` 0x00714D30: the modes as `_root.fsc_retval`.
                    "ListTacticModalAbilities" => (lists.list_tactic_modal_abilities(args), None),
                    // `GuiFSCommand::ListTacticItems` 0x00714770: `atol` of the whole argument (0x007147AE), the
                    // target type `ListItems` (0x007AF6C0) is given; the ids set as `_root.fsc_retval`'s int array.
                    _ => (lists.items(paragon_core::scripting::strings::atol(args)), None),
                };
                drop(tree);
                self.log(format!("{name} {args} -> {a:?} {b:?}"));
                let list = |v: Vec<i32>| {
                    ExternalValue::List(v.into_iter().map(|x| ExternalValue::Number(f64::from(x))).collect())
                };
                Some(Reply(list(a), b.map(list)))
            }
            // "<id>": an object's name (the per-follower targets' and conditions').
            // `GuiFSCommand::GetObjectNameByID` 0x007160B0: the object's name, "" with none.
            "GetObjectNameByID" => {
                let name = paragon_core::gui::panels::tactics::gui_fs_command_get_object_name_by_id(
                    &self.tree.lock().unwrap().object_names,
                    args,
                );
                Some(ExternalValue::String(name).into())
            }
            // `GuiFSCommand::GetNumMembers` 0x0051BE40: the attribute's child count (for a path the tree lacks the exe sets no answer and the movie keeps its preset; here 0).
            "GetNumMembers" => Some(ExternalValue::Number(self.tree.lock().unwrap().count(args.trim()) as f64).into()),
            // `GuiFSCommand::SetValue` 0x0051BD40 and `SetValueUnicode` 0x0051F6E0: the path up to the first space, the rest the
            // value (with no space both the whole argument), set on the attribute (nothing for a path the tree lacks);
            // SetValueUnicode's value is decoded to 16-bit units (`Tree::set_value_unicode`).
            "SetValue" | "SetValueUnicode" => {
                debug!("gui {}: {name} {args}", self.movie);
                let message = {
                    let mut tree = self.tree.lock().unwrap();
                    if name == "SetValueUnicode" {
                        tree.set_value_unicode(args)
                    } else {
                        tree.set_value(args)
                    }
                };
                if let Some(message) = message {
                    self.messages.lock().unwrap().push(message);
                }
                None
            }
            // The menu's New Game (the engine: GUIScene's LoadModule, then the module's creation): `LoadModule <module>`,
            // handed on with the movie that sent it (`GuiFSCommand::LoadModule` 0x0051B8D0's first argument).
            "LoadModule" => {
                self.log(format!("LoadModule {args}"));
                self.messages
                    .lock()
                    .unwrap()
                    .push(format!("LoadModule {} {args}", self.movie));
                None
            }
            // The start menu's Quit (StartMenu.as:150): the game quits (0x0051BB50).
            "QuitGame" => {
                info!("gui {}: QuitGame", self.movie);
                gui_fs_command_quit_game(&mut self.tree.lock().unwrap());
                None
            }
            // "<event path>": the whole argument, untrimmed, is the event's path, played in 2-D (`GuiFSCommand::PlaySound`
            // 0x0051D300, core's `gui_fs_command_play_sound`, → 0x00522BF0); an empty one plays nothing.
            "PlaySound" => {
                if let Some(path) = paragon_core::gui::sound::gui_fs_command_play_sound(args) {
                    self.sounds.event(path);
                }
                None
            }
            // As PlayGUISound, stopping the event (`GuiFSCommand::StopGUISound` 0x0051BC50, core's
            // `gui_fs_command_stop_gui_sound`, → 0x00522DC0). The column trimmed is `GUIManager::StopGUISound`'s
            // `ECString::Trim` (0x00522E49).
            "StopGUISound" => {
                let (row, column) = paragon_core::gui::sound::gui_fs_command_stop_gui_sound(args);
                self.sounds.stop(row, column.trim());
                None
            }
            "SendMessage" => {
                info!("gui {}: SendMessage {args}", self.movie);
                self.send_message(args);
                None
            }
            // "<row of sound_gui> <column>": the interface's sound (`GuiFSCommand::PlayGUISound` 0x0051BB60, core's
            // `gui_fs_command_play_gui_sound`; gamesound.rs plays it). The column goes as it was cut: trimming it is
            // `GUIManager::PlayGUISound`'s (0x00522C30, core's `play_gui_sound`).
            "PlayGUISound" => {
                let (row, column) = paragon_core::gui::sound::gui_fs_command_play_gui_sound(args);
                self.sounds.push(row, column);
                None
            }
            // The input's groups: the movie's contexts and the messages each lets through (input/contexts.rs).
            "CreateContext"
            | "PushContext"
            | "PopContext"
            | "ActivateContext"
            | "DeactivateContext"
            | "EnableGameMessage"
            | "BlockGameMessage"
            | "BlockGameMessagesByDefault" => {
                if let Some(command) = paragon_core::input::contexts::ContextCommand::parse(name, args) {
                    self.contexts.send(command);
                }
                None
            }
            // `ScaleformManager::Update` (0x00516760) gives the movie's cursor to the interface's default each frame
            // (cursor.rs `interface_default`).
            "SetCursor" => {
                gui_fs_command_set_cursor(&mut self.tree.lock().unwrap(), &self.movie, args);
                None
            }
            // The load screens' `FinishIntro` and `FinishOutro` (LoadScreen.as): `GuiFSCommand::StopMovie` 0x0051CBF0 posts a
            // StopMovieMessage for the movie named, as it is, this movie's own when the name is empty (core's
            // `gui_fs_command_stop_movie`), and the manager's handler
            // (0x00511A50 -> 0x00511940) lets go of the buttons and runs `_root.FinishSceneFromGame`, whose `EndMovie` ends the
            // scene and clears the movie's intervals (SceneManager.as). The post is delivered in the GUI update, after the
            // movies' step: the call waits in `invokes` for the movie's next turn.
            "StopMovie" => {
                let movie = paragon_core::gui::system::gui_fs_command_stop_movie(&self.movie, args);
                self.tree
                    .lock()
                    .unwrap()
                    .invokes
                    .push(Invoke::new(movie, "_root", "FinishSceneFromGame"));
                None
            }
            // "<scale>": the movie's playback speed (`GuiFSCommand::SetTimeScale` 0x0051BEE0, core's
            // `gui_fs_command_set_time_scale`), which its step runs at (`drive`).
            "SetTimeScale" => {
                *self.time_scale.lock().unwrap() = paragon_core::gui::system::gui_fs_command_set_time_scale(args);
                None
            }
            // `GuiFSCommand::AdvanceFrame` 0x0051CCC0 (core's `gui_fs_command_advance_frame`): the movie's first two are
            // each a step of it by no time. The exe advances the view inside the call; Ruffle's player cannot be stepped
            // from within its own call, so the step waits in `advances` and is taken straight after the movie's step.
            "AdvanceFrame" => {
                if let Some(dt) = paragon_core::gui::system::gui_fs_command_advance_frame(&mut self.advanced) {
                    self.advances.lock().unwrap().push(dt);
                }
                None
            }
            // Nothing the shipped movies need: `Warning` 0x0051B3A0 (the exe's own is empty) and `MoveToFront` (registered
            // by no one).
            "MoveToFront" | "Warning" => None,
            _ => {
                self.log(format!("fscommand {name} {args}"));
                None
            }
        }
    }

    fn external(&mut self, name: &str, args: &[ExternalValue]) -> ExternalValue {
        let path = match args.first() {
            Some(ExternalValue::String(p)) => p.as_str(),
            _ => "",
        };
        match name {
            // The typed route (`ExternalCommands.SendMessageValues`, [`gui_external_send_message`]): the message the values
            // make is sent as the fscommand's is, answered as it is sent. No shipped movie calls it.
            "SendMessage" => {
                let movie = self.movie.clone();
                gui_external_send_message(args, |message| {
                    info!("gui {movie}: SendMessage (values) {message}");
                    self.send_message(message);
                })
            }
            // `GuiExternal::GetNumber` 0x0051CFD0 (core's `gui_external_get_number`): one string argument, its attribute's
            // number; anything else null.
            "GetNumber" => {
                let string = match args.first() {
                    Some(ExternalValue::String(p)) => Some(p.as_str()),
                    _ => None,
                };
                paragon_core::gui::system::gui_external_get_number(args.len(), string, |path| {
                    self.tree_value(name, path).map(|text| text.parse().unwrap_or(0.0))
                })
                .map_or(ExternalValue::Null, ExternalValue::Number)
            }
            // `GuiExternal::GetValue` 0x0051EC60 (`GetString` 0x0051EE00 is its jump; core's `gui_external_get_value`): one
            // string argument, its attribute's text; anything else null.
            "GetValue" | "GetString" => {
                let string = match args.first() {
                    Some(ExternalValue::String(p)) => Some(p.as_str()),
                    _ => None,
                };
                paragon_core::gui::system::gui_external_get_value(args.len(), string, |path| {
                    self.tree_value(name, path)
                })
                .map_or(ExternalValue::Null, ExternalValue::String)
            }
            // `GuiExternal::ReplaceDesignerTags` 0x0051F2F0 (core's `gui_external_replace_designer_tags`): the first
            // argument's string through ReplaceDesignerTags (0x0051F110, [`paragon_core::gui::tree::Tree::replace_designer_tags`]),
            // always answered as a string.
            "ReplaceDesignerTags" => {
                let first = match args.first() {
                    Some(ExternalValue::String(p)) => Some(p.as_str()),
                    _ => None,
                };
                let text = paragon_core::gui::system::gui_external_replace_designer_tags(first, |text| {
                    self.tree
                        .lock()
                        .unwrap()
                        .replace_designer_tags(text, &self.tags, |id| self.talks.string(id))
                });
                self.log(format!("external ReplaceDesignerTags {args:?} -> {text:?}"));
                ExternalValue::String(text)
            }
            // The characters the front movie's text field refuses (the popups' name entry): `GuiExternal::FilterKeyboardInput`
            // 0x0051C760: with exactly one argument (0x0051C78F), its string to `ScaleformManager::SetKeyboardFilter` 0x005110F0,
            // which pushes the text field's input group for a filter and pops it for none; any other count changes nothing.
            "FilterKeyboardInput" => {
                if let Some((filter, command)) = paragon_core::input::contexts::filter_keyboard_input(args.len(), path)
                {
                    self.contexts.send(command);
                    self.tree.lock().unwrap().illegal = filter;
                }
                ExternalValue::Undefined
            }
            // `GuiExternal::CanLevelUpFromCharacterSheet` 0x00713FE0: with exactly one argument (0x00714003), its creature
            // (core's `gui_external_id`) answers whether it can level up (`CCCreature::CanLevelUp`), a bool; any other count,
            // or no such creature (0x00714045), sets no value.
            "CanLevelUpFromCharacterSheet" => {
                let [ExternalValue::Number(n)] = args else {
                    return ExternalValue::Undefined;
                };
                let id = paragon_core::gui::system::gui_external_id(*n);
                let tree = self.tree.lock().unwrap();
                tree.members
                    .iter()
                    .find(|m| m.id == id)
                    .map_or(ExternalValue::Undefined, |m| ExternalValue::Bool(m.can_level_up))
            }
            // (GuiExternal::GetGender 0x007140C0): the creature's byte, 0 for no creature; any argument count but none (`JC` at
            // 0x007140E8). The id is core's `gui_external_id`, truncated.
            "GetGender" => {
                let id = match args.first() {
                    Some(ExternalValue::Number(n)) => i64::from(paragon_core::gui::system::gui_external_id(*n)),
                    _ => return ExternalValue::Undefined,
                };
                let tree = self.tree.lock().unwrap();
                let gender = tree
                    .members
                    .iter()
                    .chain(tree.chargen_creature.iter())
                    .find(|m| i64::from(m.id) == id)
                    .map_or(0, |m| m.gender);
                ExternalValue::Number(f64::from(gender))
            }
            // (GuiExternal::IgnoreItemRequirements 0x00713F00): one numeric argument (0x00713F23) and an item (0x00713F65), else no
            // answer; the id is core's `gui_external_id`, truncated. The answer is core's `ignores_requirements` (0x00755E50).
            "IgnoreItemRequirements" => {
                let [ExternalValue::Number(id)] = args else {
                    return ExternalValue::Undefined;
                };
                let tree = self.tree.lock().unwrap();
                let data = crate::scripting::install_data::InstallData::new(&self.install, None);
                tree.item(paragon_core::gui::system::gui_external_id(*id))
                    .map_or(ExternalValue::Undefined, |item| {
                        ExternalValue::Bool(paragon_core::game::items::can_use::ignores_requirements(
                            Some(&data),
                            &item.properties,
                        ))
                    })
            }
            // "<ability>": whether `GuiAbilityRecords::Find` (0x0062C730, core's `gui_ability_record_exists`) holds the
            // ability, the number 1 or 0 (`GuiExternal::AbilityExists` 0x0051D130, core's `gui_external_ability_exists`; the
            // crafting screen hides its runes' tab without Awakening's RUNECRAFTING, 410000). No argument, 0.
            "AbilityExists" => {
                let first = args.first().map(|a| match a {
                    ExternalValue::Number(n) => *n,
                    _ => f64::NAN,
                });
                let data = crate::scripting::install_data::InstallData::new(&self.install, None);
                ExternalValue::Number(paragon_core::gui::system::gui_external_ability_exists(first, |id| {
                    paragon_core::game::combat::gui_ability_record_exists(&data, id) // 0x0051D186
                }))
            }
            // The module's name (GuiExternal::GetCurrentModuleName 0x0051EE10, core's
            // `gui_external_get_current_module_name`, read into the tree): module +0x230 as a string, null with no module.
            // Character creation's first page shows its backgrounds box only in the campaign's module (CharGen.as
            // MakeNewCharacter: `== "single player"`, DAConstants.DAO_MODULE_NAME).
            "GetCurrentModuleName" => {
                let tree = self.tree.lock().unwrap();
                tree.module_name
                    .clone()
                    .map_or(ExternalValue::Null, ExternalValue::String)
            }
            // The level-up's ability of a list member (a token path; `GuiExternal::GetAbilityAttributes` 0x00714570): [ID, UseType, Icon, GUIType, PrereqAbilityID,
            // DisplayState], which the bridge puts in `_root.ReturnedAbilityAttributes` as the engine does.
            "GetAbilityAttributes" => {
                let tree = self.tree.lock().unwrap();
                let parts: Vec<&str> = path.split('.').collect();
                debug!("gui: GetAbilityAttributes {path}");
                match parts.as_slice() {
                    // The level-up's lists, and the skills' and the spells' (under the creature selected, gui_abilities.rs).
                    ["CharGenCreature", "Stats", list, n] | ["GUI", "SelectedChar", "Stats", list, n] => tree
                        .chain(list, n.parse().unwrap_or(usize::MAX))
                        .map_or(ExternalValue::Undefined, |c| {
                            ExternalValue::List(vec![
                                ExternalValue::Number(f64::from(c.entry.id)),
                                ExternalValue::Number(f64::from(c.entry.use_type)),
                                ExternalValue::String(c.entry.icon.clone()),
                                ExternalValue::Number(f64::from(c.entry.gui_type)),
                                ExternalValue::Number(f64::from(c.entry.prereq)),
                                ExternalValue::Number(f64::from(c.entry.state)),
                            ])
                        }),
                    _ => ExternalValue::Undefined,
                }
            }
            _ => {
                self.log(format!("external {name} {args:?}"));
                ExternalValue::Undefined
            }
        }
    }
}

pub(super) fn names_have(names: &[String], wanted: &str) -> bool {
    names.iter().any(|n| n == wanted)
}

#[cfg(test)]
mod tests {
    use crate::ui::gui::scene_host::quit_asked;

    use super::*;

    /// `GuiExternal::SendMessage` 0x0051C800 sends the message it builds inside the call (`Messages::Send` 0x004D20C0 at
    /// 0x0051C85D, before the RET): the send has run, once, with the message's text, when the call answers.
    #[test]
    fn gui_external_send_message_0x0051c800_sends_the_built_message_once_before_it_returns() {
        let mut sent = Vec::new();
        let args = [
            ExternalValue::String("GUI.GoToCodex".into()),
            ExternalValue::String("a".into()),
        ];
        gui_external_send_message(&args, |m| sent.push(m.to_owned()));
        assert_eq!(sent, ["GUI.GoToCodex a"]);
    }

    /// With no message built (no values, 0x0051C829; a first value not a string, 0x0051C832) `Messages::Send` is not
    /// called (the JZs at 0x0051C855 and 0x0051C859).
    #[test]
    fn gui_external_send_message_0x0051c800_sends_nothing_where_no_message_is_built() {
        let mut sent = 0;
        gui_external_send_message(&[], |_| sent += 1);
        gui_external_send_message(&[ExternalValue::Number(1.0)], |_| sent += 1);
        gui_external_send_message(
            &[ExternalValue::Bool(true), ExternalValue::String("GUI.GoToCodex".into())],
            |_| sent += 1,
        );
        assert_eq!(sent, 0);
    }

    /// `GuiExternal::SendMessage` 0x0051C800 is void (nothing answered up to the RET at 0x0051C88D), whether it sends or
    /// not.
    #[test]
    fn gui_external_send_message_0x0051c800_answers_nothing() {
        let answer = gui_external_send_message(&[ExternalValue::String("GUI.GoToCodex".into())], |_| {});
        assert!(matches!(answer, ExternalValue::Undefined));
        let answer = gui_external_send_message(&[], |_| {});
        assert!(matches!(answer, ExternalValue::Undefined));
        let answer = gui_external_send_message(&[ExternalValue::Number(1.0)], |_| {});
        assert!(matches!(answer, ExternalValue::Undefined));
    }

    /// The app with the frame's quit check alone, over `tree`.
    fn quit_app(tree: &SharedTree) -> App {
        let mut app = App::new();
        app.add_message::<AppExit>()
            .insert_resource(tree.clone())
            .add_systems(Update, quit_asked);
        app
    }

    /// `GuiFSCommand::QuitGame` 0x0051BB50 → `EclipseGame::Shutdown` 0x004031F0: the command asks the game to exit
    /// (`RequestExit` 0x00401BD0 at 0x00403207), and the frame's check sends a successful exit, `s_exitCode`'s 0.
    #[test]
    fn quit_game_0x0051bb50_asks_the_application_to_exit_successfully() {
        let tree = SharedTree::default();
        gui_fs_command_quit_game(&mut tree.0.lock().unwrap());
        assert!(tree.0.lock().unwrap().quit);
        let mut app = quit_app(&tree);
        app.update();
        assert_eq!(app.should_exit(), Some(AppExit::Success));
    }

    /// Without QuitGame no exit is asked for: the frame's check leaves the game running.
    #[test]
    fn quit_game_0x0051bb50_no_exit_without_the_command() {
        let tree = SharedTree::default();
        let mut app = quit_app(&tree);
        app.update();
        assert_eq!(app.should_exit(), None);
    }

    /// QuitGame takes nothing from the rest of the tree: what the movies wrote stays as it was when the exit is asked for
    /// (0x0051BB50 reads no argument and calls only Shutdown).
    #[test]
    fn quit_game_0x0051bb50_touches_nothing_else() {
        let mut t = Tree::default();
        t.written.insert("GUI.X".into(), "1".into());
        t.front_end = 2;
        gui_fs_command_quit_game(&mut t);
        assert!(t.quit);
        assert_eq!(t.written.get("GUI.X").map(String::as_str), Some("1"));
        assert_eq!(t.front_end, 2);
    }

    /// `GuiFSCommand::SetCursor` 0x0051C420 stores the whole argument as the movie's cursor (+0xE4): its case, spaces and
    /// ".cur" kept, nothing trimmed.
    #[test]
    fn gui_fs_command_set_cursor_0x0051c420_keeps_the_argument_as_given() {
        let mut tree = Tree::default();
        for name in ["Hand", " ibeam ", "hand2.CUR", "a b"] {
            gui_fs_command_set_cursor(&mut tree, "quickbar", name);
            assert_eq!(tree.cursors["quickbar"], name);
        }
    }

    /// 0x0051C420 assigns (0x0051C474): each call replaces the last, and the empty argument leaves the cursor empty, not
    /// "standard".
    #[test]
    fn gui_fs_command_set_cursor_0x0051c420_replaces_the_last_and_keeps_an_empty_one() {
        let mut tree = Tree::default();
        gui_fs_command_set_cursor(&mut tree, "quickbar", "Hand");
        gui_fs_command_set_cursor(&mut tree, "quickbar", "ibeam");
        assert_eq!(tree.cursors["quickbar"], "ibeam");
        gui_fs_command_set_cursor(&mut tree, "quickbar", "");
        assert_eq!(tree.cursors["quickbar"], "");
        assert_eq!(tree.cursors.len(), 1);
    }

    /// 0x0051C420 writes the calling movie's cursor alone (ESI the movie, 0x0051C453).
    #[test]
    fn gui_fs_command_set_cursor_0x0051c420_writes_only_the_calling_movies_cursor() {
        let mut tree = Tree::default();
        gui_fs_command_set_cursor(&mut tree, "quickbar", "Hand");
        gui_fs_command_set_cursor(&mut tree, "inventory", "ibeam");
        assert_eq!(tree.cursors["quickbar"], "Hand");
        assert_eq!(tree.cursors["inventory"], "ibeam");
    }

    /// 0x0051C420 writes nothing but the movie's cursor and answers nothing: no value, invoke or message follows.
    #[test]
    fn gui_fs_command_set_cursor_0x0051c420_touches_nothing_else() {
        let mut tree = Tree::default();
        let () = gui_fs_command_set_cursor(&mut tree, "quickbar", "Hand");
        assert!(tree.written.is_empty());
        assert!(tree.invokes.is_empty());
        assert_eq!(tree.cursors.len(), 1);
    }

    /// The movie's cursor as 0x0051C420 left it is what `ScaleformManager::Update` (0x00516760) makes the interface's
    /// default from: an empty one stays empty there, and so reaches `GUISystem::SetCursor` (0x00523960) as the empty name.
    #[test]
    fn gui_fs_command_set_cursor_0x0051c420_reaches_the_interfaces_cursor_as_it_is() {
        use paragon_core::input::cursor::interface_default;
        use paragon_core::input::cursor::{STANDARD, set_cursor};
        let mut tree = Tree::default();
        gui_fs_command_set_cursor(&mut tree, "quickbar", "Hand");
        let asked = Some(tree.cursors["quickbar"].clone());
        assert_eq!(interface_default(true, None, asked, false, STANDARD.to_owned()), "Hand");
        gui_fs_command_set_cursor(&mut tree, "quickbar", "");
        let asked = Some(tree.cursors["quickbar"].clone());
        let interface = interface_default(true, None, asked, false, STANDARD.to_owned());
        assert_eq!(set_cursor("", &interface), "");
    }
}
