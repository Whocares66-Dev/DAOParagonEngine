//! `ReplaceDesignerTags`: the tokens of a text.

use crate::gui::tree::Tree;

impl Tree {
    /// ReplaceDesignerTags (0x0051F110, lib-agent-2's reading): first a plain replace-all of each row of `dialog_tags` (table
    /// 143: DialogTag to MarkupTag) in row order, then each `<Name/>` the engine knows (the hero's names, the keys as bound)
    /// by its text; any other tag is left. A replacement is rescanned from the next character.
    /// The scan steps one place past each `<` whatever took the tag's place (0x0051F2BD) and ends at the text's length
    /// (0x0051F2C0), so the character after a tag that became nothing is not looked at, and a tag that became nothing at
    /// the end of the text ends the scan; a `<` with no `>` after it ends it too (0x0051F252).
    /// A row whose DialogTag is empty is passed over: the game's table has none, and `ReplaceAll` (0x004C3000) is not
    /// read here.
    /// `string` is the talk table's text of a string reference (the mouse words).
    pub fn replace_designer_tags(
        &self,
        text: &str,
        rows: &[(String, String)],
        string: impl Fn(u32) -> Option<String>,
    ) -> String {
        let mut text = text.to_owned();
        for (from, to) in rows {
            if !from.is_empty() {
                text = text.replace(from.as_str(), to);
            }
        }
        let mut at = 0;
        while let Some(open) = text.get(at..).and_then(|rest| rest.find('<')).map(|i| i + at) {
            let Some(close) = text[open..].find('>').map(|i| i + open) else {
                break;
            };
            if let Some(value) = self.designer_token(&text[open..=close], &string) {
                text.replace_range(open..=close, &value);
            }
            at = open + text[open..].chars().next().map_or(1, char::len_utf8);
        }
        text
    }

