use crate::gui::tree::{Tree, tests_support::tree};

#[test]
fn fixed_list_counts_include_empty_bar_slots_and_distinct_container_counts() {
    let mut t = Tree::default();
    t.worldmap.pins.resize_with(1, Default::default);
    t.worldmap.before.resize_with(2, Default::default);
    t.worldmap.after.resize_with(3, Default::default);
    t.mapview.givers.resize_with(4, Default::default);
    t.mapview.destinations.resize_with(5, Default::default);
    t.mapview.notes.resize_with(6, Default::default);
    let picker = t.picker.get_or_insert_default();
    picker.locked = vec![7];
    picker.chosen = vec![7, 8];
    t.approvals.resize_with(1, Default::default);
    t.alerts.list.resize_with(2, Default::default);
    t.alerts.uber.resize_with(3, Default::default);
    t.pool_members.resize_with(5, Default::default);
    t.backpack_items.resize_with(1, Default::default);
    t.plot_items.resize_with(2, Default::default);
    let container = t.container.get_or_insert_default();
    container.inventory_count = 4;
    container.items.resize_with(3, Default::default);
    t.saves.files.resize_with(1, Default::default);
    t.saves.heroes.resize_with(2, Default::default);
    t.conversation
        .get_or_insert_default()
        .responses
        .resize_with(3, Default::default);

    for (path, expected) in [
        ("WorldMap.PrimaryMap.Locations", 1),
        ("WorldMap.PrimaryMap.TravelPathBeforeRandomEncounter", 2),
        ("WorldMap.PrimaryMap.TravelPathAfterRandomEncounter", 3),
        ("Journal.PlotGivers", 4),
        ("Journal.PlotDestinations", 5),
        ("MapNoteList.MapNotes", 6),
        ("PartyPicker.LockedPartyMembers", 1),
        ("PartyPicker.SelectedPartyMember", 4),
        ("Party.Members", 4),
        ("Party.Summons", 4),
        ("Party.Approval", 1),
        ("Party.Alerts", 2),
        ("Party.UberAlerts", 3),
        ("Party.PoolMembers", 5),
        ("GUIInventory.PartyBackpackView", 1),
        ("GUIInventory.PartyPlotItemsView", 2),
        ("Container.Inventory", 4),
        ("GUIInventory.ContainerView", 3),
        ("SaveLoad.SaveFileList", 1),
        ("SaveLoad.HeroList", 2),
        ("Conversation.Responses", 3),
    ] {
        assert_eq!(t.count(path), expected, "{path}");
    }
    t.container = None;
    assert_eq!(t.count("Container.Inventory"), 0);
    assert_eq!(t.count("GUIInventory.ContainerView"), 0);
}

/// Fixture: the title of a credits entry.
const FIXTURE_CREDIT_TITLE: &str = "An add-in";

/// The start menu counts `GameModePregame.CreditEntryNames` (GetNumMembers) and reads each entry's title (the list
/// at +0x9C, 0x0064D6ED); an index past the list reads nothing.
#[test]
fn the_credit_entry_names_are_the_entries_titles() {
    let mut tree = Tree::default();
    assert_eq!(tree.count("GameModePregame.CreditEntryNames"), 0);
    tree.credit_entries = vec![crate::gui::mode_effects::CreditEntry {
        title: FIXTURE_CREDIT_TITLE.into(),
        file_name: String::new(),
    }];
    assert_eq!(tree.count("GameModePregame.CreditEntryNames"), 1);
    assert_eq!(
        tree.get("GameModePregame.CreditEntryNames.0").as_deref(),
        Some(FIXTURE_CREDIT_TITLE)
    );
    assert_eq!(tree.get("GameModePregame.CreditEntryNames.1"), None);
}

#[test]
fn journal_pin_lists_reject_malformed_and_out_of_range_paths() {
    let mut tree = Tree::default();
    tree.mapview.givers.push(Default::default());
    tree.mapview.destinations.push(Default::default());
    for (list, field) in [("PlotGivers", "Name"), ("PlotDestinations", "Object.Name")] {
        let path = format!("Journal.{list}");
        assert_eq!(tree.get(&path).as_deref(), Some(""));
        assert_eq!(tree.get(&format!("{path}.0.{field}")).as_deref(), Some(""));
        for index in ["", "x", "-1", "1"] {
            assert_eq!(tree.get(&format!("{path}.{index}.{field}")), None);
        }
        assert_eq!(tree.get(&format!("{path}.0.Unknown")), None);
    }
    assert_eq!(tree.get("MapNoteList.Unknown").as_deref(), Some(""));
}

