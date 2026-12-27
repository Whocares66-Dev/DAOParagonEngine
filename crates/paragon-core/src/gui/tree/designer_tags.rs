//! `ReplaceDesignerTags`: the tokens of a text.

use crate::gui::tree::Tree;
use std::borrow::Cow;

impl Tree {
    /// ReplaceDesignerTags (0x0051F110, lib-agent-2's reading): first a plain replace-all of each row of `dialog_tags`
    /// (table 143: DialogTag to MarkupTag) in row order, then each `<Name/>` the engine knows (the hero's names, the
    /// keys as bound) by its text; any other tag is left. A replacement is rescanned from the next character. The scan
    /// steps one place past each `<` whatever took the tag's place (0x0051F2BD) and ends at the text's length
    /// (0x0051F2C0), so the character after a tag that became nothing is not looked at, and a tag that became nothing
    /// at the end of the text ends the scan; a `<` with no `>` after it ends it too (0x0051F252). A row whose DialogTag
    /// is empty is passed over: the game's table has none, and `ReplaceAll` (0x004C3000) is still to be read. `string`
    /// is the talk table's text of a string reference (the mouse words).
    pub fn replace_designer_tags(
        &self,
        text: &str,
        rows: &[(String, String)],
        string: impl Fn(u32) -> Option<String>,
    ) -> String {
        let mut text = Cow::Borrowed(text);
        let mut scratch = String::new();
        for (from, to) in rows {
            if from.is_empty() || from == to {
                continue;
            }
            let mut matches = text.match_indices(from.as_str()).peekable();
            if matches.peek().is_none() {
                continue;
            }
            scratch.clear();
            scratch.reserve(text.len() - from.len() + to.len());
            let mut end = 0;
            for (start, found) in matches {
                scratch.push_str(&text[end..start]);
                scratch.push_str(to);
                end = start + found.len();
            }
            scratch.push_str(&text[end..]);
            match &mut text {
                Cow::Borrowed(_) => text = Cow::Owned(std::mem::take(&mut scratch)),
                Cow::Owned(current) => std::mem::swap(current, &mut scratch),
            }
        }
        // The console's screens name the controller's buttons, a party or none.
        if self.controller.console_ui_active() {
            text = Cow::Owned(self.controller.glyphs.name_buttons(text.into_owned()));
        }
        // ExpandDesignerTag copies every tag back unchanged while there is no party.
        if self.partyless {
            return text.into_owned();
        }
        // Reuse the spare markup buffer if the full name is needed.
        scratch.clear();
        let mut at = 0;
        while let Some(open) = text.get(at..).and_then(|rest| rest.find('<')).map(|i| i + at) {
            let Some(close) = text[open..].find('>').map(|i| i + open) else {
                break;
            };
            if let Some(value) = self.designer_token(&text[open..=close], &mut scratch, &string) {
                match &mut text {
                    Cow::Borrowed(current) => {
                        let tail = &current[close + 1..];
                        let mut replaced = String::with_capacity(open + value.len() + tail.len());
                        replaced.push_str(&current[..open]);
                        replaced.push_str(&value);
                        replaced.push_str(tail);
                        text = Cow::Owned(replaced);
                    }
                    Cow::Owned(current) => current.replace_range(open..=close, &value),
                }
            }
            at = open + text[open..].chars().next().map_or(1, char::len_utf8);
        }
        text.into_owned()
    }

