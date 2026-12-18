use super::{Hook, gui_fs_command_quit_game, gui_fs_command_set_cursor, scaleform_to_reply};
use bevy::prelude::*;
use paragon_core::gui::{system::first_prereq_of, tree::Invoke};
use paragon_gui::player::{ExternalValue, Reply};

impl Hook {
    pub(super) fn handle_fscommand(&self, name: &str, args: &str) -> Option<Reply> {
        if let Some(scaleform) = &self.scaleform
            && let Some(handled) = scaleform.handle_fscommand(&self.movie, name, args)
        {
            return handled.map(scaleform_to_reply);
        }
        match name {
            // "<id> ...": the talk table's string, empty for an id it lacks (`GuiFSCommand::GetTlkString` 0x0051EAE0,
            // core's `gui_fs_command_get_tlk_string`: the id up to the first space, the rest unread).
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
            "GetNum2DARows" | "GetNumM2DARows" => Some(self.worksheet_rows(args)),
            // "<table> <row> <column>" as core reads each form (`gui_fs_command_cell_ask`: `Get2DAValueByColumnName`
            // 0x00521320, `ByRowIndexColumnName` 0x00521120, `ByRowIndexColumnHash` 0x00520F80, `GetM2DAValueByIndex`
            // 0x00520870, `GetM2DAValue` 0x00520AD0, `Get2DAValueByIndex` 0x005215D0). The cell is written by its
            // column's type (core's `gui_fs_command_get_2da_value`); a table, row or column not found answers the empty
            // string (type 5 always: 0x005210B4; `Get2DAValue` 0x00520D30's 0x00520F24; `Get2DAValueByIndex`'s
            // 0x005216F3), the M2DA forms null (type 1, preset at 0x00520945 and 0x00520BA5).
            "Get2DAValue"
            | "Get2DAValueByIndex"
            | "Get2DAValueByColumnName"
            | "Get2DAValueByRowIndexColumnHash"
            | "Get2DAValueByRowIndexColumnName"
            | "GetM2DAValueByIndex"
            | "GetM2DAValue" => self.worksheet_value(name, args),
            // The markup the designers wrote (`<header>`, `<b>`...; FS `ReplaceDesignerTags` 0x0051F410, EI 0x0051F2F0)
            // turned into what a text field takes: left as it is, the text fields' own HTML takes it.
            "ReplaceDesignerTags" => {
                let text = paragon_core::gui::system::gui_external_replace_designer_tags(Some(args), |text| {
                    self.tree
                        .lock()
                        .replace_designer_tags(text, &self.tags, |id| self.talks.string(id))
                });
                self.log(format!("ReplaceDesignerTags {args:?} -> {text:?}"));
                // The `<img>` the tooltips' header ends with (FloatingTooltip.as: HTML_HEADER_CLOSE) stays: Paragon's
                // Ruffle (the fork Whocares66-Dev/ruffle, branch paragon-gfx-img: ea24ef78 and our commits) lays it out
                // in the line as Scaleform does (#73).
                Some(ExternalValue::String(text).into())
            }
            // "<decimals> <number>": the number's text formatted as GetNumberFormatW does (core's `format_float`,
            // 0x0051D4B0).
            "FormatFloat" => {
                let text = paragon_core::gui::panels::datetime::format_float(args);
                Some(ExternalValue::String(text).into())
            }
            // `GuiFSCommand::GetItemStat` 0x007152F0, "<item> <stat>" (core's `gui_fs_command_get_item_stat`): the
            // world's item of that id answers its GetItemStat, the number; no such item, or nothing lent, no answer.
            "GetItemStat" => {
                let install = self.current_install();
                let data = crate::scripting::install_data::InstallData::new(&install, None);
                let stat = self
                    .lend
                    .with(|lent| paragon_core::gui::system::gui_fs_command_get_item_stat(&lent.world, &data, args))??;
                Some(ExternalValue::Number(f64::from(stat)).into())
            }
            // A specialization's achievement (HasAchievement 0x007163D0 → `OnlineFeatures::HasAchievementByName`
            // 0x0047A610: the name exact, its record's +0x10C; a name not listed is false), core's
            // `Interface::has_achievement_by_name` asked of the script world's records, which start from the player's
            // profile (scripting.rs `seed_achievements`; see core's `world::properties::can_level_up`). Nothing lent,
            // no answer.
            "HasAchievement" => {
                let install = self.current_install();
                let data = crate::scripting::install_data::InstallData::new(&install, Some(&self.talks));
                let has = self
                    .lend
                    .with(|lent| lent.world.interface().has_achievement_by_name(Some(&data), args))?;
                Some(ExternalValue::Bool(has).into())
            }
            // "<creature> <ability>": `GuiFSCommand::HasAbilityPreRequisites` 0x00715E10, asked of the world's creature
            // (`paragon_core::scripting::commands::Functions::has_ability_pre_requisites`); no such creature, no
            // answer.
            "HasAbilityPreRequisites" => {
                let install = self.current_install();
                let open = self.lend.with(|lent| {
                    crate::scripting::with_world_functions(
                        &mut lent.world,
                        &install,
                        &lent.cache,
                        Some(&self.talks),
                        |f| paragon_core::game::combat::has_ability_pre_requisites(f.game.world, f.game.tables, args),
                    )
                })??;
                Some(ExternalValue::Bool(open).into())
            }
            // "<ability>" (FirstPrereqOf 0x00715F70): [`first_prereq_of`], answered as a number.
            "FirstPrereqOf" => {
                let install = self.current_install();
                let data = crate::scripting::install_data::InstallData::new(&install, Some(&self.talks));
                Some(ExternalValue::Number(f64::from(first_prereq_of(&data, args))).into())
            }
            // "<creature> <item>": `GuiFSCommand::CreatureCanUseItem` 0x00715180, asked of the world's creature and
            // item (`paragon_core::scripting::commands::Functions::creature_can_use_item`), the number 1 or 0; either
            // missing, no answer.
            "CreatureCanUseItem" => {
                let install = self.current_install();
                let can = self.lend.with(|lent| {
                    crate::scripting::with_world_functions(
                        &mut lent.world,
                        &install,
                        &lent.cache,
                        Some(&self.talks),
                        |f| paragon_core::game::items::can_use::creature_can_use_item(&mut f.game, args),
                    )
                })??;
                Some(ExternalValue::Number(f64::from(u8::from(can))).into())
            }
            // "<item> <creature>" (0x00715440): requirements.rs. An item that is not there answers the empty string.
            // Both ids come in turn from one wide stringstream's `operator>>` (`read_unsigned`, 0x00715518 and
            // 0x0071552D), each preset 0xFFFFFFFF (0x00715501), which is no object; after a failed read nothing more is
            // read.
            "GetItemRequirements" => {
                let (item, creature) = paragon_core::game::items::can_use::get_item_requirements_ids(args);
                let tree = self.tree.lock();
                let install = self.current_install();
                let answer = self.lend.with(|lent| {
                    crate::scripting::with_world_functions(
                        &mut lent.world,
                        &install,
                        &lent.cache,
                        Some(&self.talks),
                        |f| crate::ui::requirements::answer(&tree, &mut f.game, item, i64::from(creature)),
                    )
                })?;
                Some(ExternalValue::String(answer).into())
            }
            // `GuiFSCommand::HasAbility` 0x00715CA0, "<creature> <ability>" (core's `gui_fs_command_has_ability`):
            // whether the world's creature of that id has the ability (`CCCreatureStats::HasAbility` 0x0071BEC0, its
            // own list), the number 1 or 0; no such creature, or nothing lent, no answer.
            "HasAbility" => {
                let has = self
                    .lend
                    .with(|lent| paragon_core::gui::system::gui_fs_command_has_ability(&lent.world, args))??;
                Some(ExternalValue::Number(f64::from(u8::from(has))).into())
            }
            // `GuiFSCommand::IsModalAbilityActive` 0x00716250, "<creature> <ability>" (core's
            // `gui_fs_command_is_modal_ability_active`): whether the ability is in the creature's active modal list,
            // the number 1 or 0; no such creature, the bool false. Nothing lent, no answer.
            "IsModalAbilityActive" => {
                let active = self.lend.with(|lent| {
                    paragon_core::gui::system::gui_fs_command_is_modal_ability_active(&lent.world, args)
                })?;
                Some(
                    match active {
                        Some(active) => ExternalValue::Number(f64::from(u8::from(active))),
                        None => ExternalValue::Bool(false),
                    }
                    .into(),
                )
            }
            // The tactics screen's lists (gui_tactics.rs): `_root.fsc_retval`, and for targets and conditions
            // `fsc_retval2`.
            "ListTacticTargets"
            | "ListTacticBaseConditions"
            | "ListTacticConditions"
            | "ListTacticActions"
            | "ListTacticAbilities"
            | "ListTacticModalAbilities"
            | "ListTacticItems" => {
                // Answered from the world lent to the movie; nothing where none is lent.
                let install = self.current_install();
                let (a, b) = self
                    .lend
                    .with(|lent| {
                        crate::ui::tactics::question(&mut lent.world, &install, &lent.cache, &self.talks, name, args)
                    })
                    .flatten()
                    .unwrap_or_default();
                self.log(format!("{name} {args} -> {a:?} {b:?}"));
                let list = |v: Vec<i32>| {
                    ExternalValue::List(v.into_iter().map(|x| ExternalValue::Number(f64::from(x))).collect())
                };
                Some(Reply(list(a), b.map(list)))
            }
            // "<id>": an object's name (the per-follower targets' and conditions').
            // `GuiFSCommand::GetObjectNameByID` 0x007160B0: the object's name, "" with none.
            "GetObjectNameByID" => {
                let name = paragon_core::ai::tactics::screen::object_name_by_id(&self.tree.lock().object_names, args);
                Some(ExternalValue::String(name).into())
            }
            // `GuiFSCommand::GetValue` 0x0051D3B0: the attribute the argument names (`TokenManager::Find` 0x005C6E80),
            // its text into `fsc_retval`; nothing for a path the tree lacks (the movie keeps its preset). The same
            // reader as `GuiExternal::GetValue`'s.
            "GetValue" => self
                .tree_value(name, args)
                .map(|text| ExternalValue::String(text).into()),
            // `GuiFSCommand::GetNumMembers` 0x0051BE40: the attribute's child count (for a path the tree lacks the exe
            // sets no answer and the movie keeps its preset; here 0).
            "GetNumMembers" => Some(ExternalValue::Number(self.tree.lock().count(args.trim()) as f64).into()),
            // `GuiFSCommand::ListMemberNames` 0x00520340: the names of the attribute's members into `fsc_retval`;
            // nothing for a path whose members the tree does not model (the exe's empty list sets nothing either).
            "ListMemberNames" => {
                let names = self.tree.lock().member_names(args.trim())?;
                let names = names.iter().map(|n| ExternalValue::String((*n).into())).collect();
                Some(ExternalValue::List(names).into())
            }
            // `GuiFSCommand::SetValue` 0x0051BD40 and `SetValueUnicode` 0x0051F6E0: the path up to the first space, the
            // rest the value (with no space both the whole argument), set on the attribute (nothing for a path the tree
            // lacks); SetValueUnicode's value is decoded to 16-bit units (`Tree::set_value_unicode`).
            "SetValue" | "SetValueUnicode" => {
                if !args.starts_with("GUICommunityFeatures.ScreenshotInfo.") {
                    debug!("gui {}: {name} {args}", self.movie);
                }
                let (path, value) = if name == "SetValueUnicode" {
                    paragon_core::gui::system::gui_fs_command_set_value_unicode(args)
                } else {
                    let (path, value) = paragon_core::gui::system::gui_fs_command_set_value(args);
                    (path.to_owned(), value.to_owned())
                };
                // Creature attributes belong to the lent world. Even without a current
                // creature, never cache them under a path shared by every selection.
                if path == "GUI.SelectedChar.Stats.AutoLevelUp" {
                    self.lend
                        .with(|lent| self.tree.lock().set_auto_level(&mut lent.world, &value));
                    return None;
                }
                if let Some(rest) = path
                    .strip_prefix(paragon_core::ai::tactics::screen::TOKEN)
                    .and_then(|tail| tail.strip_prefix('.'))
                {
                    self.lend.with(|lent| {
                        crate::ui::tactics::set_value(&mut self.tree.lock(), &mut lent.world, rest, &value);
                    });
                    return None;
                }
                let message = self.tree.lock().set_attribute(&path, &value);
                if let Some(message) = message {
                    self.messages.lock().unwrap().push(message);
                }
                None
            }
            // The menu's New Game (the engine: GUIScene's LoadModule, then the module's creation): `LoadModule
            // <module>`, handed on with the movie that sent it (`GuiFSCommand::LoadModule` 0x0051B8D0's first
            // argument).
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
                gui_fs_command_quit_game(&mut self.tree.lock());
                None
            }
            // "<event path>": the whole argument, untrimmed, is the event's path, played in 2-D
            // (`GuiFSCommand::PlaySound` 0x0051D300, core's `gui_fs_command_play_sound`, → 0x00522BF0); an empty one
            // plays nothing.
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
                debug!("gui {}: SendMessage {args}", self.movie);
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
                debug!("gui {}: SetCursor {args:?}", self.movie);
                gui_fs_command_set_cursor(&mut self.tree.lock(), &self.movie, args);
                None
            }
            // The load screens' `FinishIntro` and `FinishOutro` (LoadScreen.as): `GuiFSCommand::StopMovie` 0x0051CBF0
            // posts a StopMovieMessage for the movie named, as it is, this movie's own when the name is empty (core's
            // `gui_fs_command_stop_movie`), and the manager's handler (0x00511A50 -> 0x00511940) lets go of the buttons
            // and runs `_root.FinishSceneFromGame`, whose `EndMovie` ends the scene and clears the movie's intervals
            // (SceneManager.as). The post is delivered in the GUI update, after the movies' step: the call waits in
            // `invokes` for the movie's next turn.
            "StopMovie" => {
                let movie = paragon_core::gui::system::gui_fs_command_stop_movie(&self.movie, args);
                self.tree
                    .lock()
                    .invokes
                    .push(Invoke::new(movie, "_root", "FinishSceneFromGame"));
                None
            }
            // "<scene>": `GuiFSCommand::HideGuiScene` 0x0051B840 hands the name to `GUISystem::CloseScreen` 0x00523FF0,
            // which closes the scene it names (`SceneIdByName` 0x00523ED0) and nothing for a name of none: the stack's
            // close, whose movie the host stops and drops. No shipped movie sends it (DAOLib dev/GUI.md).
            "HideGuiScene" => {
                if let Some(screen) = paragon_core::gui::full_screen::Screen::named(args) {
                    self.tree.lock().full_screens.close(screen);
                }
                None
            }
            // "<scale>": the movie's playback speed (`GuiFSCommand::SetTimeScale` 0x0051BEE0, core's
            // `gui_fs_command_set_time_scale`), which its step runs at (`drive`).
            "SetTimeScale" => {
                *self.time_scale.lock().unwrap() = paragon_core::gui::system::gui_fs_command_set_time_scale(args);
                None
            }
            // `GuiFSCommand::AdvanceFrame` 0x0051CCC0 (core's `gui_fs_command_advance_frame`): the movie's first two
            // since its last step (`GuiMovie::Step` 0x0051ADA0 resets the count) are each a step of it by no time. The
            // exe advances the view inside the call; Ruffle's player cannot be stepped from within its own call, so the
            // step waits in `advances`, taken straight after the movie's step, and the ones waiting are the count.
            "AdvanceFrame" => {
                let mut advances = self.advances.lock().unwrap();
                let mut count = advances.len() as i32;
                if let Some(dt) = paragon_core::gui::system::gui_fs_command_advance_frame(&mut count) {
                    advances.push(dt);
                }
                None
            }
            // Nothing the shipped movies need: `Warning` 0x0051B3A0 (the exe's own is empty) and `MoveToFront`
            // (registered by no one).
            "MoveToFront" | "Warning" => None,
            _ => {
                self.log(format!("fscommand {name} {args}"));
                None
            }
        }
    }
}