/// The journal's conversation history page (ConversationEntry.as) counts `Journal.Conversations` and each record's
/// `ConversationLines` (GetNumMembers) and reads each line's `Speaker`, `Line` and `Player`: the records the
/// journal keeps, newest first (`Journal::BeginConversationRecord` 0x006F4A40), each line's two string ids as the
/// unsigned ints they are and the player's flag as a bool (`ConversationLine::ConversationLine` 0x006ECFE0). A
/// record or line past the list reads nothing.
#[test]
fn the_journals_conversation_history_is_what_the_journal_keeps() {
    let mut journal = crate::world::plots::journal::Journal::default();
    journal.begin_conversation();
    journal.add_conversation_line(100_912, 12_194);
    journal.begin_conversation();
    journal.add_conversation_line(100_913, 12_200);
    journal.add_player_line(12_233);
    let mut tree = Tree::default();
    assert_eq!(tree.count("Journal.Conversations"), 0);
    tree.journal.conversations = journal.conversations;
    assert_eq!(tree.count("Journal.Conversations"), 2);
    assert_eq!(tree.count("Journal.Conversations.0.ConversationLines"), 2);
    assert_eq!(tree.count("Journal.Conversations.1.ConversationLines"), 1);
    assert_eq!(tree.count("Journal.Conversations.2.ConversationLines"), 0);
    let line =
        |n: usize, m: usize, field: &str| tree.get(&format!("Journal.Conversations.{n}.ConversationLines.{m}.{field}"));
    // The newest conversation first: its NPC line, then the reply taken.
    assert_eq!(line(0, 0, "Speaker").as_deref(), Some("100913"));
    assert_eq!(line(0, 0, "Line").as_deref(), Some("12200"));
    assert_eq!(line(0, 0, "Player").as_deref(), Some("0"));
    assert_eq!(line(0, 1, "Speaker").as_deref(), Some("0"));
    assert_eq!(line(0, 1, "Line").as_deref(), Some("12233"));
    assert_eq!(line(0, 1, "Player").as_deref(), Some("1"));
    assert_eq!(line(1, 0, "Line").as_deref(), Some("12194"));
    assert_eq!(line(1, 1, "Line"), None);
    assert_eq!(line(2, 0, "Line"), None);
    assert_eq!(line(0, 0, "NoSuchMember"), None);
}

/// The list's notice changes when a line is added, so the page rebuilds with it.
#[test]
fn the_conversation_historys_notice_changes_with_a_line() {
    let mut tree = Tree::default();
    tree.journal.conversations = vec![vec![[1, 2, 0]]];
    tree.file_lists();
    let before = tree.walk("Journal.Conversations");
    tree.journal.conversations[0].push([0, 3, 1]);
    tree.file_lists();
    assert_ne!(tree.walk("Journal.Conversations"), before);
}

/// The manager's `Scaleform` token object has `Platform` (L"PC", 0x00517BB3) and no `IsMac`:
/// `GuiExternal::GetValue` (0x0051EC60) finds nothing and answers null, not a string the options movie (SWF 8)
/// would read as true and hide its Full Screen box by (#497).
#[test]
fn get_value_0x0051ec60_scaleform_is_mac_is_null() {
    let tree = Tree::default();
    assert_eq!(tree.get("Scaleform.IsMac"), None);
    assert_eq!(tree.get("Scaleform.Platform").as_deref(), Some("PC"));
}

/// The content manager (`ContentManager::ContentManager` 0x004AE9B0) names no `DlcEnabled`, so
/// `GuiExternal::GetValue` (0x0051EC60) answers null for `ContentManager.DlcEnabled` whatever the install holds,
/// and the journal shows its available-content tab; the dirty counts it does name read 0 (#569).
#[test]
fn content_manager_0x004ae9b0_has_no_dlc_enabled() {
    let tree = Tree::default();
    assert_eq!(tree.get("ContentManager.DlcEnabled"), None);
    assert_eq!(tree.get("ContentManager.DirtyOfferCount").as_deref(), Some("0"));
    assert_eq!(tree.get("ContentManager.DirtyProgressCount").as_deref(), Some("0"));
}

