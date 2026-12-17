use super::{Hook, external_to_scaleform, gui_external_send_message, scaleform_to_external};
use bevy::prelude::*;
use paragon_gui::player::ExternalValue;
use std::borrow::Cow;

impl Hook {
    pub(super) fn handle_external(&self, name: &str, args: &[ExternalValue]) -> ExternalValue {
        if let Some(scaleform) = &self.scaleform {
            let mod_args: Vec<_> = args.iter().map(external_to_scaleform).collect();
            if let Some(reply) = scaleform.handle_external(&self.movie, name, &mod_args) {
                return scaleform_to_external(reply);
            }
        }
        let string = match args.first() {
            Some(ExternalValue::String(p)) => Some(p.as_str()),
            _ => None,
        };
        let path = string.unwrap_or_default();
        match name {
            // The typed route (`ExternalCommands.SendMessageValues`, [`gui_external_send_message`]): the message the
            // values make is sent as the fscommand's is, answered as it is sent. No shipped movie calls it.
            "SendMessage" => gui_external_send_message(args, |message| {
                info!("gui {}: SendMessage (values) {message}", self.movie);
                self.send_message(message);
            }),
            // `GuiExternal::GetNumber` 0x0051CFD0 (core's `gui_external_get_number`): one string argument, its
            // attribute's number; anything else null.
            "GetNumber" => paragon_core::gui::system::gui_external_get_number(args.len(), string, |path| {
                self.tree_value(name, path, |text| text.parse().unwrap_or(0.0))
            })
            .map_or(ExternalValue::Null, ExternalValue::Number),
            // `GuiExternal::GetValue` 0x0051EC60 (`GetString` 0x0051EE00 is its jump; core's `gui_external_get_value`):
            // one string argument, its attribute's text; anything else null.
            "GetValue" | "GetString" => paragon_core::gui::system::gui_external_get_value(args.len(), string, |path| {
                self.tree_value(name, path, |text| match text {
                    Cow::Borrowed(text) => text.to_owned(),
                    Cow::Owned(text) => text,
                })
            })
            .map_or(ExternalValue::Null, ExternalValue::String),
            // `GuiExternal::ReplaceDesignerTags` 0x0051F2F0 (core's `gui_external_replace_designer_tags`): the first
            // argument's string through ReplaceDesignerTags (0x0051F110,
            // [`paragon_core::gui::tree::Tree::replace_designer_tags`]), always answered as a string.
            "ReplaceDesignerTags" => {
                let text = paragon_core::gui::system::gui_external_replace_designer_tags(string, |text| {
                    self.tree
                        .lock()
                        .replace_designer_tags(text, &self.tags, |id| self.talks.string(id))
                });
                self.log(format!("external ReplaceDesignerTags {args:?} -> {text:?}"));
                ExternalValue::String(text)
            }
            // The characters the front movie's text field refuses (the popups' name entry):
            // `GuiExternal::FilterKeyboardInput` 0x0051C760: with exactly one argument (0x0051C78F), its string to
            // `ScaleformManager::SetKeyboardFilter` 0x005110F0, which pushes the text field's input group for a filter
            // and pops it for none; any other count changes nothing.
            "FilterKeyboardInput" => {
                if let Some((filter, command)) = paragon_core::input::contexts::filter_keyboard_input(args.len(), path)
                {
                    self.contexts.send(command);
                    self.tree.lock().illegal = filter;
                }
                ExternalValue::Undefined
            }
            // `GuiExternal::CanLevelUpFromCharacterSheet` 0x00713FE0: with exactly one argument (0x00714003), its
            // creature (core's `gui_external_id`, `GetCreatureById`, any creature of the world) answers whether it can
            // level up (`CCCreature::CanLevelUp` 0x006ACBC0, core's `can_level_up`), a bool; any other count, or no
            // such creature (0x00714045), sets no value.
            "CanLevelUpFromCharacterSheet" => {
                let [ExternalValue::Number(n)] = args else {
                    return ExternalValue::Undefined;
                };
                let id = paragon_core::gui::system::gui_external_id(*n);
                let install = self.current_install();
                let data = crate::scripting::install_data::InstallData::new(&install, Some(&self.talks));
                self.lend
                    .with(|lent| {
                        lent.world
                            .creature(id)
                            .is_some()
                            .then(|| paragon_core::world::properties::can_level_up(&lent.world, &data, id))
                    })
                    .flatten()
                    .map_or(ExternalValue::Undefined, ExternalValue::Bool)
            }
            // (GuiExternal::GetGender 0x007140C0): the creature's byte (`CCCreature::GetGender` 0x006A3650, core's
            // `appearance::gender`) of any creature of the world, 0 for no creature; any argument count but none
            // (`JC` at 0x007140E8). The id is core's `gui_external_id`, truncated.
            "GetGender" => {
                let id = match args.first() {
                    Some(ExternalValue::Number(n)) => paragon_core::gui::system::gui_external_id(*n),
                    _ => return ExternalValue::Undefined,
                };
                let gender = self
                    .lend
                    .with(|lent| paragon_core::world::creature::appearance::gender(lent.world.creature(id)))
                    .unwrap_or(paragon_core::world::creature::appearance::GENDER_CONSTRUCTED);
                ExternalValue::Number(f64::from(gender))
            }
            // (GuiExternal::IgnoreItemRequirements 0x00713F00): one numeric argument (0x00713F23) and an item of the
            // world (0x00713F65), else no answer; the id is core's `gui_external_id`, truncated. The answer is core's
            // `ignores_requirements` (`CCItem::IgnoresRequirements` 0x00755E50).
            "IgnoreItemRequirements" => {
                let [ExternalValue::Number(id)] = args else {
                    return ExternalValue::Undefined;
                };
                let install = self.current_install();
                let data = crate::scripting::install_data::InstallData::new(&install, None);
                let id = paragon_core::gui::system::gui_external_id(*id);
                self.lend
                    .with(|lent| {
                        let item = lent.world.item(id)?;
                        Some(paragon_core::game::items::can_use::ignores_requirements(
                            &data,
                            &item.props.properties,
                        ))
                    })
                    .flatten()
                    .map_or(ExternalValue::Undefined, ExternalValue::Bool)
            }
            // "<ability>": whether `GuiAbilityRecords::Find` (0x0062C730, core's `gui_ability_record_exists`) holds the
            // ability, the number 1 or 0 (`GuiExternal::AbilityExists` 0x0051D130, core's
            // `gui_external_ability_exists`; the crafting screen hides its runes' tab without Awakening's RUNECRAFTING,
            // 410000). No argument, 0.
            "AbilityExists" => {
                let first = args.first().map(|a| match a {
                    ExternalValue::Number(n) => *n,
                    _ => f64::NAN,
                });
                let install = self.current_install();
                let data = crate::scripting::install_data::InstallData::new(&install, None);
                ExternalValue::Number(paragon_core::gui::system::gui_external_ability_exists(first, |id| {
                    paragon_core::game::combat::gui_ability_record_exists(&data, id) // 0x0051D186
                }))
            }
            // The module's name (GuiExternal::GetCurrentModuleName 0x0051EE10, core's
            // `gui_external_get_current_module_name`, read into the tree): module +0x230 as a string, null with no
            // module. Character creation's first page shows its backgrounds box only in the campaign's module
            // (CharGen.as MakeNewCharacter: `== "single player"`, DAConstants.DAO_MODULE_NAME).
            "GetCurrentModuleName" => {
                let tree = self.tree.lock();
                tree.module_name
                    .clone()
                    .map_or(ExternalValue::Null, ExternalValue::String)
            }
            // `GuiExternal::GetMainModuleName` 0x0051EF50 (`newgame.gfx`'s `GameLabel0_mc_init` / `GameLabel1_mc_init`):
            // 0 => base game title (TLK 0x63788, "Dragon Age: Origins"),
            // 1 => Awakening's localized title when `DAO_PRC_EP_1` is enabled,
            // anything else => "".
            "GetMainModuleName" => {
                const ORIGINS_TITLE_STRREF: u32 = 0x63788;
                let text = match args.first() {
                    Some(ExternalValue::Number(n)) if *n == 0.0 => {
                        self.talks.string(ORIGINS_TITLE_STRREF).unwrap_or_default()
                    }
                    Some(ExternalValue::Number(n)) if *n == 1.0 => self
                        .tree
                        .lock()
                        .content
                        .installed
                        .iter()
                        .find(|e| {
                            e.uid
                                .eq_ignore_ascii_case(paragon_core::gui::panels::messages::CAMPAIGN_ADD_IN)
                                && e.status
                        })
                        .map_or_default(|e| e.name.clone()),
                    _ => String::new(),
                };
                ExternalValue::String(text)
            }
            // The level-up's ability of a list member (a token path; `GuiExternal::GetAbilityAttributes` 0x00714570):
            // [ID, UseType, Icon, GUIType, PrereqAbilityID, DisplayState], which the bridge puts in
            // `_root.ReturnedAbilityAttributes` as the engine does.
            "GetAbilityAttributes" => {
                debug!("gui: GetAbilityAttributes {path}");
                let mut parts = path.split('.');
                match parts.next() {
                    Some("CharGenCreature") => {}
                    Some("GUI") if parts.next() == Some("SelectedChar") => {}
                    _ => return ExternalValue::Undefined,
                }
                let (Some("Stats"), Some(list), Some(n), None) =
                    (parts.next(), parts.next(), parts.next(), parts.next())
                else {
                    return ExternalValue::Undefined;
                };
                self.tree
                    .lock()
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
                    })
            }
            _ => {
                self.log(format!("external {name} {args:?}"));
                ExternalValue::Undefined
            }
        }
    }
}