    /// What one `<Name/>` stands for, if the engine knows it.
    fn designer_token<'a>(
        &'a self,
        tag: &str,
        full_name: &'a mut String,
        string: &impl Fn(u32) -> Option<String>,
    ) -> Option<Cow<'a, str>> {
        let name = tag.strip_prefix('<')?.strip_suffix("/>")?;
        // The mouse's words (the same switch, 0x0051D620: each case a pair of talk-table strings, the second where the
        // options swap the buttons, ClientOptions +0x350 as controls.rs reads it; the cases' hashes are the CRC-32 of
        // the tag's UTF-16 text, brackets included, as 0x004CA9A0 makes them).
        let mouse = |plain, other| {
            let swapped = self.options.number("ControlOptions.SwapMouseButtons") != 0.0;
            string(if swapped { other } else { plain }).map(Cow::Owned)
        };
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
        // GroupedInputMappings::GetKeyText (0x00894710, its 29 callers all in this switch): the primary key's text,
        // else the secondary's, else "No key mapped" (talk string 399143, pushed at 0x00894784).
        macro_rules! binding {
            ($action:literal) => {
                (
                    $action,
                    [
                        concat!("InputMappings.Mappings.", $action, ".PrimaryMappedKey"),
                        concat!("InputMappings.Mappings.", $action, ".SecondaryMappedKey"),
                    ],
                )
            };
        }
        let (action, paths) = match name {
            // `GetFirstNameString` 0x0062ECA0, `GetLastNameString` 0x0062ECB0, `GetFullNameString` 0x0062ECC0,
            // `GetDogNameString` 0x0062ED50.
            "FirstName" => return Some(Cow::Borrowed(&self.names.first)),
            "LastName" => return Some(Cow::Borrowed(&self.names.last)),
            "FullName" => {
                if full_name.is_empty() {
                    full_name.reserve(self.names.first.len() + 1 + self.names.last.len());
                    full_name.push_str(&self.names.first);
                    full_name.push(' ');
                    full_name.push_str(&self.names.last);
                }
                return Some(Cow::Borrowed(full_name));
            }
            "DogName" => return Some(Cow::Borrowed(&self.names.dog)),
            "InventoryKey" => binding!("ToggleInventory"),
            "JournalKey" => binding!("ToggleJournal"),
            "PauseKey" => binding!("TogglePause"),
            "TacticsKey" => binding!("ToggleTactics"),
            "AreaMapKey" => binding!("ToggleMap"),
            "MainMenuKey" => binding!("ToggleMainMenu"),
            "CharacterRecordKey" => binding!("ToggleCharacterRecord"),
            "SkillsKey" => binding!("ToggleSkills"),
            "PartySelectKey" => binding!("ToggleFullPartySelect"),
            "HoldPositionsKey" => binding!("ToggleHoldParty"),
            "SwapWeaponsKey" => binding!("SwapWeaponSets"),
            // The rest of the switch's keys (0x0051D620; DAOLib dev/GUI.md, "Stage 2 token table"): ZoomOutMouse's case
            // pushes "ZoomOut" (0x00AF5BBC, at 0x0051E103) before the binding lookup 0x00894710. A tutorial's "Zoom out
            // (<ZoomOutMouse/>)" read "Zoom out ()" without them, the movie's htmlText dropping the tag it did not
            // know.
            "RunWalkKey" => binding!("ToggleRunWalk"),
            "QuickSaveKey" => binding!("QuickSave"),
            "QuickLoadKey" => binding!("QuickLoad"),
            "ScreenshotKey" => binding!("Screenshot"),
            "HighlightKey" => binding!("HighlightObjects"),
            "MoveForwardKey" => binding!("RunCharacterForward"),
            "MoveBackwardKey" => binding!("RunCharacterBackward"),
            "MoveLeftKey" => binding!("RunCharacterLeft"),
            "MoveRightKey" => binding!("RunCharacterRight"),
            "CameraLeft" => binding!("MoveCameraLeft"),
            "CameraRight" => binding!("MoveCameraRight"),
            "ZoomInMouse" => binding!("ZoomIn"),
            "ZoomOutMouse" => binding!("ZoomOut"),
            "SelectChar1" => binding!("SelectPartyMember1"),
            "SelectChar2" => binding!("SelectPartyMember2"),
            "SelectChar3" => binding!("SelectPartyMember3"),
            "SelectChar4" => binding!("SelectPartyMember4"),
            "SpellsTalentsKey" => binding!("ToggleSpellsTalents"),
            _ => return None,
        };
        // These actions are all remappable. Tree::get gives a movie's writes precedence, including empty ones.
        let keys = self.keys.get(action);
        paths
            .into_iter()
            .enumerate()
            .find_map(|(slot, path)| {
                self.written
                    .get(path)
                    .or_else(|| keys.map(|keys| &keys[slot]))
                    .filter(|text| !text.is_empty())
            })
            .map(|value| Cow::Borrowed(value.as_str()))
            .or_else(|| string(399_143).map(Cow::Owned))
    }
}