/// The journal's available-content page (journal.gfx's PRCScrollWindow) reads the content manager's members through
/// the tree as `ContentManager::ContentManager` (0x004AE9B0) and `UpdateInstalledContentList` (0x004B0120) make
/// them: its three groups open, the wallet -2, `GetNumMembers` of the installed list its entries and an entry's
/// `Status`; a group the movie folds (PRCGroup's `SetValue`) reads as written.
#[test]
fn the_journals_content_page_reads_the_content_manager() {
    let mut tree = Tree::default();
    assert_eq!(
        tree.get("ContentManager.JournalEnabledListVisible").as_deref(),
        Some("1")
    );
    assert_eq!(tree.get("ContentManager.WalletBalance").as_deref(), Some("-2"));
    assert_eq!(tree.count("ContentManager.PRCInstalledContentList"), 0);
    tree.content
        .update_installed_content_list(&[paragon_formats::addins::AddInRecord {
            uid: "DAO_PRC_CP_1".into(),
            title: "The King's Armor".into(),
            enabled: true,
            ..Default::default()
        }]);
    assert_eq!(tree.count("ContentManager.PRCInstalledContentList"), 1);
    assert_eq!(tree.count("ContentManager.PRCOffersList"), 0);
    assert_eq!(
        tree.get("ContentManager.PRCInstalledContentList.0.Status").as_deref(),
        Some("1")
    );
    assert_eq!(
        tree.get("ContentManager.PRCInstalledContentList.0.Name").as_deref(),
        Some("The King's Armor")
    );
    assert!(tree.set_attribute("ContentManager.JournalEnabledListVisible", "0"));
    assert_eq!(
        tree.get("ContentManager.JournalEnabledListVisible").as_deref(),
        Some("0")
    );
}

/// `GUIBookback::GUIBookback` (0x007178B0) registers itself as the token "GUIBookback" (0x007179C8) and names its
/// two attributes "ShowContents" (+0xC0, 0x00717A3F) and "ShowBlack" (+0xD0, 0x00717A9E): each name reads its own
/// value, 0 or 1, and a name it did not give reads nothing. `GUIBookback::SetShowContents` (0x00716A20) and
/// `SetShowBlack` (0x00716A00) set the attribute the movie reads: 1 after true and 0 after false, the other not
/// moved by it.
#[test]
fn gui_bookback_0x007178b0_names_show_contents_and_show_black() {
    let mut tree = Tree::default();
    let read = |tree: &Tree| (tree.get("GUIBookback.ShowContents"), tree.get("GUIBookback.ShowBlack"));
    let flags = |contents: &str, black: &str| (Some(contents.to_owned()), Some(black.to_owned()));
    assert_eq!(read(&tree), flags("0", "0"));
    tree.bookback.show_contents = true;
    assert_eq!(read(&tree), flags("1", "0"));
    tree.bookback.show_contents = false;
    assert_eq!(read(&tree), flags("0", "0"));
    tree.bookback.show_black = true;
    assert_eq!(read(&tree), flags("0", "1"));
    tree.bookback.show_black = false;
    assert_eq!(read(&tree), flags("0", "0"));
    assert_eq!(tree.get("GUIBookback.Filename"), None);
    assert_eq!(tree.get("GUIBookback.BookBack"), None);
}

/// `GUIJournal`'s constructor (0x007083F0) registers the object as "GUIJournal" (0xB15DB8, `SetObject` 0x005C6650):
/// its members are read under that name, the new scene's as it made them.
#[test]
fn gui_journal_0x007083f0_is_reached_as_gui_journal() {
    let mut tree = Tree::default();
    assert_eq!(tree.get("GUIJournal.NotificationQuest").as_deref(), Some(""));
    assert_eq!(tree.get("GUIJournal.LastSelectedCodexGroup").as_deref(), Some("0"));
    assert_eq!(tree.get("GUIJournal.NotificationOpenPRCTab").as_deref(), Some("0"));
    tree.journal_scene.go_to_codex("c".into());
    assert_eq!(tree.get("GUIJournal.NotificationCodex").as_deref(), Some("c"));
}

/// `GUIMain::GUIMain` (0x00733320) makes its one attribute, MinimapDistance, from the float
/// s_defaultMinimapDistance (0x00B1A72C, 36.0, 0x007333D4) and files it under that name (0x00733480): read before
/// any write, it is 36; no other name under GUIMain is made. The attribute keeps its own value (an
/// `Attribute<float, …, InternalStorage>`, 0x005DDB90): a write to it is what is read after.
#[test]
fn gui_main_0x00733320_minimap_distance_starts_at_its_default() {
    let mut t = Tree::default();
    assert_eq!(t.get("GUIMain.MinimapDistance").as_deref(), Some("36"));
    assert_eq!(t.get("GUIMain.minimapdistance"), None);
    assert_eq!(t.get("GUIMain.MinimapZoom"), None);
    assert!(t.set_attribute("GUIMain.MinimapDistance", "50"));
    assert_eq!(t.get("GUIMain.MinimapDistance").as_deref(), Some("50"));
}