    /// What one `<Name/>` stands for, if the engine knows it.
    fn designer_token(&self, tag: &str, string: &impl Fn(u32) -> Option<String>) -> Option<String> {
        // `ExpandDesignerTag` (0x0051D620): with no party every tag is copied back unchanged before the switch (0x0051D667).
        if self.partyless {
            return None;
        }
        let name = tag.strip_prefix('<')?.strip_suffix("/>")?;
        // The mouse's words (the same switch, 0x0051D620: each case a pair of talk-table strings, the second where the
        // options swap the buttons, ClientOptions +0x350 as controls.rs reads it; the cases' hashes are the CRC-32 of
        // the tag's UTF-16 text, brackets included, as 0x004CA9A0 makes them).
        let swapped = self.options.number("ControlOptions.SwapMouseButtons") != 0.0;
        let mouse = |plain: u32, other: u32| string(if swapped { other } else { plain });
        match name {
            "LeftClickDefault" => return mouse(399_132, 399_131),
            "RightClickDefault" => return mouse(399_131, 399_132),
            "LeftClickDefaultCapped" => return mouse(330_711, 330_712),
            "RightClickDefaultCapped" => return mouse(330_712, 330_711),
            "RightClickingDefault" => return mouse(399_133, 399_134),
            "LeftClickingDefault" => return mouse(399_134, 399_133),
            "RightClickingDefaultCapped" => return mouse(399_135, 399_136),
            "LeftClickingDefaultCapped" => return mouse(399_136, 399_135),
            "RightButtonDefault" => return mouse(399_137, 399_138),
            "LeftButtonDefault" => return mouse(399_138, 399_137),
            _ => {}
        }
        // GroupedInputMappings::GetKeyText (0x00894710, its 29 callers all in this switch): the primary key's text, else the
        // secondary's, else "No key mapped" (talk string 399143, pushed at 0x00894784).
        let key = |action: &str| {
            let mapped = |which: &str| {
                self.get(&format!("InputMappings.Mappings.{action}.{which}MappedKey"))
                    .filter(|text| !text.is_empty())
            };
            mapped("Primary")
                .or_else(|| mapped("Secondary"))
                .or_else(|| string(399_143))
        };
        let action = match name {
            // `GetFirstNameString` 0x0062ECA0, `GetLastNameString` 0x0062ECB0, `GetFullNameString` 0x0062ECC0,
            // `GetDogNameString` 0x0062ED50.
            "FirstName" => return Some(self.names.first.clone()),
            "LastName" => return Some(self.names.last.clone()),
            "FullName" => return Some(self.names.full()),
            "DogName" => return Some(self.names.dog.clone()),
            "InventoryKey" => "ToggleInventory",
            "JournalKey" => "ToggleJournal",
            "PauseKey" => "TogglePause",
            "TacticsKey" => "ToggleTactics",
            "AreaMapKey" => "ToggleMap",
            "MainMenuKey" => "ToggleMainMenu",
            "CharacterRecordKey" => "ToggleCharacterRecord",
            "SkillsKey" => "ToggleSkills",
            "PartySelectKey" => "ToggleFullPartySelect",
            "HoldPositionsKey" => "ToggleHoldParty",
            "SwapWeaponsKey" => "SwapWeaponSets",
            // The rest of the switch's keys (0x0051D620; DAOLib dev/GUI.md, "Stage 2 token table"): ZoomOutMouse's case pushes
            // "ZoomOut" (0x00AF5BBC, at 0x0051E103) before the binding lookup 0x00894710. A tutorial's "Zoom out
            // (<ZoomOutMouse/>)" read "Zoom out ()" without them, the movie's htmlText dropping the tag it did not know.
            "RunWalkKey" => "ToggleRunWalk",
            "QuickSaveKey" => "QuickSave",
            "QuickLoadKey" => "QuickLoad",
            "ScreenshotKey" => "Screenshot",
            "HighlightKey" => "HighlightObjects",
            "MoveForwardKey" => "RunCharacterForward",
            "MoveBackwardKey" => "RunCharacterBackward",
            "MoveLeftKey" => "RunCharacterLeft",
            "MoveRightKey" => "RunCharacterRight",
            "CameraLeft" => "MoveCameraLeft",
            "CameraRight" => "MoveCameraRight",
            "ZoomInMouse" => "ZoomIn",
            "ZoomOutMouse" => "ZoomOut",
            "SelectChar1" => "SelectPartyMember1",
            "SelectChar2" => "SelectPartyMember2",
            "SelectChar3" => "SelectPartyMember3",
            "SelectChar4" => "SelectPartyMember4",
            "SpellsTalentsKey" => "ToggleSpellsTalents",
            _ => return None,
        };
        key(action)
    }
}

#[cfg(test)]
mod tests {
    use crate::gui::tree::tests_support::named_tree;
    use crate::gui::tree::tests_support::tree;

    /// ExpandDesignerTag (0x0051D620): with no party (GetParty 0x005D57C0 null) every tag, a known one too, is copied back
    /// as it came (0x0051D667), before the switch.
    #[test]
    fn with_no_party_every_tag_is_given_back() {
        let mut t = named_tree();
        t.keys
            .insert("ToggleInventory".to_owned(), ["I".to_owned(), String::new()]);
        t.partyless = true;
        let words = |id: u32| Some(format!("#{id}"));
        let text = "<FirstName/> <LastName/> <FullName/> <DogName/> <InventoryKey/> <LeftClickDefault/> <Nope/>";
        assert_eq!(t.replace_designer_tags(text, &[], words), text);
    }