#[cfg(test)]
mod tests {
    use crate::gui::tree::tests_support::named_tree;

    /// With the console's screens up, a text's buttons and the keys a button stands in for are the controller's; the
    /// rest, and every one on the PC's screens, are as the exe has them.
    #[test]
    fn the_consoles_screens_name_the_controllers_buttons() {
        use crate::gui::controller::ControllerGlyphs;
        let mut t = named_tree();
        let bound = |key: &str| [key.to_owned(), String::new()];
        t.keys.insert("ToggleInventory".into(), bound("I"));
        t.keys.insert("QuickSave".into(), bound("F5"));
        let text = "<RT/>, <InventoryKey/>, <QuickSaveKey/>";
        assert_eq!(t.replace_designer_tags(text, &[], |_| None), "<RT/>, I, F5");
        t.controller.active = true;
        assert_eq!(t.replace_designer_tags(text, &[], |_| None), "<RT/>, I, F5");
        t.controller.console_movies_available = true;
        assert_eq!(t.replace_designer_tags(text, &[], |_| None), "RT, Back, F5");
        t.controller.glyphs = ControllerGlyphs::PlayStation;
        assert_eq!(t.replace_designer_tags(text, &[], |_| None), "R2, Select, F5");
        t.partyless = true;
        assert_eq!(t.replace_designer_tags("<RT/>", &[], |_| None), "R2");
    }

    /// ExpandDesignerTag (0x0051D620): with no party (GetParty 0x005D57C0 null) every tag, a known one too, is copied
    /// back as it came (0x0051D667), before the switch.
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