/// `GUISystem::GUISystem` 0x00524240 files in the GUI node `TestString` (0x005244B1-0x00524500), made from
/// "Default" (0x00AE75C0, 0x005242CB); `TestInt` (+0xAC) and `TestInt2` (+0xBC), both made from 0 (0x00524316,
/// 0x0052432A); `DebugDirtyTokenObservers` (+0x124), `DebugMoviesUnderMouse` (+0xE0) and `TestBool` (+0xCC), each
/// made from a clear byte (0x005243A2, 0x00524358, 0x0052433E). A write to one is what is read after, the others as
/// they were.
#[test]
fn gui_system_0x00524240_files_its_test_and_debug_attributes() {
    let made = [
        ("GUI.TestString", "Default", "7"),
        ("GUI.TestInt", "0", "7"),
        ("GUI.TestInt2", "0", "7"),
        ("GUI.DebugDirtyTokenObservers", "0", "1"),
        ("GUI.DebugMoviesUnderMouse", "0", "1"),
        ("GUI.TestBool", "0", "1"),
    ];
    for (written, _, next) in made {
        let mut t = tree();
        assert!(t.set_attribute(written, next));
        for (path, value, _) in made {
            let value = if path == written { next } else { value };
            assert_eq!(t.get(path).as_deref(), Some(value), "{path} after a write to {written}");
        }
    }
    for (path, value, _) in made {
        assert_eq!(tree().get(path).as_deref(), Some(value), "{path}");
    }
}

#[test]
fn the_secondary_map_enables_the_toggle_and_names_its_type() {
    // `Attribute<MapObject*, PointerMemberLookup>` (vftable 0x00B15494): `"0"` when NULL, non-zero integer string when
    // set, plus its `.Type` child.
    let mut t = tree();
    t.worldmap.kind = 2;
    assert_eq!(t.get("WorldMap.SecondaryMap").as_deref(), Some("0"));
    assert_eq!(t.get("WorldMap.SecondaryMap.Type"), None);
    t.worldmap.other = Some(1);
    assert_eq!(t.get("WorldMap.SecondaryMap").as_deref(), Some("1"));
    assert_eq!(t.get("WorldMap.SecondaryMap.Type").as_deref(), Some("1"));
    assert_eq!(t.get("WorldMap.PrimaryMap.Type").as_deref(), Some("2"));
}

#[test]
fn the_options_are_read_by_the_movies_paths() {
    let mut t = tree();
    t.options.set("GameOptions.DifficultyLevel", "2");
    assert_eq!(t.get("ClientOptions.GameOptions.DifficultyLevel").as_deref(), Some("2"));
    // The resolution list is counted and read by index; the index says which is the current.
    let n = t.count("ClientOptions.ScreenResList");
    assert!(n > 2);
    assert!(t.get(&format!("ClientOptions.ScreenResList.{}", n - 1)).is_some());
    assert!(t.get("ClientOptions.ScreenResIndex").is_some());
}

/// The Controls tab's paths (`GroupedInputs`' attributes, registered by its constructor 0x00894140): `Description`,
/// `RemappingPrimary` and `RemappingSecondary` as the remap left them (`EnableKeyRemappingMessage` 0x008947F0), and
/// `RemappingError`; the ini's `Shift + ` form of a key reads as keymap.gda's does.
#[test]
fn the_controls_tab_reads_the_remap() {
    use crate::input::bindings::{ActionKeys, RemapMessage, Remapping};
    use crate::input::tables::Action;
    let mut t = tree();
    t.key_descriptions
        .insert("ToggleJournal".to_owned(), "Toggle Journal".to_owned());
    assert_eq!(
        t.get("InputMappings.Mappings.ToggleJournal.Description").as_deref(),
        Some("Toggle Journal")
    );
    let primary = "InputMappings.Mappings.ToggleJournal.RemappingPrimary";
    let secondary = "InputMappings.Mappings.ToggleJournal.RemappingSecondary";
    assert_eq!(t.get(secondary).as_deref(), Some("0"));
    let mut remap = Remapping::default();
    remap.handle(
        RemapMessage::Enable {
            action: Action::ToggleJournal,
            slot: 1,
        },
        &mut ActionKeys::default(),
    );
    t.remapping = remap;
    assert_eq!(t.get(secondary).as_deref(), Some("1"));
    assert_eq!(t.get(primary).as_deref(), Some("0"));
    t.remapping_error = "Key remapped".to_owned();
    assert_eq!(t.get("InputMappings.RemappingError").as_deref(), Some("Key remapped"));
}