    #[test]
    fn designer_tags_as_the_engine_does() {
        let mut t = tree();
        t.keys
            .insert("ToggleInventory".to_owned(), ["I".to_owned(), String::new()]);
        let rows = vec![
            ("<emp>".to_owned(), "<b>".to_owned()),
            ("</emp>".to_owned(), "</b>".to_owned()),
        ];
        assert_eq!(
            t.replace_designer_tags("a <emp>b</emp> <font size='14'>c</font>", &rows, |_| None),
            "a <b>b</b> <font size='14'>c</font>"
        );
        assert_eq!(
            t.replace_designer_tags("<InventoryKey/> and <Nope/> <", &rows, |_| None),
            "I and <Nope/> <"
        );
        t.keys.insert(
            "ZoomOut".to_owned(),
            ["Scroll backward".to_owned(), "Page Up".to_owned()],
        );
        assert_eq!(
            t.replace_designer_tags("Zoom out (<ZoomOutMouse/>) in combat", &rows, |_| None),
            "Zoom out (Scroll backward) in combat"
        );
        // GetKeyText (0x00894710): the primary, else the secondary, else talk string 399143.
        t.keys.insert("ToggleMap".to_owned(), [String::new(), "M".to_owned()]);
        t.keys
            .insert("ToggleJournal".to_owned(), [String::new(), String::new()]);
        let no_key = |id: u32| (id == 399_143).then(|| "No key mapped".to_owned());
        assert_eq!(t.replace_designer_tags("<AreaMapKey/>", &rows, no_key), "M");
        assert_eq!(t.replace_designer_tags("<JournalKey/>", &rows, no_key), "No key mapped");
        // The mouse's words from the talk table, swapped with the buttons (0x0051D620).
        let words = |id: u32| Some(format!("#{id}"));
        assert_eq!(
            t.replace_designer_tags(
                "the <RightButtonDefault/> button, <LeftClickDefaultCapped/>",
                &rows,
                words
            ),
            "the #399137 button, #330711"
        );
        t.options.set("ControlOptions.SwapMouseButtons", "1");
        assert_eq!(
            t.replace_designer_tags(
                "the <RightButtonDefault/> button, <LeftClickDefaultCapped/>",
                &rows,
                words
            ),
            "the #399138 button, #330712"
        );
    }

    fn tag_rows(rows: &[(&str, &str)]) -> Vec<(String, String)> {
        rows.iter().map(|(a, b)| ((*a).to_owned(), (*b).to_owned())).collect()
    }

    /// ReplaceDesignerTags (0x0051F110): every occurrence of a row's DialogTag becomes its MarkupTag (0x0051F1CE).
    #[test]
    fn replace_designer_tags_0x0051f110_replaces_every_occurrence_of_a_row() {
        let t = named_tree();
        let rows = tag_rows(&[("<emp>", "<b>")]);
        assert_eq!(
            t.replace_designer_tags("<emp>a<emp>b <emp>", &rows, |_| None),
            "<b>a<b>b <b>"
        );
    }

    /// ReplaceDesignerTags (0x0051F110): the rows go in row order, each over what the earlier rows left (the loop
    /// 0x0051F1A0 to 0x0051F1D8).
    #[test]
    fn replace_designer_tags_0x0051f110_applies_the_rows_in_order() {
        let t = named_tree();
        let rows = tag_rows(&[("<one>", "<two>"), ("<two>", "<three>")]);
        assert_eq!(
            t.replace_designer_tags("<one> <two>", &rows, |_| None),
            "<three> <three>"
        );
        let rows = tag_rows(&[("<two>", "<three>"), ("<one>", "<two>")]);
        assert_eq!(t.replace_designer_tags("<one> <two>", &rows, |_| None), "<two> <three>");
    }

    /// ReplaceDesignerTags (0x0051F110): the rows are done before the scan (0x0051F1D8, then 0x0051F203), so a tag a row
    /// writes is expanded.
    #[test]
    fn replace_designer_tags_0x0051f110_expands_a_tag_a_row_wrote() {
        let t = named_tree();
        let rows = tag_rows(&[("<hero>", "<FirstName/>")]);
        assert_eq!(t.replace_designer_tags("Hail, <hero>!", &rows, |_| None), "Hail, Ana!");
    }

    /// ReplaceDesignerTags (0x0051F110): with no rows (0x0051F164, 0x0051F198) the text goes to the scan as it is.
    #[test]
    fn replace_designer_tags_0x0051f110_with_no_rows_still_expands_the_tags() {
        let t = named_tree();
        assert_eq!(
            t.replace_designer_tags("<emp><LastName/></emp>", &[], |_| None),
            "<emp>Cousland</emp>"
        );
    }

