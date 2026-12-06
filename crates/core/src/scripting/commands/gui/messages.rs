//! The message script commands' handlers (the floaty, portrait and status messages, ShowPopup, the notifications), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::gui::views::Invoke;
use crate::gui::{FloatyRequest, Popup};
use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;
use crate::tables::cla_data;
use crate::world::state::object::ObjectType;
use std::sync::Arc;

impl Functions<'_> {
    pub(crate) fn show_spec_unlocked_notification(&mut self, m: &mut Machine) -> Result<(), String> {
        // ShowSpecUnlockedNotification (0x00663B80 over `ForScript_ShowSpecUnlockedNotification` 0x00628E10): a type 11
        // notification whose text is the Classes (3) row's NameStrRef and whose icon its Icon; a row the table lacks
        // leaves both empty (the getter's failure skips the copy; no table, none).
        let class = m.pop_int()?;
        let data = self.game.tables();
        // No NameStrRef, no text: the read's answer tested at 0x00628EE4.
        let text = cla_data::name_str_ref(data, class)
            .and_then(|r| data.string(r))
            .unwrap_or_default();
        let icon = cla_data::icon(data, class);
        let kind = crate::gui::panels::approval::ALERT_SPEC_UNLOCKED;
        self.game
            .world
            .tell(crate::gui::AlertRequest::UberNotification { kind, text, icon });
        Ok(())
    }

    pub(crate) fn show_area_unlocked_notification(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // ShowAreaUnlockedNotification (0x00663BD0 over `ForScript_ShowAreaUnlockedNotification` 0x00629360): a type 10
        // notification with the area name and the image as given (no lookup). A cell that is no string fails the command
        // (-639, the jumps to 0x00663C30); the image is popped only for more than 1 argument (`Functions::call` puts ""
        // under a shorter call, 0x00663C5A).
        let text = m.pop_string()?.to_string(); // StackPopString, CALL 0x00A2F4C0 at 0x00663C27
        // SHOWAREAUNLOCKEDNOTIFICATION 0x00663BD0 (command 723): the image is popped for more than 1 argument alone
        // (`00663c55 CMP argc,1 / JLE 0x00663c70`), else it stays the empty string (constructed at 0x00663C12).
        let icon = (if args > 1 { m.pop_string()? } else { Arc::from("") }).to_string(); // StackPopString at 0x00663C67
        let kind = crate::gui::panels::approval::ALERT_AREA_UNLOCKED;
        self.game
            .world
            .tell(crate::gui::AlertRequest::UberNotification { kind, text, icon });
        Ok(())
    }

    pub(crate) fn show_floaty_icon(&mut self, m: &mut Machine) -> Result<(), String> {
        // ShowFloatyIcon (oCreature, sIconName), 0x00662DB0: a creature's only (`GetCreatureById`), the icon floaty
        // replaced by the layer (`ShowFloatyIcon` 0x0063FCF0).
        let creature = m.pop_object()?;
        let icon = m.pop_string()?;
        if self
            .game
            .world
            .get(creature)
            .is_some_and(|o| o.kind == ObjectType::Creature)
        {
            self.game.world.interface_mut().floaties.push(FloatyRequest::Icon {
                creature,
                icon: icon.to_string(),
            });
        }
        Ok(())
    }

    // GetStringByStringId 0x00650680: handler (DAOLib dev/script_commands)
    pub(crate) fn get_string_by_string_id(&mut self, m: &mut Machine) -> Result<(), String> {
        let id = m.pop_int()?;
        let s = self.game.tables().string(id).unwrap_or_default();
        m.push(Value::String(Arc::from(s)));
        Ok(())
    }

    pub(crate) fn display_floaty_message(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // DisplayFloatyMessage (oCreature, sMessage, nStyle, nColour, nDuration), 0x00662180: popped in that
        // order, the duration only with five arguments (0.0 else, 0x006621C8: `Functions::call` puts it under a shorter
        // call; the compiler always pushes five). A failed pop fails the command (-639, 0x006621FF). The object resolved
        // (0x00662281), the 50 m range (0x007C4AE0) and the object's handler are `FloatyLayer::requests_taken`'s
        // (`FloatyRequest`).
        let object = m.pop_object()?;
        let text = m.pop_string()?;
        let style = m.pop_int()?;
        let colour = m.pop_int()? as u32;
        // DisplayFloatyMessage 744 (`ScriptCommand::DISPLAYFLOATYMESSAGE` 0x00662180): the duration is popped for more
        // than 4 arguments alone (`00662258 CMP argc,4 / JLE`), else it stays 0.0 (`FLDZ` 0x006621C0, stored at 0x006621C8).
        let duration = if args > 4 { m.pop_float()? } else { 0.0 };
        self.game.print(format!("floaty: {text}"));
        let ui = self.game.world.interface_mut();
        ui.floaties.push(FloatyRequest::Message {
            object,
            text: text.to_string(),
            style,
            colour,
            duration,
        });
        Ok(())
    }

    // DisplayPortraitMessage 0x00661F40: handler (DAOLib dev/script_commands)
    pub(crate) fn display_portrait_message(&mut self, m: &mut Machine) -> Result<(), String> {
        // DisplayPortraitMessage (oPlayerCreature, sMessage, nColour), 0x00661F40: the message "<object id> <colour>
        // <text>" (the id and the colour in decimal) sent as an InvokeCallbackMessage for the movie "Portraits" and
        // `SharedLibrary.Portrait.DisplayPortraitMessage` (0x00662050) to the GUI system (`[ClientExoApp+0x158]`), whose
        // handler runs it with the rest of the line as its one string argument (the GUI system's InvokeCallback handler; the host reads
        // the `Invoke` told).
        let object = m.pop_object()?;
        let text = m.pop_string()?;
        let colour = m.pop_int()?; // StackPopInteger, called at 0x00662008
        self.game.print(format!("portrait: {text}"));
        self.game.world.tell(Invoke {
            argument: Some(format!("{object} {colour} {text}")),
            ..Invoke::new("portraits", "SharedLibrary.Portrait", "DisplayPortraitMessage")
        });
        Ok(())
    }

    pub(crate) fn display_status_message(&mut self, m: &mut Machine) -> Result<(), String> {
        // DisplayStatusMessage (sMessage, nColour), 0x006623E0: the floaty layer's status line (0x0063C260).
        let text = m.pop_string()?;
        let colour = m.pop_int()? as u32;
        self.game.print(format!("status: {text}"));
        let ui = self.game.world.interface_mut();
        ui.display_status_message(&text, colour); // slot 0x5C of the GUI system, called at 0x00662482
        Ok(())
    }

    pub(crate) fn show_popup(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // ShowPopup(nMessageStrRef, nPopupType, oOwner, bShowInputField, nDefaultInputStrRef) (0x00663810,
        // DAOLib dev/script_commands/inventory.md): type 0 shows nothing; any other is asked of the GUI system
        // (`ShowPopup` 0x00606BD0 at 0x00663A5F, `Interface::show_popup`), which takes it only where nothing waits or
        // is up and its first button's label, the row's Button1 (0x00663946; a row the table lacks leaves the out value
        // its zero, 0x0066394E), resolves; the host's popup layer shows it and answers with EVENT_TYPE_POPUP_RESULT on
        // the module (`Popup`). The box's buttons are `panels::popup::show_popup_buttons`, built as the host shows it.
        // A cell of another kind fails the command (-639, the jumps to 0x0066385F); the flag is any non-zero (`SETNZ`
        // at 0x00663921).
        // Left: the flag and the default popped only for 4 and 5 arguments (0x0066389A, 0x006638B7: the
        // compiler pushes all five); the popups table (207, `FindTable` at 0x006638EC) null at 0x006638F5,
        // which no install lacks; and the GUI system's null test (0x00663A56): it is there while a script runs.
        let message = m.pop_int()?;
        let kind = m.pop_int()?;
        let owner = m.pop_object()?;
        let input = (if args > 3 { m.pop_int()? } else { 0 }) != 0;
        let default_input = if args > 4 { m.pop_int()? } else { 0 };
        let text = self
            .game
            .tables()
            .string(message)
            .unwrap_or_else(|| message.to_string());
        self.game.print(format!("popup: {text}"));
        if kind != 0 {
            let tables = self.game.tables();
            let button1 = crate::gui::panels::popup::BUTTON_COLUMNS[0];
            let label = tables.m2da_int(crate::gui::panels::popup::POPUPS_TABLE, button1, kind, "");
            let popup = Popup {
                message,
                kind,
                owner,
                input,
                default_input,
                notice: None,
                argument: None,
            };
            let string = |id: u32| tables.string(id as i32);
            self.game
                .world
                .interface_mut()
                .show_popup(popup, label.unwrap_or(0), string);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {

    use crate::scripting::value::Value;
    use crate::scripting::value::Value::Int as I;

    /// A Classes table (3) and talk table for ShowSpecUnlockedNotification: row 5 has NameStrRef 42 ("Templar") and
    /// Icon "ico_spec"; row 6 an Icon and no NameStrRef; row 7 a NameStrRef (43) the talk table lacks and no Icon.
    struct Classes;

    impl crate::world::game::Data for Classes {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column, row) {
                (crate::tables::cla_data::ID, "NameStrRef", 5) => Some(42),
                (crate::tables::cla_data::ID, "NameStrRef", 7) => Some(43),
                _ => None,
            }
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            (table == crate::tables::cla_data::ID && column == "Icon" && matches!(row, 5 | 6))
                .then(|| "ico_spec".to_owned())
        }
        fn string(&self, id: i32) -> Option<String> {
            (id == 42).then(|| "Templar".to_owned())
        }
    }

    /// ShowSpecUnlockedNotification run once per class, over `Classes`: the alert requests it leaves.
    fn show_spec_unlocked(classes: &[i32]) -> Vec<crate::gui::AlertRequest> {
        use crate::scripting::commands::names::SHOW_SPEC_UNLOCKED_NOTIFICATION;
        use crate::{
            scripting::machine::{Machine, Op, Script},
            world::World,
        };
        use std::sync::Arc;
        let mut w = World::default();
        let mut ops = Vec::new();
        for &class in classes {
            ops.push(Op::Const(I(class)));
            ops.push(Op::Action {
                command: SHOW_SPEC_UNLOCKED_NOTIFICATION,
                args: 1,
            });
        }
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let mut functions = crate::scripting::delivery::functions(&mut w);
        functions.game.tables = Some(&Classes);
        machine.run(&script, &mut functions).unwrap();
        w.told::<crate::gui::AlertRequest>()
    }

    fn spec_alert(text: &str, icon: &str) -> crate::gui::AlertRequest {
        crate::gui::AlertRequest::UberNotification {
            kind: crate::gui::panels::approval::ALERT_SPEC_UNLOCKED,
            text: text.to_owned(),
            icon: icon.to_owned(),
        }
    }

    /// Each call raises exactly one alert of type 11 (`PUSH 0xb` at 0x00628E74), in call order, with no mode test.
    #[test]
    fn show_spec_unlocked_notification_0x00628e10_raises_one_type_11_alert_per_call() {
        let got = show_spec_unlocked(&[5, 5]);
        assert_eq!(
            got,
            [spec_alert("Templar", "ico_spec"), spec_alert("Templar", "ico_spec")]
        );
    }

    /// The text is the talk table's text of the Classes row's NameStrRef (getter +0x28 at 0x00628EE2, LocString 0x00628EF1).
    #[test]
    fn show_spec_unlocked_notification_0x00628e10_text_is_the_rows_name_strref_text() {
        let got = show_spec_unlocked(&[5]);
        let crate::gui::AlertRequest::UberNotification { text, .. } = &got[0] else {
            panic!("{got:?}")
        };
        assert_eq!(text, "Templar");
    }

    /// The icon is the same row's Icon string (getter +0x20 at 0x00628F3B).
    #[test]
    fn show_spec_unlocked_notification_0x00628e10_icon_is_the_rows_icon() {
        let got = show_spec_unlocked(&[5]);
        let crate::gui::AlertRequest::UberNotification { icon, .. } = &got[0] else {
            panic!("{got:?}")
        };
        assert_eq!(icon, "ico_spec");
    }

    /// ShowAreaUnlockedNotification run once in a world of the mode, its two strings pushed as a script does (the image
    /// first, the name on top): the alert requests it leaves.
    fn show_area_unlocked(mode: crate::gui::GameMode, name: &str, image: &str) -> Vec<crate::gui::AlertRequest> {
        use crate::scripting::commands::names::SHOW_AREA_UNLOCKED_NOTIFICATION;
        use crate::{
            scripting::machine::{Machine, Op, Script},
            world::World,
        };
        use std::sync::Arc;
        let mut w = World::default();
        w.game_mode_controller_mut().set_mode_for_test(mode);
        let ops = vec![
            Op::Const(Value::String(image.into())),
            Op::Const(Value::String(name.into())),
            Op::Action {
                command: SHOW_AREA_UNLOCKED_NOTIFICATION,
                args: 2,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let mut functions = crate::scripting::delivery::functions(&mut w);
        machine.run(&script, &mut functions).unwrap();
        w.told::<crate::gui::AlertRequest>()
    }

    /// `SHOWAREAUNLOCKEDNOTIFICATION` 0x00663BD0 pops the area name first and the image second, and
    /// `ForScript_ShowAreaUnlockedNotification` 0x00629360 makes the first CustomText (0x006293C8) and the second
    /// CustomIcon (0x006293DE), both as given, with no lookup.
    #[test]
    fn show_area_unlocked_notification_0x00629360_name_is_the_text_and_image_the_icon() {
        let got = show_area_unlocked(crate::gui::GameMode::Explore, "Orzammar", "img");
        assert_eq!(
            got,
            [crate::gui::AlertRequest::UberNotification {
                kind: crate::gui::panels::approval::ALERT_AREA_UNLOCKED,
                text: "Orzammar".to_owned(),
                icon: "img".to_owned(),
            }]
        );
    }

    /// 0x00629360 tests no mode: the alert is raised in the loading mode too.
    #[test]
    fn show_area_unlocked_notification_0x00629360_has_no_mode_test() {
        let got = show_area_unlocked(crate::gui::GameMode::Loading, "", "");
        assert_eq!(
            got,
            [crate::gui::AlertRequest::UberNotification {
                kind: crate::gui::panels::approval::ALERT_AREA_UNLOCKED,
                text: String::new(),
                icon: String::new(),
            }]
        );
    }

    /// A row the table lacks: both getters fail (`JZ` at 0x00628EE6), both strings stay empty and the alert is still raised.
    #[test]
    fn show_spec_unlocked_notification_0x00628e10_row_missing_leaves_both_empty() {
        assert_eq!(show_spec_unlocked(&[99]), [spec_alert("", "")]);
    }

    /// A NameStrRef the talk table lacks gives an empty text (GetText 0x004D1EB0, 0x004D1E49); the alert is still raised.
    #[test]
    fn show_spec_unlocked_notification_0x00628e10_strref_not_found_gives_empty_text() {
        assert_eq!(show_spec_unlocked(&[7]), [spec_alert("", "")]);
    }

    /// The icon read (0x00628F22) follows the text read whether or not that succeeded: an Icon with no NameStrRef is kept.
    #[test]
    fn show_spec_unlocked_notification_0x00628e10_icon_read_without_a_name() {
        assert_eq!(show_spec_unlocked(&[6]), [spec_alert("", "ico_spec")]);
    }
}