/// `SetPerformActionKeys` (0x006E2FD0) binds `PerformPrimaryAction` and `PerformSecondaryAction` through
/// `GroupedInputs::SetKey` (0x00893A40) and `InputWord::ToDisplayText` (0x00881090), so placeable-tooltip paths read
/// the published localized/swapped labels in `Tree::keys` rather than fixed English literals (#474).
#[test]
fn perform_action_mapped_keys_read_published_display_text() {
    use crate::input::bindings::ActionKeys;
    use crate::input::tables::{Action, KeyRecords, SHIFT_PREFIX_TEXT};

    let keys = ActionKeys::load(Vec::new(), None);
    let records = KeyRecords::build(|row| Some(row as u32));
    // Worksheet 0x10B rows: 1000 = Mouse::Button_Left, 1001 = Mouse::Button_Right.
    let localized = |id: u32| match id {
        1000 => Some("Linksklick".to_owned()),
        1001 => Some("Rechtsklick".to_owned()),
        SHIFT_PREFIX_TEXT => Some("Umschalt + ".to_owned()),
        _ => None,
    };

    let mut t = tree();
    assert_eq!(
        t.get("InputMappings.Mappings.PerformPrimaryAction.PrimaryMappedKey")
            .as_deref(),
        Some("")
    );
    assert_eq!(
        t.get("InputMappings.Mappings.PerformSecondaryAction.PrimaryMappedKey")
            .as_deref(),
        Some("")
    );

    for (swapped, primary, secondary) in [
        (false, "Rechtsklick", "Umschalt + Rechtsklick"),
        (true, "Linksklick", "Umschalt + Linksklick"),
    ] {
        for action in [Action::PerformPrimaryAction, Action::PerformSecondaryAction] {
            let labels = [
                keys.get(action, 0).display_text(&records, swapped, localized),
                keys.get(action, 1).display_text(&records, swapped, localized),
            ];
            t.keys.insert(action.name().to_owned(), labels);
        }
        assert_eq!(
            t.get("InputMappings.Mappings.PerformPrimaryAction.PrimaryMappedKey")
                .as_deref(),
            Some(primary),
            "swapped={swapped}"
        );
        assert_eq!(
            t.get("InputMappings.Mappings.PerformSecondaryAction.PrimaryMappedKey")
                .as_deref(),
            Some(secondary),
            "swapped={swapped}"
        );
        assert_eq!(
            t.get("InputMappings.Mappings.PerformPrimaryAction.SecondaryMappedKey")
                .as_deref(),
            Some(""),
            "swapped={swapped}"
        );
    }
}

/// `GUIPopupLayer::GUIPopupLayer` (0x00709C30) sets the layer under its GUIPopupLayer token (0x0070A045): its
/// attributes answer by that path, not by the scene's own name.
#[test]
fn the_popup_layers_attributes_answer_under_its_token() {
    let t = tree();
    for (name, value) in crate::gui::panels::popup::ATTRIBUTES {
        assert_eq!(
            t.get(&format!("GUIPopupLayer.{name}")).as_deref(),
            Some(value),
            "{name}"
        );
    }
    assert_eq!(t.get("PopupLayer.DialogBoxText"), None);
    assert_eq!(t.get("GUIPopupLayer.NoSuch"), None);
}

/// `SaveLoadProxy::SaveLoadProxy` (0x006D2230) registers CurrentHero (+0xBC) and CurrentHeroDir (+0xE4); both
/// answer the chosen hero's folder.
#[test]
fn save_load_proxy_0x006d2230_answers_the_current_hero_and_its_folder() {
    /// Fixture: a character folder.
    const FOLDER: &str = "Surana";
    let mut t = tree();
    t.saves.hero = FOLDER.into();
    assert_eq!(t.get("SaveLoad.CurrentHero").as_deref(), Some(FOLDER));
    assert_eq!(t.get("SaveLoad.CurrentHeroDir").as_deref(), Some(FOLDER));
}

/// `ResetForPregame` (0x006D0720): the movie's `SaveLoad.CurrentHero` reads the first hero's Name (HeroInfo +0x70,
/// 0x006D0824) and `SaveLoad.CurrentHeroDir` its folder (+0x98, 0x006D086F).
#[test]
fn reset_for_pregame_0x006d0720_current_hero_reads_the_name_and_dir_the_folder() {
    let mut t = tree();
    t.saves.heroes = vec![crate::gui::views::HeroEntry {
        name: "Lyna: the Dalish".into(),
        folder: "Lyna_ the Dalish".into(),
        ..Default::default()
    }];
    t.saves.reset_for_pregame();
    assert_eq!(t.get("SaveLoad.CurrentHero").as_deref(), Some("Lyna: the Dalish"));
    assert_eq!(t.get("SaveLoad.CurrentHeroDir").as_deref(), Some("Lyna_ the Dalish"));
}

