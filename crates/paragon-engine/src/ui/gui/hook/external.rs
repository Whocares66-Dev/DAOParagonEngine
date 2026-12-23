use super::{Hook, external_to_scaleform, gui_external_send_message, scaleform_to_external};
use bevy::prelude::*;
use paragon_gui::player::ExternalValue;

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
                self.tree_value(name, path).map(|text| text.parse().unwrap_or(0.0))
            })
            .map_or(ExternalValue::Null, ExternalValue::Number),
            // `GuiExternal::GetValue` 0x0051EC60 (`GetString` 0x0051EE00 is its jump; core's `gui_external_get_value`):
            // one string argument, its attribute's text; anything else null.
            "GetValue" | "GetString" => paragon_core::gui::system::gui_external_get_value(args.len(), string, |path| {
                self.tree_value(name, path)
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
            // `DAExternalCommands.IsShapeshifted(charId)` (`gp_characterrecord.gfx` `IsLevelUpEnabled`): true when a
            // live creature's active appearance differs from its saved `original_appearance` (polymorphed/shapeshifted).
            "IsShapeshifted" => {
                let [ExternalValue::Number(n)] = args else {
                    return ExternalValue::Undefined;
                };
                let id = paragon_core::gui::system::gui_external_id(*n);
                self.lend
                    .with(|lent| {
                        let creature = lent.world.creature(id)?;
                        let appearance = lent.world.model_state(id).map_or(0, |m| m.appearance);
                        Some(
                            creature
                                .original_appearance
                                .is_some_and(|orig| orig != 0 && orig != appearance),
                        )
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
            // An `AbilityInstance` token path (`GuiExternal::GetAbilityAttributes` 0x00714570):
            // [ID, UseType, Icon, GUIType, PrereqAbilityID, DisplayState/Error], which `bridge.as` writes to
            // `_root.ReturnedAbilityAttributes` and returns `undefined` to ActionScript.
            "GetAbilityAttributes" => {
                debug!("gui: GetAbilityAttributes {path}");
                self.resolve_ability_attributes(path)
                    .unwrap_or(ExternalValue::Undefined)
            }
            // Native BioWare console `_global.Gamepad` callbacks (`EnableGamepadEvents`, `DisableGamepadEvents`,
            // `LockGamepadInput`, `ForwardGamepadInput`).
            "EnableGamepadEvents" => {
                self.gamepad.enable_events(&self.movie);
                ExternalValue::Undefined
            }
            "DisableGamepadEvents" => {
                self.gamepad.disable_events(&self.movie);
                ExternalValue::Undefined
            }
            "LockGamepadInput" => {
                self.gamepad.lock_input();
                ExternalValue::Undefined
            }
            "ForwardGamepadInput" => {
                self.gamepad.request_forward();
                ExternalValue::Undefined
            }
            // Temporary compat for Ferelden On The Couch-patched console `.gfx` files until unpatched movies ship:
            // `ExternalCommands.GPOwns` is neutralized at movie start so tokens flow through native `GetValue` /
            // `AddTokenObserver`, and `DAOGP_Tlk` / `DAOGP_Tags` fall back to standard `GetTlkString` /
            // `ReplaceDesignerTags` when returning `Undefined`.
            "DAOGP_Get" => paragon_core::gui::system::gui_external_get_value(args.len(), string, |path| {
                self.tree_value(name, path)
            })
            .map_or(ExternalValue::Null, ExternalValue::String),
            "DAOGP_RadialIdle" => {
                let idle = match args.first() {
                    Some(ExternalValue::Bool(b)) => *b,
                    Some(ExternalValue::Number(n)) => *n != 0.0,
                    _ => true,
                };
                self.tree.lock().controller.radial_idle = idle;
                ExternalValue::Undefined
            }
            "DAOGP_ChargenBack" => {
                // Restore vanilla's back transition from `RaceGender` to `CharacterGeneration` when pre-chargen
                // Create/Import choices are enabled (so pressing B there returns to the choice screen, and B again
                // exits to the Main Menu via `CharGen.GoBack`).
                self.tree.lock().invokes.push(paragon_core::gui::tree::Invoke {
                    movie: self.movie.clone(),
                    object: "SceneManager".into(),
                    method: "PlayScene".into(),
                    argument: Some("CharacterGeneration".into()),
                });
                ExternalValue::Undefined
            }
            "DAOGP_Tlk" | "DAOGP_Tags" | "DAOGP_Log" | "DAOGP_Unobserve" => ExternalValue::Undefined,
            _ => {
                self.log(format!("external {name} {args:?}"));
                ExternalValue::Undefined
            }
        }
    }

    fn resolve_ability_attributes(&self, path: &str) -> Option<ExternalValue> {
        let parts: Vec<&str> = path.split('.').filter(|s| !s.is_empty()).collect();
        let tree = self.tree.lock();
        let (stats_tail, is_selected) = match parts.as_slice() {
            ["CharGenCreature" | "SelectedChar", "Stats", rest @ ..] | ["GUI", "SelectedChar", "Stats", rest @ ..] => {
                (rest, true)
            }
            ["Party", "Members", idx, "Stats", rest @ ..] => {
                let idx = idx.parse::<usize>().ok()?;
                if idx >= tree.members.len() {
                    return None;
                }
                (rest, idx == tree.selected)
            }
            ["GUIInventory", "PartyBackpackView", idx, "AbilityInstance"] => {
                let idx = idx.parse::<usize>().ok()?;
                let slot = tree.backpack_instances.get(idx)?.as_ref()?;
                return self.slot_ability_attributes(slot);
            }
            ["GPRadial", "Stats", "QuickSlots", n] => {
                let idx = n.parse::<usize>().ok()?;
                let start = paragon_core::gui::controller::RADIAL_SUBWHEEL_START;
                let page_size = paragon_core::gui::controller::RADIAL_SUBWHEEL_PAGE_SIZE;
                let slot = if (start..start + page_size).contains(&idx) {
                    let offset = tree.controller.radial_subpage * page_size + (idx - start);
                    tree.controller.radial_slots.get(offset)?
                } else {
                    tree.slots.get(idx)?
                };
                return self.slot_ability_attributes(slot);
            }
            _ => return None,
        };
        match stats_tail {
            ["QuickSlots", n] if is_selected => {
                let idx = n.parse::<usize>().ok()?;
                let slot = tree.slots.get(idx)?;
                self.slot_ability_attributes(slot)
            }
            [list, n] => {
                let idx = n.parse::<usize>().ok()?;
                let c = tree.chain(list, idx)?;
                Some(ExternalValue::List(vec![
                    ExternalValue::Number(f64::from(c.entry.id)),
                    ExternalValue::Number(f64::from(c.entry.use_type)),
                    ExternalValue::String(c.entry.icon.clone()),
                    ExternalValue::Number(f64::from(c.entry.gui_type)),
                    ExternalValue::Number(f64::from(c.entry.prereq)),
                    ExternalValue::Number(f64::from(c.entry.state)),
                ]))
            }
            _ => None,
        }
    }

    fn slot_ability_attributes(&self, slot: &paragon_core::gui::views::Slot) -> Option<ExternalValue> {
        if slot.ability == 0 {
            return None;
        }
        let install = self.current_install();
        let data = crate::scripting::install_data::InstallData::new(&install, None);
        let use_type = slot
            .columns
            .get("UseType")
            .map(|&v| v as i32)
            .or_else(|| paragon_core::tables::abi_base::use_type(&data, slot.ability))
            .unwrap_or(0);
        let gui_type = slot
            .columns
            .get("GUIType")
            .map(|&v| v as i32)
            .or_else(|| paragon_core::tables::abi_base::gui_type(&data, slot.ability))
            .unwrap_or(0);
        let prereq = slot.columns.get("PrereqAbility").map_or_else(
            || paragon_core::tables::abi_base::prereq_ability(&data, slot.ability),
            |&v| v as i32,
        );
        Some(ExternalValue::List(vec![
            ExternalValue::Number(f64::from(slot.ability)),
            ExternalValue::Number(f64::from(use_type)),
            ExternalValue::String(slot.icon.clone()),
            ExternalValue::Number(f64::from(gui_type)),
            ExternalValue::Number(f64::from(prereq)),
            ExternalValue::Number(f64::from(slot.error)),
        ]))
    }
}
