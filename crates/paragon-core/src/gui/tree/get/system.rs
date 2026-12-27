//! The GUI system's own attributes and the miscellaneous roots with no panel.

use super::with_tail;
use crate::gui::tree::{NO_BOOK_PAGE, Tree, version_string};

/// The members of the `Scaleform` token object, in the order `ScaleformManager::ScaleformManager` (0x00517790) names
/// them (`AddNamedMember` of `EnableDebugMovie` +0x190, then `Platform` +0x1A0): all it has.
const SCALEFORM_MEMBERS: [&str; 2] = ["EnableDebugMovie", "Platform"];

impl Tree {
    /// The names of the members of the object at `path` (`MemberIterator` over `TokenManager::Find` 0x005C6E80's
    /// attribute), where the tree models that object's members: the `Scaleform` object's. None for any other path;
    /// the tree models its other roots' attributes one path at a time, and their lists by count ([`Tree::count`]).
    pub fn member_names(&self, path: &str) -> Option<&'static [&'static str]> {
        (path == "Scaleform").then_some(&SCALEFORM_MEMBERS[..])
    }

    /// The loading screen's text given to the console's movie, which has no observer of `GUILoading.LoadingText` and
    /// asks for it instead (`LoadScreen.as`); none where there is no text.
    pub fn display_loading_text(&self) -> Option<crate::gui::views::Invoke> {
        (!self.loading_text.is_empty()).then(|| crate::gui::views::Invoke {
            argument: Some(self.loading_text.clone()),
            ..crate::gui::views::Invoke::new("load_town", "LoadScreen", "DisplayNewLoadingText")
        })
    }

    pub(super) fn system_path(&self, root: &str, tail: Option<&str>) -> Option<String> {
        match root {
            "GUICharacterRecord" if tail == Some("GameCompletionPercentage") => Some(self.completion.to_string()),
            "GUIDeath" if tail == Some("DeathHint") => Some(self.death_hint.clone()),
            "GUILoading" if tail == Some("LoadingText") => Some(if self.loading_text.is_empty() {
                " ".into()
            } else {
                self.loading_text.clone()
            }),
            // The item split's stack (`GUIPopupLayer.ItemStack` is the item's id, which the store's
            // Popups.ShowItemSplitDialog writes): its cost, trade state and icon, for the sale's value.
            "GUIPopupLayer" => {
                let tail = tail?;
                if let Some(field) = tail.strip_prefix("ItemStack.") {
                    let id = self.written.get("GUIPopupLayer.ItemStack")?.parse().ok()?;
                    let item = self.item(id)?;
                    return with_tail(Some(field), |parts| item.field(parts));
                }
                if let Some(field) = tail.strip_prefix("ExamineItem.") {
                    let id = self
                        .written
                        .get("GUIPopupLayer.ExamineItem")
                        .or_else(|| {
                            (!self.controller.examine.item_id.is_empty()).then_some(&self.controller.examine.item_id)
                        })?
                        .parse()
                        .ok()?;
                    let item = self.item(id)?;
                    return with_tail(Some(field), |parts| item.field(parts));
                }
                if let Some(value) = crate::gui::controller::examine_popup_path(self, tail) {
                    return Some(value);
                }
                // Not yet written: as ResetPopup (0x00708C70) leaves it (popup.rs).
                crate::gui::panels::popup::unset(tail)
            }
            // Not yet written: as the scene's constructor (0x00720460) makes them (examine.rs).
            "GUIItemExamine" => crate::gui::system::gui_item_examine(tail?),
            "GUIBookback" => match tail {
                Some("ShowBlack") => Some(u8::from(self.bookback.show_black).to_string()),
                Some("ShowContents") => Some(u8::from(self.bookback.show_contents).to_string()),
                _ => None,
            },
            "GameModeController" => match tail {
                Some("CurrentGameMode") => Some((self.game_mode as i32).to_string()),
                _ => None,
            },
            "GameMode" => match tail {
                // `GameModeGUI` alone registers `CloseSceneCompletely` (`GameModeGUI::Enter` 0x007187D0); in
                // `GameModePregame` and `GameModeDead`, `TokenManager::Find("GameMode.CloseSceneCompletely")` returns
                // null, which `gp_saveload.gfx` tests to skip the "lose unsaved progress" confirmation outside in-game
                // `GameModeGUI`. Preserve `"1"` across `GameModeGUI::Leave` when `gui_finished` is set for deferred
                // in-game `FinishSceneFromGame` delivery.
                Some("CloseSceneCompletely") => (self.game_mode == crate::gui::GameMode::Gui
                    || (self.gui_finished
                        && !matches!(
                            self.game_mode,
                            crate::gui::GameMode::Pregame | crate::gui::GameMode::Dead
                        )))
                .then(|| u8::from(self.gui_finished).to_string()),
                Some("ShowStartMenuContents") => Some(u8::from(self.show_start_menu_contents).to_string()),
                _ => None,
            },
            // The titles of the credits' entries (`GameModePregame`'s CreditEntryNames, the list of string attributes
            // at +0x9C registered at 0x0064D6ED), which the start menu's module list shows.
            "GameModePregame" => {
                let n = tail?.strip_prefix("CreditEntryNames.")?.parse::<usize>().ok()?;
                self.credit_entries.get(n).map(|e| e.title.clone())
            }
            "GUICredits" => match tail {
                Some("CreditsText") => self.credits_text.as_ref().map(|c| c.0.clone()),
                Some("CreditsNewlines") => self.credits_text.as_ref().map(|c| c.1.to_string()),
                _ => None,
            },
            "Client" => match tail {
                Some("VersionString") => Some(version_string()),
                Some("Paused") => Some(u8::from(self.paused).to_string()),
                Some("UserPaused") => Some(u8::from(self.user_paused).to_string()),
                Some(rest) if rest.starts_with("ModuleInfoList.") => {
                    let tail = rest.strip_prefix("ModuleInfoList.")?;
                    let (idx, field) = tail.split_once('.')?;
                    let info = self.module_infos.get(idx.parse::<usize>().ok()?)?;
                    match field {
                        "Name" => Some(info.name.clone()),
                        "DisplayName" => Some(info.display_name.clone()),
                        "Description" => Some(info.description.clone()),
                        _ => None,
                    }
                }
                _ => None,
            },
            // The content manager's attributes (`ContentManager::ContentManager` 0x004AE9B0, panels/content.rs). It
            // names no `DlcEnabled`, nor does anything else in the exe (no such string in it): `GuiExternal::GetValue`
            // (0x0051EC60) finds nothing and answers null, which the journal's NavIco6_init (Journal.as) tests `!=
            // false`, so it shows its fifth tab, the available content, whatever the install holds (a string "0" equals
            // false in ActionScript and hid it, #569).
            "ContentManager" => with_tail(tail, |rest| self.content.get(rest)),
            "EmbeddedContentManager" => with_tail(tail, |rest| self.content.get_embedded(rest)),
            // The manager's `Scaleform` token object holds two attributes, `EnableDebugMovie` (+0x190) and `Platform`
            // (+0x1A0, L"PC" stored at 0x00517BB3; DAOLib dev/GUI.md): no `IsMac`, so `GuiExternal::GetValue`
            // (0x0051EC60) finds nothing for `Scaleform.IsMac` and answers null, false to the movies (a string "0" is
            // true in a SWF 7 or later movie, and hid the options' Full Screen box, #497).
            "Scaleform" => match tail {
                Some("Platform") => Some(self.controller.platform_name().into()),
                // Made set (`enableDebugMovie(true)` in the constructor 0x00517790).
                Some("EnableDebugMovie") => Some("1".into()),
                Some("Gamepad_ThumbLX") => Some(self.controller.analog.thumb_lx.to_string()),
                Some("Gamepad_ThumbLY") => Some(self.controller.analog.thumb_ly.to_string()),
                Some("Gamepad_ThumbRX") => Some(self.controller.analog.thumb_rx.to_string()),
                Some("Gamepad_ThumbRY") => Some(self.controller.analog.thumb_ry.to_string()),
                Some("Gamepad_LeftTrigger") => Some(self.controller.analog.left_trigger.to_string()),
                Some("Gamepad_RightTrigger") => Some(self.controller.analog.right_trigger.to_string()),
                _ => None,
            },
            "DebugOptions" => Some("0".into()),
            _ => None,
        }
    }

    /// A path below `GUI`, the GUI system's own attributes (`DragonAgeGUISystem`'s constructor 0x00613B40 files eleven,
    /// `GUISystem`'s 0x00524240 six), the screens' creature among them.
    pub(super) fn gui_path(&self, rest: &[&str]) -> Option<String> {
        match rest {
            ["SelectedChar", tail @ ..] => self.selected_member(tail),
            // [`NO_BOOK_PAGE`], the value a book screen also writes back as it finishes (characterrecord.gfx's
            // FinishScene). 0 is the character record's scene (`GUI_CHARACTER_RECORD`): navbar.gfx's NavButton selects
            // the button whose scene is the page, so 0 lit its first button.
            ["SelectedBookPage"] => Some(NO_BOOK_PAGE.to_string()),
            // Open: the constructor (0x00613B40) builds `MinimapOpen` (+0x148) from a byte set to 1 (0x00613BCD).
            ["MinimapOpen"] => Some("1".into()),
            // The tooltip's text, a string the GUI keeps that the movies write: blank until one does (the GUI system's
            // constructor makes the attribute at +0x16C from an empty string, 0x00613C04 to 0x00613C13; the blank
            // reaches the movie as the empty string, player.rs, #162).
            ["TooltipText"] => Some(String::new()),
            // `GUI::GUISystem::GUISystem` 0x00524240 files six of its attributes in the same GUI node by name (slots
            // 0xC and 0x14 of the node at +0x1C, 0x0052442E to 0x0052461D), each as it makes it: the two debug switches
            // clear (+0x124 at 0x005243A2, +0xE0 at 0x00524358), the test string "Default" (+0x84, the wide string at
            // 0x00AE75C0, 0x005242CB), the two test numbers 0 (+0xAC at 0x00524316, +0xBC at 0x0052432A) and the test
            // switch clear (+0xCC at 0x0052433E). A movie's write to one is answered by what it wrote.
            ["DebugDirtyTokenObservers" | "DebugMoviesUnderMouse" | "TestBool"] => Some("0".into()),
            ["TestString"] => Some("Default".into()),
            ["TestInt" | "TestInt2"] => Some("0".into()),
            ["Dragging"] => Some(u8::from(self.drag.active).to_string()),
            // `GuiHighlights.<n>`: the `HighlightInfo` (ctor 0x0060E840) of slot n, its `Highlight` (bool, +0x58) and
            // `HighlightArg` (int, +0x68) as `SetGuiHighlight` (0x0060EA60) wrote them; a slot cleared by
            // `SetAllGuiHighlights` (0x0060EAE0) or never set reads false and 0. No member past the array's count.
            ["GuiHighlights", n, field] => {
                let slot = self.gui_highlights.get(n.parse::<usize>().ok()?)?;
                match *field {
                    "Highlight" => Some(u8::from(slot.is_some()).to_string()),
                    "HighlightArg" => Some(slot.unwrap_or(0).to_string()),
                    _ => None,
                }
            }
            // `DragData::DragData` (0x0060DD80): the fields as the constructor leaves them.
            ["DragData", field] => crate::gui::views::drag_data_default(field).map(Into::into),
            // The book the screens are read in, drawn behind and over them while one is up.
            ["ShowBookBack"] => Some(u8::from(self.book_up()).to_string()),
            // Clear, until a movie writes them: the constructor (0x00613B40) builds `ShowRawFormattingTags` (+0x238)
            // from a byte of 0 (0x00613D16, attribute at 0x00613D1A) and `QuickbarXMax` (+0x258) from an int of 0
            // (0x00613D3E, attribute at 0x00613D42).
            ["ShowRawFormattingTags" | "QuickbarXMax"] => Some("0".into()),
            ["PS3EnterAssignedToX"] => Some("1".into()),
            // The console's player profile: its menus offer New Game, Load and the options' fourth tab only to a player
            // signed in to one (mainmenu.gfx, saveload.gfx, optionsmenu.gfx). Here whoever plays is.
            ["SignedIn"] => Some(u8::from(self.controller.console_ui_active()).to_string()),
            ["KeyboardCanceled"] => Some("0".into()),
            ["RadialPage"] => Some(self.controller.radial_page.to_string()),
            ["PrevRadialPage"] => Some(u8::from(self.controller.has_prev_radial_page()).to_string()),
            ["NextRadialPage"] => Some(u8::from(self.controller.has_next_radial_page()).to_string()),
            ["AbilityScene"] => Some(self.controller.ability_scene.to_string()),
            ["HasAbilities"] => Some(u8::from(self.controller.has_abilities).to_string()),
            ["HasPotions"] => Some(u8::from(self.controller.has_potions).to_string()),
            ["HasModalAbilities"] => Some(u8::from(self.controller.has_modal_abilities).to_string()),
            ["HasPoisons"] => Some(u8::from(self.controller.has_poisons).to_string()),
            ["HasLitany"] => Some(u8::from(self.controller.has_litany).to_string()),
            _ => None,
        }
    }

    /// A path below `Objects.<id>`: an object by its id, as the tactics screen and map/minimap tooltips read one.
    pub(super) fn objects_path(&self, rest: &[&str]) -> Option<String> {
        let [id, tail @ ..] = rest else {
            return None;
        };
        let id: u32 = id.parse().ok()?;
        if let Some(item) = self.object_items.iter().find(|i| i.id == id) {
            return item.field(tail);
        }
        let mapped = self.mapview.creatures.get(&id);
        let creature = self.creature(id);
        if mapped.is_none() && creature.is_none() {
            return None;
        }
        let in_party = || self.members.iter().any(|m| m.id == id) || self.summons.iter().flatten().any(|m| m.id == id);
        match tail {
            ["IsInParty"] => Some(u8::from(mapped.map_or_else(in_party, |c| c.in_party)).to_string()),
            ["Name"] => Some(
                mapped
                    .map(|c| c.name.clone())
                    .or_else(|| creature.map(|m| m.name.clone()))
                    .unwrap_or_default(),
            ),
            ["Rank"] => Some(mapped.map_or(0, |c| c.rank).to_string()),
            ["Stats", "RaceName"] => Some(
                mapped
                    .map(|c| c.race_name.clone())
                    .or_else(|| creature.map(|m| m.race_name.clone()))
                    .unwrap_or_default(),
            ),
            ["Attributes", prop, field] => {
                if let Some(m) = creature {
                    let p = prop.parse::<i32>().ok()?;
                    return Self::member_attribute(m, p, field);
                }
                if *prop == "15"
                    && let Some(c) = mapped
                {
                    return match *field {
                        "Current" | "Total" | "Base" => Some(c.level.to_string()),
                        "Modifier" => Some("0".into()),
                        _ => None,
                    };
                }
                matches!(*field, "Current" | "Total" | "Base" | "Modifier").then(|| "0".into())
            }
            _ => creature.and_then(|m| self.member_fields(m, self.screens_creature() == Some(m.id), tail)),
        }
    }
}