/// `SaveLoadProxy::SetFlag_0x170` (0x006CBA90): ImportItemIssues, the attribute the constructor (0x006D2230)
/// registers by that name at 0x006D26CF, false at first (0x006D23C9), reads what the setter stored once it tells
/// the observers (slot +0x24 at 0x006CBAAB).
#[test]
fn save_load_proxy_set_flag_0x170_0x006cba90_the_movie_reads_import_item_issues() {
    let mut t = tree();
    assert_eq!(t.get("SaveLoad.ImportItemIssues").as_deref(), Some("0"));
    t.saves.set_flag_0x170(true);
    assert_eq!(t.get("SaveLoad.ImportItemIssues").as_deref(), Some("1"));
    t.saves.set_flag_0x170(false);
    assert_eq!(t.get("SaveLoad.ImportItemIssues").as_deref(), Some("0"));
}

/// `GUI.GuiHighlights.<n>` is the gui's array of `HighlightInfo` (0x00613B40 makes 0x20; ctor 0x0060E840 names its
/// members `Highlight` and `HighlightArg`): the movie reads what `SetGuiHighlight` (0x0060EA60) wrote, false and 0
/// for a slot not on, and no member past the last slot.
#[test]
fn dragon_age_gui_system_set_gui_highlight_0x0060ea60_the_movie_reads_each_slot() {
    let mut t = tree();
    assert_eq!(t.get("GUI.GuiHighlights.5.Highlight").as_deref(), Some("0"));
    assert_eq!(t.get("GUI.GuiHighlights.5.HighlightArg").as_deref(), Some("0"));
    t.gui_highlights[5] = Some(3);
    let last = crate::gui::GUI_HIGHLIGHTS - 1;
    t.gui_highlights[last] = Some(0);
    assert_eq!(t.get("GUI.GuiHighlights.5.Highlight").as_deref(), Some("1"));
    assert_eq!(t.get("GUI.GuiHighlights.5.HighlightArg").as_deref(), Some("3"));
    assert_eq!(
        t.get(&format!("GUI.GuiHighlights.{last}.Highlight")).as_deref(),
        Some("1")
    );
    assert_eq!(
        t.get(&format!("GUI.GuiHighlights.{last}.HighlightArg")).as_deref(),
        Some("0")
    );
    let past = crate::gui::GUI_HIGHLIGHTS;
    assert_eq!(t.get(&format!("GUI.GuiHighlights.{past}.Highlight")), None);
}

/// `DragonAgeGUISystem::DragonAgeGUISystem` 0x00613B40: `SelectedBookPage` (+0x138) is made from -1 (0x00613B99);
/// `MinimapOpen` (+0x148) from a byte of 1 (0x00613BCD); `TooltipText` (+0x16C) from an empty string
/// (0x00613BFF-0x00613C13); `Dragging` (+0x194, 0x00613C34), `ShowRawFormattingTags` (+0x238, 0x00613D16),
/// `QuickbarXMax` (+0x258, 0x00613D3E) and `ShowBookBack` (+0x268, 0x00613D52) clear. 0x00614C0C (resize to 0x20)
/// and the fill loop to 0x00614C74: [`crate::gui::GUI_HIGHLIGHTS`] slots, each a fresh `HighlightInfo`: off, its
/// argument 0; no slot past them.
#[test]
fn dragon_age_gui_system_0x00613b40_makes_its_attributes() {
    let t = Tree::default();
    for (path, value) in [
        ("GUI.SelectedBookPage", "-1"),
        ("GUI.MinimapOpen", "1"),
        ("GUI.TooltipText", ""),
        ("GUI.Dragging", "0"),
        ("GUI.ShowRawFormattingTags", "0"),
        ("GUI.QuickbarXMax", "0"),
        ("GUI.ShowBookBack", "0"),
    ] {
        assert_eq!(t.get(path).as_deref(), Some(value), "{path}");
    }
    assert_eq!(t.gui_highlights.len(), crate::gui::GUI_HIGHLIGHTS);
    for n in 0..crate::gui::GUI_HIGHLIGHTS {
        assert_eq!(t.get(&format!("GUI.GuiHighlights.{n}.Highlight")).as_deref(), Some("0"));
        assert_eq!(
            t.get(&format!("GUI.GuiHighlights.{n}.HighlightArg")).as_deref(),
            Some("0")
        );
    }
    let past = crate::gui::GUI_HIGHLIGHTS;
    assert_eq!(t.get(&format!("GUI.GuiHighlights.{past}.Highlight")), None);
}