    /// ReplaceDesignerTags (0x0051F110): a `<` through the first `>` after it is replaced by what ExpandDesignerTag
    /// answers (0x0051F24B to 0x0051F294).
    #[test]
    fn replace_designer_tags_0x0051f110_replaces_a_known_tag_by_its_value() {
        let t = named_tree();
        assert_eq!(
            t.replace_designer_tags("<FirstName/> and <DogName/>, <FullName/>.", &[], |_| None),
            "Ana and Rex, Ana Cousland."
        );
        // The first `>` closes the tag: the one after it is plain text.
        assert_eq!(t.replace_designer_tags("<FirstName/>>", &[], |_| None), "Ana>");
    }

    /// ReplaceDesignerTags (0x0051F110): a tag ExpandDesignerTag does not know is written back as it was (0x0051F294).
    #[test]
    fn replace_designer_tags_0x0051f110_leaves_an_unknown_tag() {
        let t = named_tree();
        assert_eq!(
            t.replace_designer_tags("<b>bold</b> <Nope/> <font size='14'>c</font>", &[], |_| None),
            "<b>bold</b> <Nope/> <font size='14'>c</font>"
        );
    }

    /// ReplaceDesignerTags (0x0051F110): a `<` with no `>` after it ends the scan (0x0051F252); what was expanded before
    /// it stays, it and the rest are left.
    #[test]
    fn replace_designer_tags_0x0051f110_stops_at_an_unclosed_tag() {
        let t = named_tree();
        assert_eq!(
            t.replace_designer_tags("<FirstName/> is < 3 of us", &[], |_| None),
            "Ana is < 3 of us"
        );
        assert_eq!(t.replace_designer_tags("<FirstName/> <", &[], |_| None), "Ana <");
        assert_eq!(t.replace_designer_tags("<LastName/", &[], |_| None), "<LastName/");
    }

    /// ReplaceDesignerTags (0x0051F110): the scan goes on one place after the tag's `<` (0x0051F2BD), so a tag inside an
    /// unknown tag is found in its turn.
    #[test]
    fn replace_designer_tags_0x0051f110_rescans_from_the_place_after_the_bracket() {
        let t = named_tree();
        assert_eq!(t.replace_designer_tags("<a<FirstName/>", &[], |_| None), "<aAna");
        assert_eq!(
            t.replace_designer_tags("<x <LastName/> y <DogName/>", &[], |_| None),
            "<x Cousland y Rex"
        );
    }

    /// ReplaceDesignerTags (0x0051F110): the scan steps one place whatever replaced the tag (0x0051F2BD), so after a tag
    /// that became nothing the character that followed it is not looked at: a `<` there opens no tag, a later one does.
    #[test]
    fn replace_designer_tags_0x0051f110_steps_over_the_character_after_an_empty_value() {
        let mut t = named_tree();
        t.names.dog = String::new();
        assert_eq!(
            t.replace_designer_tags("<DogName/><FirstName/>", &[], |_| None),
            "<FirstName/>"
        );
        assert_eq!(
            t.replace_designer_tags("<DogName/> <FirstName/>", &[], |_| None),
            " Ana"
        );
        assert_eq!(
            t.replace_designer_tags("<DogName/><FirstName/><LastName/>", &[], |_| None),
            "<FirstName/>Cousland"
        );
    }

    /// ReplaceDesignerTags (0x0051F110): the scan ends where its place reaches the text's length, read after each
    /// replacement (0x0051F2BA to 0x0051F2C2), and does not start in an empty text (0x0051F208).
    #[test]
    fn replace_designer_tags_0x0051f110_ends_at_the_texts_length() {
        let mut t = named_tree();
        t.names.dog = String::new();
        assert_eq!(t.replace_designer_tags("<DogName/>", &[], |_| None), "");
        assert_eq!(t.replace_designer_tags("Here, <DogName/>", &[], |_| None), "Here, ");
        assert_eq!(t.replace_designer_tags("", &[], |_| None), "");
        // A row may empty the text before the scan.
        let rows = tag_rows(&[("<gone>", "")]);
        assert_eq!(t.replace_designer_tags("<gone>", &rows, |_| None), "");
    }