    /// ReplaceDesignerTags (0x0051F110) and `GuiFSCommand::ReplaceDesignerTags` 0x0051F410 over Ana Cousland and Rex,
    /// each row a rule: (rule, the table's rows, whether the dog's name is empty, text, answer).
    #[test]
    fn replace_designer_tags_0x0051f110() {
        let cases: [(&str, &[(&str, &str)], bool, &str, &str); 26] = [
            // Every occurrence of a row's DialogTag becomes its MarkupTag (0x0051F1CE).
            (
                "every occurrence of a row",
                &[("<emp>", "<b>")],
                false,
                "<emp>a<emp>b <emp>",
                "<b>a<b>b <b>",
            ),
            // The rows go in row order, each over what the earlier rows left (the loop 0x0051F1A0 to 0x0051F1D8).
            (
                "a row over an earlier's",
                &[("<one>", "<two>"), ("<two>", "<three>")],
                false,
                "<one> <two>",
                "<three> <three>",
            ),
            (
                "a row before the one writing it",
                &[("<two>", "<three>"), ("<one>", "<two>")],
                false,
                "<one> <two>",
                "<two> <three>",
            ),
            // The rows are done before the scan (0x0051F1D8, then 0x0051F203), so a tag a row writes is expanded.
            (
                "a tag a row wrote",
                &[("<hero>", "<FirstName/>")],
                false,
                "Hail, <hero>!",
                "Hail, Ana!",
            ),
            // With no rows (0x0051F164, 0x0051F198) the text goes to the scan as it is.
            ("no rows", &[], false, "<emp><LastName/></emp>", "<emp>Cousland</emp>"),
            // A `<` through the first `>` after it is replaced by what ExpandDesignerTag answers (0x0051F24B to
            // 0x0051F294).
            (
                "known tags",
                &[],
                false,
                "<FirstName/> and <DogName/>, <FullName/>.",
                "Ana and Rex, Ana Cousland.",
            ),
            ("the first `>` closes the tag", &[], false, "<FirstName/>>", "Ana>"),
            // A tag ExpandDesignerTag does not know is written back as it was (0x0051F294).
            (
                "unknown tags",
                &[],
                false,
                "<b>bold</b> <Nope/> <font size='14'>c</font>",
                "<b>bold</b> <Nope/> <font size='14'>c</font>",
            ),
            // A `<` with no `>` after it ends the scan (0x0051F252); what was expanded before it stays, it and the
            // rest are left.
            (
                "an unclosed `<` mid-text",
                &[],
                false,
                "<FirstName/> is < 3 of us",
                "Ana is < 3 of us",
            ),
            ("an unclosed `<` at the end", &[], false, "<FirstName/> <", "Ana <"),
            ("an unclosed tag", &[], false, "<LastName/", "<LastName/"),
            // The scan goes on one place after the tag's `<` (0x0051F2BD), so a tag inside an unknown tag is found in
            // its turn.
            ("a tag inside an open one", &[], false, "<a<FirstName/>", "<aAna"),
            (
                "tags after an open one",
                &[],
                false,
                "<x <LastName/> y <DogName/>",
                "<x Cousland y Rex",
            ),
            // The scan steps one place whatever replaced the tag (0x0051F2BD), so after a tag that became nothing the
            // character that followed it is not looked at: a `<` there opens no tag, a later one does.
            (
                "a tag right after an empty one",
                &[],
                true,
                "<DogName/><FirstName/>",
                "<FirstName/>",
            ),
            (
                "a tag a space after an empty one",
                &[],
                true,
                "<DogName/> <FirstName/>",
                " Ana",
            ),
            (
                "a third tag",
                &[],
                true,
                "<DogName/><FirstName/><LastName/>",
                "<FirstName/>Cousland",
            ),
            // The scan ends where its place reaches the text's length, read after each replacement (0x0051F2BA to
            // 0x0051F2C2), and does not start in an empty text (0x0051F208). 0x0051F410 sets the answer as a string
            // (type 5, 0x0051F4AC; SetFSCommandReturnValue 0x00518830 at 0x0051F4B8) even when the text came out
            // empty: nothing tests its length first.
            ("an empty tag alone", &[], true, "<DogName/>", ""),
            ("an empty tag at the end", &[], true, "Here, <DogName/>", "Here, "),
            ("an empty text", &[], false, "", ""),
            (
                "a row may empty the text before the scan",
                &[("<gone>", "")],
                false,
                "<gone>",
                "",
            ),
            // What is not a tag is not touched (0x0051F244), whatever its characters.
            (
                "no markup",
                &[("<emp>", "<b>")],
                false,
                "no markup > here / at all",
                "no markup > here / at all",
            ),
            (
                "non-ASCII",
                &[("<emp>", "<b>")],
                false,
                "é\u{1F600} <FirstName/> ñ\u{1F600}",
                "é\u{1F600} Ana ñ\u{1F600}",
            ),
            // 0x0051F410: the whole argument, decoded from UTF-8 (0x0090ED00, length -1), goes through
            // ReplaceDesignerTags (0x0051F48F → 0x0051F110): nothing is split off at a space or trimmed, so the rows
            // and the known tags are replaced all through it.
            (
                "the whole argument",
                &[("<emp>", "<b>"), ("<hero>", "<FirstName/>")],
                false,
                "  <emp>x</emp> and <hero> with <DogName/>  ",
                "  <b>x</emp> and Ana with Rex  ",
            ),
            // 0x0051F410: a text with nothing to replace comes back as it was, its non-ASCII characters whole (the
            // wide string sized by GetLength 0x0090EDA0 at 0x0051F44C and filled by DecodeString 0x0090ED00 at
            // 0x0051F485).
            (
                "a plain text",
                &[("<emp>", "<b>")],
                false,
                "Ça va, ß \u{1F600} > ok",
                "Ça va, ß \u{1F600} > ok",
            ),
            // 0x0051F410: a tag the engine does not know stays as it was (0x0051F110's write-back, 0x0051F294) while
            // the known tags beside it are expanded.
            (
                "unknown beside known",
                &[],
                false,
                "<Nope/> <FullName/> <font size='9'>",
                "<Nope/> Ana Cousland <font size='9'>",
            ),
            // ExpandDesignerTag (0x0051D620): the four name tags give the party's names (GetFirstNameString
            // 0x0062ECA0, GetLastNameString 0x0062ECB0, GetFullNameString 0x0062ECC0 first + space + last,
            // GetDogNameString 0x0062ED50).
            (
                "the names",
                &[],
                false,
                "<FirstName/>|<LastName/>|<FullName/>|<DogName/>",
                "Ana|Cousland|Ana Cousland|Rex",
            ),
        ];
        for (rule, rows, no_dog, text, answer) in cases {
            let mut t = named_tree();
            if no_dog {
                t.names.dog = String::new();
            }
            let rows: Vec<(String, String)> = rows.iter().map(|&(a, b)| (a.to_owned(), b.to_owned())).collect();
            assert_eq!(t.replace_designer_tags(text, &rows, |_| None), answer, "{rule}");
        }
        let mut t = named_tree();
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

    /// GetKeyText (0x00894710), each row a rule: (rule, the action's primary and secondary keys if mapped, tag,
    /// answer). Talk string 399143 (0x61727, pushed at 0x00894784) is "No key mapped", as a test's talk table gives it.
    #[test]
    fn get_key_text_0x00894710() {
        let cases = [
            // A primary key's text is the answer, a secondary bound beside it unread (the JNZ at 0x00894761 leaves
            // with the primary's string).
            (
                "the primary over the secondary",
                Some(("TogglePause", "Space", "P")),
                "<PauseKey/>",
                "Space",
            ),
            // An empty primary gives the secondary's text (the JNZ at 0x00894772).
            (
                "the secondary when the primary is empty",
                Some(("ToggleMap", "", "M")),
                "<AreaMapKey/>",
                "M",
            ),
            // Both slots empty give talk string 399143, "No key mapped" (0x00894784).
            (
                "both slots empty",
                Some(("ToggleJournal", "", "")),
                "<JournalKey/>",
                "No key mapped",
            ),
            // An action with no mapping yet is added with no keys by GetAction (AddAction 0x00894530 at 0x0089469D),
            // so it reads "No key mapped" too.
            ("an action never mapped", None, "<TacticsKey/>", "No key mapped"),
        ];
        let no_key_text = |id: u32| (id == 399_143).then(|| "No key mapped".to_owned());
        for (rule, keys, tag, answer) in cases {
            let mut t = named_tree();
            if let Some((action, primary, secondary)) = keys {
                t.keys
                    .insert(action.to_owned(), [primary.to_owned(), secondary.to_owned()]);
            }
            assert_eq!(t.replace_designer_tags(tag, &[], no_key_text), answer, "{rule}");
        }

        let mut t = named_tree();
        t.keys.insert("TogglePause".into(), ["Space".into(), "P".into()]);
        t.written.insert(
            "InputMappings.Mappings.TogglePause.PrimaryMappedKey".into(),
            String::new(),
        );
        assert_eq!(t.replace_designer_tags("<PauseKey/>", &[], no_key_text), "P");
        t.written.insert(
            "InputMappings.Mappings.TogglePause.SecondaryMappedKey".into(),
            "é".into(),
        );
        assert_eq!(t.replace_designer_tags("<PauseKey/>", &[], no_key_text), "é");
    }

    /// ExpandDesignerTag (0x0051D620): each mouse tag is one of a pair of talk strings, the first with the buttons as
    /// they are and the second where ClientOptions +0x350 swaps them (the `TEST BL,BL` of each case, e.g. 0x0051E2BD).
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

    /// ExpandDesignerTag (0x0051D620): a tag no case has is copied back as it is (0x0051E8C4). The case is picked by
    /// the CRC-32 of the tag's whole text (0x004C1150, Crc32Wide 0x004CA9A0 folding no case), brackets and slash
    /// included: another case, no slash or a space is not the tag.
    #[test]
    fn expand_designer_tag_0x0051d620_leaves_a_tag_it_does_not_know() {
        let mut t = named_tree();
        t.keys
            .insert("ToggleInventory".to_owned(), ["I".to_owned(), String::new()]);
        let words = |id: u32| Some(format!("#{id}"));
        for tag in [
            "<Nope/>",
            "<HeroName/>",
            "<b>",
            "</i>",
            "<DogNameKey/>",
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
}