#[test]
fn client_paused_and_user_paused_tokens_follow_set_paused() {
    let mut t = Tree::default();
    assert_eq!(t.get("Client.Paused").as_deref(), Some("0"));
    assert_eq!(t.get("Client.UserPaused").as_deref(), Some("0"));

    let mut w = crate::world::World::default();
    assert!(!w.paused());
    assert!(!w.user_paused());

    assert!(w.set_paused(true, true));
    t.paused = w.paused();
    t.user_paused = w.user_paused();
    assert_eq!(t.get("Client.Paused").as_deref(), Some("1"));
    assert_eq!(t.get("Client.UserPaused").as_deref(), Some("1"));

    assert!(w.set_paused(false, true));
    t.paused = w.paused();
    t.user_paused = w.user_paused();
    assert_eq!(t.get("Client.Paused").as_deref(), Some("0"));
    assert_eq!(t.get("Client.UserPaused").as_deref(), Some("1"));

    assert!(w.set_paused(true, false));
    t.paused = w.paused();
    t.user_paused = w.user_paused();
    assert_eq!(t.get("Client.Paused").as_deref(), Some("1"));
    assert_eq!(t.get("Client.UserPaused").as_deref(), Some("0"));
}

#[test]
fn party_survival_skill_and_map_creature_objects_tokens() {
    use crate::gui::panels::map::MapCreatureInfo;
    let mut t = Tree::default();
    assert_eq!(t.get("Party.SurvivalSkill").as_deref(), Some("0"));
    t.survival_skill = 3;
    assert_eq!(t.get("Party.SurvivalSkill").as_deref(), Some("3"));

    t.mapview.creatures.insert(
        42,
        MapCreatureInfo {
            in_party: false,
            name: "Hurlock Alpha".into(),
            race_name: "Darkspawn".into(),
            level: 9,
            rank: 4,
        },
    );
    assert_eq!(t.get("Objects.42.IsInParty").as_deref(), Some("0"));
    assert_eq!(t.get("Objects.42.Name").as_deref(), Some("Hurlock Alpha"));
    assert_eq!(t.get("Objects.42.Stats.RaceName").as_deref(), Some("Darkspawn"));
    assert_eq!(t.get("Objects.42.Attributes.15.Total").as_deref(), Some("9"));
    assert_eq!(t.get("Objects.42.Rank").as_deref(), Some("4"));
}

#[test]
fn game_mode_explore_pending_target_tokens_match_tooltips_contract() {
    use crate::gui::panels::map::{PendingTarget, PendingTargetKind};
    let mut t = Tree::default();
    assert_eq!(t.get("GameModeExplore.PendingTargetID").as_deref(), Some("4294967295"));
    assert_eq!(t.get("GameModeExplore.PendingTargetID.IsCreature"), None);
    assert_eq!(t.get("GameModeExplore.PendingTargetID.IsPlaceable"), None);

    t.mapview.pending_target = Some(PendingTarget {
        id: 77,
        kind: PendingTargetKind::Creature,
    });
    assert_eq!(t.get("GameModeExplore.PendingTargetID").as_deref(), Some("77"));
    assert_eq!(
        t.get("GameModeExplore.PendingTargetID.IsCreature").as_deref(),
        Some("1")
    );
    assert_eq!(t.get("GameModeExplore.PendingTargetID.IsPlaceable"), None);

    t.mapview.pending_target = Some(PendingTarget {
        id: 88,
        kind: PendingTargetKind::Placeable {
            name: "Chest".into(),
            primary_action: "Open".into(),
            secondary_action: "Examine".into(),
        },
    });
    assert_eq!(t.get("GameModeExplore.PendingTargetID").as_deref(), Some("88"));
    assert_eq!(t.get("GameModeExplore.PendingTargetID.IsCreature"), None);
    assert_eq!(
        t.get("GameModeExplore.PendingTargetID.IsPlaceable").as_deref(),
        Some("1")
    );
    assert_eq!(
        t.get("GameModeExplore.PendingTargetID.PlaceableName").as_deref(),
        Some("Chest")
    );
    assert_eq!(
        t.get("GameModeExplore.PendingTargetID.PrimaryAction").as_deref(),
        Some("Open")
    );
    assert_eq!(
        t.get("GameModeExplore.PendingTargetID.SecondaryAction").as_deref(),
        Some("Examine")
    );
}