    /// ReplaceDesignerTags (0x0051F110): what is not a tag is not touched (0x0051F244), whatever its characters.
    #[test]
    fn replace_designer_tags_0x0051f110_leaves_the_text_outside_the_tags() {
        let t = named_tree();
        let rows = tag_rows(&[("<emp>", "<b>")]);
        assert_eq!(
            t.replace_designer_tags("no markup > here / at all", &rows, |_| None),
            "no markup > here / at all"
        );
        assert_eq!(
            t.replace_designer_tags("é\u{1F600} <FirstName/> ñ\u{1F600}", &rows, |_| None),
            "é\u{1F600} Ana ñ\u{1F600}"
        );
    }

    /// ExpandDesignerTag (0x0051D620): the four name tags give the party's names (GetFirstNameString 0x0062ECA0,
    /// GetLastNameString 0x0062ECB0, GetFullNameString 0x0062ECC0 first + space + last, GetDogNameString 0x0062ED50).
    #[test]
    fn expand_designer_tag_0x0051d620_gives_the_partys_names() {
        let mut t = named_tree();
        assert_eq!(
            t.replace_designer_tags("<FirstName/>|<LastName/>|<FullName/>|<DogName/>", &[], |_| None),
            "Ana|Cousland|Ana Cousland|Rex"
        );
        t.names.last = String::new();
        assert_eq!(t.replace_designer_tags("[<FullName/>]", &[], |_| None), "[Ana ]");
    }

    /// ExpandDesignerTag (0x0051D620): each key tag gives GetKeyText (0x00894710) of the action its case pushes.
    #[test]
    fn expand_designer_tag_0x0051d620_gives_each_key_tag_its_actions_key() {
        let cases = [
            ("InventoryKey", "ToggleInventory"),
            ("JournalKey", "ToggleJournal"),
            ("PauseKey", "TogglePause"),
            ("TacticsKey", "ToggleTactics"),
            ("AreaMapKey", "ToggleMap"),
            ("MainMenuKey", "ToggleMainMenu"),
            ("CharacterRecordKey", "ToggleCharacterRecord"),
            ("SkillsKey", "ToggleSkills"),
            ("PartySelectKey", "ToggleFullPartySelect"),
            ("HoldPositionsKey", "ToggleHoldParty"),
            ("SwapWeaponsKey", "SwapWeaponSets"),
            ("RunWalkKey", "ToggleRunWalk"),
            ("QuickSaveKey", "QuickSave"),
            ("QuickLoadKey", "QuickLoad"),
            ("ScreenshotKey", "Screenshot"),
            ("HighlightKey", "HighlightObjects"),
            ("MoveForwardKey", "RunCharacterForward"),
            ("MoveBackwardKey", "RunCharacterBackward"),
            ("MoveLeftKey", "RunCharacterLeft"),
            ("MoveRightKey", "RunCharacterRight"),
            ("CameraLeft", "MoveCameraLeft"),
            ("CameraRight", "MoveCameraRight"),
            ("ZoomInMouse", "ZoomIn"),
            ("ZoomOutMouse", "ZoomOut"),
            ("SelectChar1", "SelectPartyMember1"),
            ("SelectChar2", "SelectPartyMember2"),
            ("SelectChar3", "SelectPartyMember3"),
            ("SelectChar4", "SelectPartyMember4"),
            ("SpellsTalentsKey", "ToggleSpellsTalents"),
        ];
        assert_eq!(cases.len(), 29);
        let mut t = named_tree();
        for (_, action) in cases {
            t.keys
                .insert(action.to_owned(), [format!("key of {action}"), String::new()]);
        }
        for (tag, action) in cases {
            assert_eq!(
                t.replace_designer_tags(&format!("<{tag}/>"), &[], |_| None),
                format!("key of {action}"),
                "{tag}"
            );
        }
    }

