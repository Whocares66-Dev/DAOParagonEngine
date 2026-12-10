use crate::game::chanters::show_chanters;
use crate::game::store::visit;
use crate::gui::full_screen::Screen;
use crate::gui::panels::openers;
use crate::gui::panels::openers::ScreenAsk;
use crate::scripting::commands::Functions;
use crate::scripting::commands::machine::helpers::opt_bool;
use crate::scripting::machine::Machine;
use crate::world::objects::placeables;
use crate::world::state::object::ObjectType;

use crate::gui::GameMode;
use crate::scripting::value::Value;

#[expect(
    clippy::unnecessary_wraps,
    reason = "a script command's handler answers a Result, the handler table's slot type, whether or not it can fail"
)]
impl Functions<'_> {
    pub(crate) fn open_inventory(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // OpenInventory(oObject, oPlayer, bCanAddItems) (0x0065FA40, DAOLib dev/PLACEABLES.md, "Containers and the
        // loot panel"; dev/script_commands/inventory.md): nothing unless oObject is an object (GetObjectById
        // 0x005D5BE0), oPlayer a creature (GetCreatureById 0x005D58C0) and oObject has an inventory (its vtable +0x34,
        // 0x00750EC0 = this+0x440 for a creature, a placeable or a store; null for the rest). A placeable (vtable
        // +0x24) gets +0x618 = !bCanAddItems, what the emptied-container check reads (loot.rs). Then
        // `GUI::ShowContainerGUIMessage(oObject, bCanAddItems != 0)` (0x0064DC00) to the GUI system: the inventory
        // (scene 8) as the container's view (0x0060C670), the host's.
        let container = m.pop_object()?;
        let player = m.pop_object()?;
        let can_add = opt_bool(m, args, 3, false)?;
        let opener = self.is_creature(player);
        let kind = self.game.world.get(container).map(|o| o.kind);
        let inventory = matches!(
            kind,
            Some(ObjectType::Creature | ObjectType::Placeable | ObjectType::Store)
        );
        if opener && inventory {
            if kind == Some(ObjectType::Placeable)
                && let Some(h) = self.game.world.placeable_mut(container)
            {
                h.container.cannot_add_items = !can_add;
            }
            self.game.world.interface_mut().open_container = Some(container);
            self.game.world.interface_mut().open_container_can_add = can_add;
            // `ShowContainerGUIMessage` sent to the GUI system (0x0060C670), which shows the inventory as the
            // container's view (0x0060C530).
            openers::ask(self.game.world, crate::gui::panels::openers::ScreenAsk::Container);
            // The panel's opening plays the placeable's sound (`GUIInventory::OnShow` 0x00731280 ->
            // `CCPlaceable::PlayOpenContainerSound` 0x0074C2B0).
            let sound = self
                .game
                .world
                .get(container)
                .filter(|o| o.kind == ObjectType::Placeable)
                .and(self.game.world.model_state(container))
                .and_then(|m| placeables::open_container_sound(self.game.tables, m.appearance));
            self.game.world.interface_mut().open_container_sound = sound;
        }
        self.game.print("gui: inventory".to_owned());
        Ok(())
    }

    pub(crate) fn open_store(&mut self, m: &mut Machine) -> Result<(), String> {
        // OpenStore (0x0065A8B0): a store object alone is sent OpenStoreMessage, whose handler binds it to the data
        // tree's `Store` and sends `SetFullScreenGUIMessage("Store")` (0x007EB9D0: the GUI mode, which pauses);
        // anything else nothing.
        let store = m.pop_object()?;
        if visit::open(self.game.world, store) {
            openers::ask(self.game.world, ScreenAsk::FullScreen(Screen::Store));
            self.game.print("gui: store".into());
        }
        Ok(())
    }

    pub(crate) fn open_item_upgrade_gui(&mut self) -> Result<(), String> {
        // OpenItemUpgradeGUI (0x0065AC40, DAOLib dev/script_commands/stores.md): no arguments, no conditions:
        // `SetFullScreenGUIMessage("ItemUpgrade")` to the GUI system (0x0060B260: the scene by name, 0x25, GUI mode 3,
        // the scene opened).
        openers::ask(self.game.world, ScreenAsk::FullScreen(Screen::ItemUpgrade)); // Messages::Send at 0x0065AC9A
        self.game.print("gui: item upgrade".to_owned());
        Ok(())
    }

    pub(crate) fn show_crafting_gui(&mut self, m: &mut Machine) -> Result<(), String> {
        // ShowCraftingGUI(nCraftingSkillID) (0x00663AB0): a skill of 0 sends nothing (`JZ` at 0x00663B1C); any other is
        // sent as ShowCraftingGUIMessage (0x0060B300: the crafting scene's Skill, the screen opened unless it is up).
        let skill = m.pop_int()?;
        if skill != 0 {
            openers::ask(self.game.world, ScreenAsk::Crafting { skill });
        }
        self.game.print(format!("gui: crafting {skill}"));
        Ok(())
    }

    pub(crate) fn show_chanters_gui(&mut self, m: &mut Machine) -> Result<(), String> {
        // ShowChantersGUI(nBoard): the board is built for the screen (chanters.rs).
        let board = m.pop_int()?;
        show_chanters(&mut self.game, board);
        self.game.print(format!("gui: chanter's board {board}"));
        Ok(())
    }

    pub(crate) fn show_party_picker_gui(&mut self) -> Result<(), String> {
        // ShowPartyPickerGUI (0x006635E0, DAOLib dev/script_commands/inventory.md "Which modes take it", corrected
        // 2026-10-23): ShowPartyPickerMessage always goes to the mode at index 0 (explore), whatever the mode, whose
        // handler (0x007183A0) only asks SetGameMode(12, 0, 0), with no test of the mode: taken at once from explore,
        // combat or GUI, and under a conversation or a cutscene (not interruptible) it waits until they end
        // (`GameModeController::TakeRequest` 0x00640C60: a mode that is neither a base mode, finished nor interruptible
        // takes no request, 0x00640CAE; a conversation's and a cutscene's modes override neither). Filed here (CALL
        // 0x007183B1); the controller's update takes it, and the host's party picker runs its enter.
        self.game.world.set_game_mode(GameMode::PartyPicker, false); // CALL 0x007183B1
        self.game.print("gui: party picker".into());
        Ok(())
    }

    pub(crate) fn set_party_picker_stage(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetPartyPickerStage (0x0065F8F0, DAOLib dev/script_commands/plotman.md): the stage
        // area's name, then the table's, into the module, unchecked (`CCModule::SetSharedCharAreaName` 0x00652370 and
        // `SetSharedChar2DAName` 0x006523D0; the picker reads the table back by `GetPartyPicker` 0x0062EE20). The party
        // picker's GUI and stage are the host's.
        let area = m.pop_string()?;
        let table = m.pop_string()?;
        let ui = self.game.world.interface_mut();
        area.as_ref().clone_into(&mut ui.party_picker_area);
        table.as_ref().clone_into(&mut ui.party_picker_table);
        Ok(())
    }

    // SetPartyPickerGUIStatus 0x00663660: handler (DAOLib dev/script_commands)
    pub(crate) fn set_party_picker_gui_status(&mut self, m: &mut Machine) -> Result<(), String> {
        let ui = self.game.world.interface_mut();
        ui.party_picker = m.pop_int()?;
        Ok(())
    }

    // GetPartyPickerGUIStatus 0x006636B0: handler (DAOLib dev/script_commands)
    pub(crate) fn get_party_picker_gui_status(&self, m: &mut Machine) -> Result<(), String> {
        m.push(Value::Int(self.game.world.interface().party_picker));
        Ok(())
    }
}