#[test]
fn online_features_login_tokens_stripped_and_prc_content_manager_opens_over_start_menu() {
    let mut t = Tree::default();
    assert_eq!(t.get("OnlineFeatures.LoggedIn"), None);
    assert_eq!(t.get("OnlineFeatures.AccountName"), None);

    t.front_end = 0; // START_MENU
    assert!(!t.screen_open("prccontentmanager"));
    assert!(t.handle_message_push_gui_screen_message("PRCContentManager"));
    assert!(t.screen_open("prccontentmanager"));
}

/// `GUI.SelectedChar.EffectList` counts effects on `Tree::screens_member()`, including controlled summons.
#[test]
fn selected_char_effect_list_counts_controlled_summon_effects() {
    use crate::gui::views::{EffectIcon, Member};

    let mut t = Tree {
        last_controlled: 99,
        selected: usize::MAX,
        ..Tree::default()
    };
    t.summons[0] = Some(Member {
        id: 99,
        effects: vec![EffectIcon::default(), EffectIcon::default()],
        ..Member::default()
    });
    assert_eq!(t.count("GUI.SelectedChar.EffectList"), 2);
    assert_eq!(t.count("SelectedChar.EffectList"), 2);
}

/// `Objects.<id>.*` returns `None` for unknown IDs, resolves creatures across summons/pool/outsider, and formats
/// attributes via `member_attribute` (`Current`, `Total`, `Base`, `Modifier` as floats rather than truncated ints).
#[test]
fn objects_path_resolves_all_creatures_formats_attributes_and_rejects_unknown_ids() {
    use crate::gui::views::Member;

    let mut t = Tree::default();
    assert_eq!(t.get("Objects.9999.Name"), None);
    assert_eq!(t.get("Objects.9999.IsInParty"), None);
    assert_eq!(t.get("Objects.9999.Attributes.15.Total"), None);

    let mut summon = Member {
        id: 71,
        name: "Blight Wolf".into(),
        race_name: "Animal".into(),
        ..Member::default()
    };
    summon.attributes.insert(2, (42.5, 50.25));
    summon.bases.insert(2, (40.0, 10.25));
    t.summons[0] = Some(summon);

    assert_eq!(t.get("Objects.71.IsInParty").as_deref(), Some("1"));
    assert_eq!(t.get("Objects.71.Name").as_deref(), Some("Blight Wolf"));
    assert_eq!(t.get("Objects.71.Stats.RaceName").as_deref(), Some("Animal"));
    assert_eq!(t.get("Objects.71.Attributes.2.Current").as_deref(), Some("42.5"));
    assert_eq!(t.get("Objects.71.Attributes.2.Total").as_deref(), Some("50.25"));
    assert_eq!(t.get("Objects.71.Attributes.2.Base").as_deref(), Some("40"));
    assert_eq!(t.get("Objects.71.Attributes.2.Modifier").as_deref(), Some("10.25"));
    assert_eq!(t.get("Objects.71.Attributes.2.InvalidField"), None);

    t.outsider = Some(Member {
        id: 82,
        name: "Sten".into(),
        race_name: "Qunari".into(),
        ..Member::default()
    });
    assert_eq!(t.get("Objects.82.IsInParty").as_deref(), Some("0"));
    assert_eq!(t.get("Objects.82.Name").as_deref(), Some("Sten"));
}

/// `CClientExoApp::Initialize` (0x005DB7F0) registers `Objects` over every `CGameObject`, `CCObject::CCObject`
/// registers `Name`, and `CCItem::RegisterDataTree` (0x007546F0) registers `Icon`: `ActionPicker.as` reads
/// `Objects.<itemId>.Name` and `Objects.<itemId>.Icon` for items listed by `ListTacticItems`.
#[test]
fn objects_path_resolves_tactic_item_name_and_icon() {
    use crate::gui::views::ItemView;

    let mut t = Tree::default();
    assert_eq!(t.get("Objects.501.Name"), None);
    assert_eq!(t.get("Objects.501.Icon"), None);

    t.object_items.push(ItemView {
        id: 501,
        name: "Lesser Health Poultice".into(),
        icon: "ico_potion_hp_small".into(),
        ..ItemView::default()
    });

    assert_eq!(t.get("Objects.501.Name").as_deref(), Some("Lesser Health Poultice"));
    assert_eq!(t.get("Objects.501.Icon").as_deref(), Some("ico_potion_hp_small"));
    assert_eq!(t.get("Objects.501.NoSuchField"), None);
    assert_eq!(t.get("Objects.502.Name"), None);
}