    /// Talk string 399143 (0x61727, pushed at 0x00894784), "No key mapped", as a test's talk table gives it.
    fn no_key_text(id: u32) -> Option<String> {
        (id == 399_143).then(|| "No key mapped".to_owned())
    }

    /// GetKeyText (0x00894710): a primary key's text is the answer, a secondary bound beside it unread (the JNZ at
    /// 0x00894761 leaves with the primary's string).
    #[test]
    fn get_key_text_0x00894710_gives_the_primary_over_the_secondary() {
        let mut t = named_tree();
        t.keys
            .insert("TogglePause".to_owned(), ["Space".to_owned(), "P".to_owned()]);
        assert_eq!(t.replace_designer_tags("<PauseKey/>", &[], no_key_text), "Space");
    }

    /// GetKeyText (0x00894710): an empty primary gives the secondary's text (the JNZ at 0x00894772).
    #[test]
    fn get_key_text_0x00894710_gives_the_secondary_when_the_primary_is_empty() {
        let mut t = named_tree();
        t.keys.insert("ToggleMap".to_owned(), [String::new(), "M".to_owned()]);
        assert_eq!(t.replace_designer_tags("<AreaMapKey/>", &[], no_key_text), "M");
    }

    /// GetKeyText (0x00894710): both slots empty give talk string 399143, "No key mapped" (0x00894784).
    #[test]
    fn get_key_text_0x00894710_gives_no_key_mapped_when_both_slots_are_empty() {
        let mut t = named_tree();
        t.keys
            .insert("ToggleJournal".to_owned(), [String::new(), String::new()]);
        assert_eq!(
            t.replace_designer_tags("<JournalKey/>", &[], no_key_text),
            "No key mapped"
        );
    }

    /// GetKeyText (0x00894710): an action with no mapping yet is added with no keys by GetAction (AddAction 0x00894530 at
    /// 0x0089469D), so it reads "No key mapped" too.
    #[test]
    fn get_key_text_0x00894710_gives_no_key_mapped_for_an_action_never_mapped() {
        let t = named_tree();
        assert!(!t.keys.contains_key("ToggleTactics"));
        assert_eq!(
            t.replace_designer_tags("<TacticsKey/>", &[], no_key_text),
            "No key mapped"
        );
    }

    /// ExpandDesignerTag (0x0051D620): each mouse tag is one of a pair of talk strings, the first with the buttons as they
    /// are and the second where ClientOptions +0x350 swaps them (the `TEST BL,BL` of each case, e.g. 0x0051E2BD).
    #[test]
    fn expand_designer_tag_0x0051d620_gives_the_mouse_words_by_the_swap() {
        let cases = [
            ("LeftClickDefault", 399_132, 399_131),
            ("RightClickDefault", 399_131, 399_132),
            ("LeftClickDefaultCapped", 330_711, 330_712),
            ("RightClickDefaultCapped", 330_712, 330_711),
            ("RightClickingDefault", 399_133, 399_134),
            ("LeftClickingDefault", 399_134, 399_133),
            ("RightClickingDefaultCapped", 399_135, 399_136),
            ("LeftClickingDefaultCapped", 399_136, 399_135),
            ("RightButtonDefault", 399_137, 399_138),
            ("LeftButtonDefault", 399_138, 399_137),
        ];
        let words = |id: u32| Some(format!("#{id}"));
        let mut t = named_tree();
        for (tag, plain, _) in cases {
            assert_eq!(
                t.replace_designer_tags(&format!("<{tag}/>"), &[], words),
                format!("#{plain}"),
                "{tag}"
            );
        }
        t.options.set("ControlOptions.SwapMouseButtons", "1");
        for (tag, _, swapped) in cases {
            assert_eq!(
                t.replace_designer_tags(&format!("<{tag}/>"), &[], words),
                format!("#{swapped}"),
                "{tag} swapped"
            );
        }
    }

    /// ExpandDesignerTag (0x0051D620): a tag no case has is copied back as it is (0x0051E8C4).
    #[test]
    fn expand_designer_tag_0x0051d620_leaves_a_tag_it_does_not_know() {
        let t = named_tree();
        let words = |id: u32| Some(format!("#{id}"));
        for tag in ["<Nope/>", "<HeroName/>", "<b>", "</i>", "<DogNameKey/>"] {
            assert_eq!(t.replace_designer_tags(tag, &[], words), tag);
        }
    }

    /// ExpandDesignerTag (0x0051D620): the case is picked by the CRC-32 of the tag's whole text (0x004C1150, Crc32Wide
    /// 0x004CA9A0 folding no case), brackets and slash included: another case, no slash or a space is not the tag.
    #[test]
    fn expand_designer_tag_0x0051d620_matches_the_whole_tag_exactly() {
        let mut t = named_tree();
        t.keys
            .insert("ToggleInventory".to_owned(), ["I".to_owned(), String::new()]);
        let words = |id: u32| Some(format!("#{id}"));
        for tag in [
            "<firstname/>",
            "<FIRSTNAME/>",
            "<FirstName>",
            "<FirstName />",
            "< FirstName/>",
            "<inventorykey/>",
            "<leftclickdefault/>",
        ] {
            assert_eq!(t.replace_designer_tags(tag, &[], words), tag);
        }
    }

    /// `GuiFSCommand::ReplaceDesignerTags` 0x0051F410: the whole argument, decoded from UTF-8 (0x0090ED00, length -1),
    /// goes through ReplaceDesignerTags (0x0051F48F → 0x0051F110): nothing is split off at a space or trimmed, so the
    /// rows and the known tags are replaced all through it.
    #[test]
    fn gui_fs_command_replace_designer_tags_0x0051f410_takes_the_whole_argument() {
        let t = named_tree();
        let rows = tag_rows(&[("<emp>", "<b>"), ("<hero>", "<FirstName/>")]);
        assert_eq!(
            t.replace_designer_tags("  <emp>x</emp> and <hero> with <DogName/>  ", &rows, |_| None),
            "  <b>x</emp> and Ana with Rex  "
        );
    }

    /// 0x0051F410: the answer is set as a string (type 5, 0x0051F4AC; SetFSCommandReturnValue 0x00518830 at 0x0051F4B8)
    /// even when the text came out empty: nothing tests its length first.
    #[test]
    fn gui_fs_command_replace_designer_tags_0x0051f410_answers_an_empty_text_as_a_string() {
        let mut t = named_tree();
        assert_eq!(t.replace_designer_tags("", &[], |_| None), String::new());
        t.names.dog = String::new();
        assert_eq!(t.replace_designer_tags("<DogName/>", &[], |_| None), String::new());
        let rows = tag_rows(&[("<gone>", "")]);
        assert_eq!(t.replace_designer_tags("<gone>", &rows, |_| None), String::new());
    }

    /// 0x0051F410: a text with nothing to replace comes back as it was, its non-ASCII characters whole (the wide string
    /// sized by GetLength 0x0090EDA0 at 0x0051F44C and filled by DecodeString 0x0090ED00 at 0x0051F485).
    #[test]
    fn gui_fs_command_replace_designer_tags_0x0051f410_keeps_a_plain_text() {
        let t = named_tree();
        let rows = tag_rows(&[("<emp>", "<b>")]);
        assert_eq!(
            t.replace_designer_tags("Ça va, ß \u{1F600} > ok", &rows, |_| None),
            "Ça va, ß \u{1F600} > ok"
        );
    }

    /// 0x0051F410: a tag the engine does not know stays as it was (0x0051F110's write-back, 0x0051F294) while the known
    /// tags beside it are expanded.
    #[test]
    fn gui_fs_command_replace_designer_tags_0x0051f410_leaves_an_unknown_tag_beside_known_ones() {
        let t = named_tree();
        assert_eq!(
            t.replace_designer_tags("<Nope/> <FullName/> <font size='9'>", &[], |_| None),
            "<Nope/> Ana Cousland <font size='9'>"
        );
    }
}
