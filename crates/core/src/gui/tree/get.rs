//! The path walk: a path's text and a list's count, by the root the path starts with. The exe's tree is a map of roots
//! by name (`SmartData::TokenManager`, 0x005C7470), each root the object that filed it, walked a segment at a time
//! (`ResolvePath` 0x005C6C80). Here each root's object is answered by the file of the screen or the class it belongs to
//! (the panels under gui/panels/); this file holds the roots no screen owns: the GUI system's own attributes (`GUI`), the
//! game mode's, the client's and a few scenes' constants.

use crate::gui::tree::NO_BOOK_PAGE;
use crate::gui::tree::Tree;
use crate::gui::tree::version_string;
use crate::gui::views::ChainView;
use crate::gui::views::ItemView;

impl Tree {
    /// A path's text, or none where the tree has nothing there.
    pub fn get(&self, path: &str) -> Option<String> {
        // What the interface itself wrote (`SetValue`) is the attribute's value from then on.
        if let Some(v) = self.written.get(path) {
            return Some(v.clone());
        }
        // The screens whose creature or lists stand under another root's name while they are up.
        if let Some(v) = crate::gui::panels::abilities::get(self, path) {
            return Some(v);
        }
        if let Some(v) = crate::gui::panels::upgrade::get(self, path) {
            return v;
        }
        if let Some(v) = crate::gui::panels::army::get(self.army.as_ref(), path) {
            return v;
        }
        if let Some(v) = crate::gui::panels::fademap::get(self, path) {
            return v;
        }
        if let Some(v) = self.level_up_creature_path(path) {
            return v;
        }
        if let Some(v) = self.creation_creature_path(path) {
            return v;
        }
        let parts: Vec<&str> = path.split('.').collect();
        let (root, rest) = parts.split_first()?;
        if let Some(v) = self.map_path(root, rest) {
            return v;
        }
        match *root {
            "GUI" => self.gui_path(rest),
            "SelectedChar" => self.selected_member(rest),
            "Party" => self.party_path(rest),
            "Objects" => self.objects_path(rest),
            "Journal" if rest.first() == Some(&"ChanterBoard") => {
                crate::gui::panels::chanters::get(self.chanters.as_ref()?, &rest[1..])
            }
            "Journal" => self.journal_path(rest),
            "GUIJournal" => self.journal_scene.get(rest),
            "WorldMap" => self.world_map_path(rest),
            "GUIInventory" => self.inventory_path(rest),
            "Container" => self.container_path(rest),
            "Store" => crate::gui::panels::store::store_path(self.store.as_ref(), rest),
            "GUIStore" => crate::gui::panels::store::scene_path(self.store.as_ref(), &self.backpack_items, rest),
            "GUICrafting" => crate::gui::panels::crafting::get(&self.crafting, rest),
            "PartyPicker" => self.picker.as_ref()?.get(rest),
            "SaveLoad" => self.save_load_path(rest),
            "ClientOptions" => self.client_options_path(rest),
            "InputMappings" => self.input_mappings_path(rest),
            "GUICharGen" => self.chargen_scene_path(rest),
            "Paperdoll" => self.paperdoll_path(rest),
            "Conversation" => self.conversation_path(rest),
            "Cutscene" => self.cutscene_path(rest),
            "Tutorials" => crate::gui::panels::tutorials::get(&self.tutorials, rest),
            "GUICharacterRecord" if rest == ["GameCompletionPercentage"] => Some(self.completion.to_string()),
            "GUIDeath" if rest == ["DeathHint"] => Some(self.death_hint.clone()),
            "GUILoading" if rest == ["LoadingText"] => Some(if self.loading_text.is_empty() {
                " ".into()
            } else {
                self.loading_text.clone()
            }),
            // The item split's stack (`GUIPopupLayer.ItemStack` is the item's id, which the store's Popups.ShowItemSplitDialog
            // writes): its cost, trade state and icon, for the sale's value.
            "GUIPopupLayer" => match rest {
                ["ItemStack", field @ ..] if !field.is_empty() => {
                    let id = self.written.get("GUIPopupLayer.ItemStack")?.parse().ok()?;
                    self.item(id)?.field(field)
                }
                // Not yet written: as ResetPopup (0x00708C70) leaves it (popup.rs).
                [name] => crate::gui::panels::popup::unset(name),
                _ => None,
            },
            // Not yet written: as the scene's constructor (0x00720460) makes them (examine.rs).
            "GUIItemExamine" => match rest {
                [name] => crate::gui::system::gui_item_examine(name),
                _ => None,
            },
            "GUIBookback" => match rest {
                ["ShowBlack"] => Some(u8::from(self.bookback.show_black).to_string()),
                ["ShowContents"] => Some(u8::from(self.bookback.show_contents).to_string()),
                _ => None,
            },
            "GameModeController" => match rest {
                ["CurrentGameMode"] => Some((self.game_mode as i32).to_string()),
                _ => None,
            },
            "GameMode" => match rest {
                ["CloseSceneCompletely"] => Some("1".into()),
                // The start menu's buttons are shown at once (the movie waits on this; nothing else is loading under
                // it), and its module list (Other Campaigns) is empty: the add-ins' campaigns are not played.
                ["ShowStartMenuContents"] => Some("1".into()),
                _ => None,
            },
            // The titles of the credits' entries (`GameModePregame`'s CreditEntryNames, the list of string attributes at
            // +0x9C registered at 0x0064D6ED), which the start menu's module list shows.
            "GameModePregame" => match rest {
                ["CreditEntryNames", n] => n
                    .parse::<usize>()
                    .ok()
                    .and_then(|n| self.credit_entries.get(n))
                    .map(|e| e.title.clone()),
                _ => None,
            },
            "GUICredits" => match rest {
                ["CreditsText"] => self.credits_text.as_ref().map(|c| c.0.clone()),
                ["CreditsNewlines"] => self.credits_text.as_ref().map(|c| c.1.to_string()),
                _ => None,
            },
            "Client" if rest == ["VersionString"] => Some(version_string()),
            // The content manager's attributes (`ContentManager::ContentManager` 0x004AE9B0, panels/content.rs). It names
            // no `DlcEnabled`, nor does anything else in the exe (no such string in it): `GuiExternal::GetValue`
            // (0x0051EC60) finds nothing and answers null, which the journal's NavIco6_init (Journal.as) tests
            // `!= false`, so it shows its fifth tab, the available content, whatever the install holds (a string "0"
            // equals false in ActionScript and hid it, #569).
            "ContentManager" => self.content.get(rest),
            // The manager's `Scaleform` token object holds two attributes, `EnableDebugMovie` (+0x190) and `Platform` (+0x1A0,
            // L"PC" stored at 0x00517BB3; DAOLib dev/GUI.md): no `IsMac`, so `GuiExternal::GetValue` (0x0051EC60) finds
            // nothing for `Scaleform.IsMac` and answers null, false to the movies (a string "0" is true in a SWF 7 or later
            // movie, and hid the options' Full Screen box, #497).
            "Scaleform" => match rest {
                ["Platform"] => Some("PC".into()),
                _ => None,
            },
            "DebugOptions" => Some("0".into()),
            // Online features are the game's own servers': Paragon is offline, so the login widget offers the log in it shows
            // a profile that has not logged in.
            "OnlineFeatures" => match rest {
                ["LoggedIn"] => Some("0".into()),
                ["AccountName"] => Some(String::new()),
                _ => None,
            },
            _ => None,
        }
    }

    /// A path below `GUI`, the GUI system's own attributes (`DragonAgeGUISystem`'s constructor 0x00613B40 files eleven,
    /// `GUISystem`'s 0x00524240 six), the screens' creature among them.
    fn gui_path(&self, rest: &[&str]) -> Option<String> {
        match rest {
            ["SelectedChar", tail @ ..] => self.selected_member(tail),
            // [`NO_BOOK_PAGE`], the value a book screen also writes back as it finishes (characterrecord.gfx's FinishScene).
            // 0 is the character record's scene (`GUI_CHARACTER_RECORD`): navbar.gfx's NavButton selects the button whose
            // scene is the page, so 0 lit its first button.
            ["SelectedBookPage"] => Some(NO_BOOK_PAGE.to_string()),
            // Open: the constructor (0x00613B40) builds `MinimapOpen` (+0x148) from a byte set to 1 (0x00613BCD).
            ["MinimapOpen"] => Some("1".into()),
            // The tooltip's text, a string the GUI keeps that the movies write: blank until one does (the GUI system's
            // constructor makes the attribute at +0x16C from an empty string, 0x00613C04 to 0x00613C13; the blank reaches
            // the movie as the empty string, player.rs, #162).
            ["TooltipText"] => Some(String::new()),
            // `GUI::GUISystem::GUISystem` 0x00524240 files six of its attributes in the same GUI node by name (slots 0xC
            // and 0x14 of the node at +0x1C, 0x0052442E to 0x0052461D), each as it makes it: the two debug switches clear
            // (+0x124 at 0x005243A2, +0xE0 at 0x00524358), the test string "Default" (+0x84, the wide string at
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
            _ => None,
        }
    }

    /// A path below `Objects.<id>`: an object by its id, as the tactics screen names one.
    fn objects_path(&self, rest: &[&str]) -> Option<String> {
        let [id, tail @ ..] = rest else {
            return None;
        };
        let id: u32 = id.parse().ok()?;
        let m = self.members.iter().find(|m| m.id == id);
        match tail {
            ["IsInParty"] => Some(u8::from(m.is_some()).to_string()),
            ["Name"] => Some(m.map_or_else(String::new, |m| m.name.clone())),
            ["Rank"] => Some("0".into()),
            ["Stats", "RaceName"] => Some(m.map_or_else(String::new, |m| m.race_name.clone())),
            ["Attributes", _, _] => Some("0".into()),
            _ => None,
        }
    }

    /// How many members a list has (`GetNumMembers`): 0 for a path that is no list.
    pub fn count(&self, path: &str) -> usize {
        let selected_tactics = self.members.get(self.selected).and_then(|m| m.tactics.as_ref());
        let counts = [
            self.world_map_count(path),
            self.map_count(path),
            (path == "GameModePregame.CreditEntryNames").then_some(self.credit_entries.len()),
            self.content.count(path),
            crate::gui::panels::tutorials::count(&self.tutorials, path),
            crate::gui::panels::chanters::count(self.chanters.as_ref(), path),
            crate::ai::tactics::screen::member_count(selected_tactics, path),
            crate::gui::panels::crafting::count(&self.crafting, path),
            crate::gui::panels::store::count(self.store.as_ref(), &self.backpack_items, path),
            crate::gui::panels::upgrade::count(self, path),
            crate::gui::panels::fademap::count(self, path),
            crate::gui::panels::appearance::count(&self.appearance, path),
            path.strip_prefix("Journal.")
                .map(|rest| self.journal_count(rest).unwrap_or(0)),
            path.strip_prefix("ClientOptions.")
                .map(|list| self.options.count(list).unwrap_or(0)),
            self.picker_count(path),
            self.party_count(path),
            self.inventory_count(path),
            self.chains_count(path),
            self.save_load_count(path),
            self.conversation_count(path),
            matches!(path, "GUI.SelectedChar.EffectList" | "SelectedChar.EffectList").then(|| self.effect_count()),
        ];
        counts.into_iter().flatten().next().unwrap_or(0)
    }

    /// How many entries a list of the party picker holds, none for another path.
    fn picker_count(&self, path: &str) -> Option<usize> {
        let picker = self.picker.as_ref();
        match path {
            "PartyPicker.LockedPartyMembers" => Some(picker.map_or(0, |p| p.locked.len())),
            "PartyPicker.SelectedPartyMember" => Some(picker.map_or(0, |p| p.chosen.len())),
            _ => None,
        }
    }
}

impl Tree {
    /// The level-up's list by its token name (`SkillChains` 3, `SpellChains` 2, `TalentChains` 1), a member of it.
    pub fn chain(&self, list: &str, n: usize) -> Option<&ChainView> {
        let kind = match list {
            "TalentChains" => 1,
            "SpellChains" => 2,
            _ => 3,
        };
        self.chains.get(&kind)?.get(n)
    }

    /// An item the interface has been given, by its id: the backpack's, a plot item, the container's, or a member's worn.
    pub fn item(&self, id: u32) -> Option<&ItemView> {
        self.backpack_items
            .iter()
            .chain(&self.plot_items)
            .chain(self.container.iter().flat_map(|c| c.items.iter()))
            .chain(self.store.iter().flat_map(|s| s.items.iter()))
            .chain(self.members.iter().flat_map(|m| m.equipment.values()))
            .find(|i| i.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::full_screen::Screen;
    use crate::gui::panels::item_list::ItemFilter;
    use crate::gui::panels::item_list::refresh;
    use crate::gui::tree::tests_support::tree;
    use crate::gui::views::ContainerView;
    use crate::gui::views::Member;
    use crate::gui::views::Slot;
    use crate::gui::views::StoreView;

    /// Fixture: the title of a credits entry.
    const FIXTURE_CREDIT_TITLE: &str = "An add-in";

    /// `Money::Money` (0x007CA240) files its four attributes by name, "Gold", "Silver", "Copper" and "Total" (the strings
    /// at 0xB23058, 0xB23048, 0xB23038 and 0xB0F8C4, slots 0xC and 0x14): the data path `Party.Money.<name>` reads each,
    /// the coins the split of the total; a new purse answers 0 for all four.
    #[test]
    fn money_0x007ca240_names_its_attributes_gold_silver_copper_and_total() {
        let mut tree = Tree::default();
        for name in ["Gold", "Silver", "Copper", "Total"] {
            assert_eq!(tree.get(&format!("Party.Money.{name}")).as_deref(), Some("0"), "{name}");
        }
        tree.money = 10_203;
        let read: Vec<Option<String>> = ["Gold", "Silver", "Copper", "Total"]
            .iter()
            .map(|name| tree.get(&format!("Party.Money.{name}")))
            .collect();
        assert_eq!(
            read,
            [
                Some("1".into()),
                Some("2".into()),
                Some("3".into()),
                Some("10203".into())
            ]
        );
    }

    /// The start menu counts `GameModePregame.CreditEntryNames` (GetNumMembers) and reads each entry's title (the list at
    /// +0x9C, 0x0064D6ED); an index past the list reads nothing.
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

    /// The journal's conversation history page (ConversationEntry.as) counts `Journal.Conversations` and each record's
    /// `ConversationLines` (GetNumMembers) and reads each line's `Speaker`, `Line` and `Player`: the records the journal keeps,
    /// newest first (`Journal::BeginConversationRecord` 0x006F4A40), each line's two string ids as the unsigned ints they are
    /// and the player's flag as a bool (`ConversationLine::ConversationLine` 0x006ECFE0). A record or line past the list reads
    /// nothing.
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
        let line = |n: usize, m: usize, field: &str| {
            tree.get(&format!("Journal.Conversations.{n}.ConversationLines.{m}.{field}"))
        };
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

    /// The manager's `Scaleform` token object has `Platform` (L"PC", 0x00517BB3) and no `IsMac`: `GuiExternal::GetValue`
    /// (0x0051EC60) finds nothing and answers null, not a string the options movie (SWF 8) would read as true and hide its
    /// Full Screen box by (#497).
    #[test]
    fn get_value_0x0051ec60_scaleform_is_mac_is_null() {
        let tree = Tree::default();
        assert_eq!(tree.get("Scaleform.IsMac"), None);
        assert_eq!(tree.get("Scaleform.Platform").as_deref(), Some("PC"));
    }

    /// The content manager (`ContentManager::ContentManager` 0x004AE9B0) names no `DlcEnabled`, so `GuiExternal::GetValue`
    /// (0x0051EC60) answers null for `ContentManager.DlcEnabled` whatever the install holds, and the journal shows its
    /// available-content tab; the dirty counts it does name read 0 (#569).
    #[test]
    fn content_manager_0x004ae9b0_has_no_dlc_enabled() {
        let tree = Tree::default();
        assert_eq!(tree.get("ContentManager.DlcEnabled"), None);
        assert_eq!(tree.get("ContentManager.DirtyOfferCount").as_deref(), Some("0"));
        assert_eq!(tree.get("ContentManager.DirtyProgressCount").as_deref(), Some("0"));
    }

    /// The journal's available-content page (journal.gfx's PRCScrollWindow) reads the content manager's members through
    /// the tree as `ContentManager::ContentManager` (0x004AE9B0) and `UpdateInstalledContentList` (0x004B0120) make them:
    /// its three groups open, the wallet -2, `GetNumMembers` of the installed list its entries and an entry's `Status`; a
    /// group the movie folds (PRCGroup's `SetValue`) reads as written.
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
            .update_installed_content_list(&[crate::app::add_ins::AddInRecord {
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
        tree.written
            .insert("ContentManager.JournalEnabledListVisible".into(), "0".into());
        assert_eq!(
            tree.get("ContentManager.JournalEnabledListVisible").as_deref(),
            Some("0")
        );
    }

    /// `GUIBookback::SetShowBlack` (0x00716A00) sets the attribute the movie reads: `GUIBookback.ShowBlack` reads 1 after true
    /// and 0 after false, and ShowContents is not moved by it.
    #[test]
    fn set_show_black_0x00716a00_is_what_the_movie_reads() {
        let mut tree = Tree::default();
        assert_eq!(tree.get("GUIBookback.ShowBlack").as_deref(), Some("0"));
        tree.bookback.show_black = true;
        assert_eq!(tree.get("GUIBookback.ShowBlack").as_deref(), Some("1"));
        assert_eq!(tree.get("GUIBookback.ShowContents").as_deref(), Some("0"));
        tree.bookback.show_black = false;
        assert_eq!(tree.get("GUIBookback.ShowBlack").as_deref(), Some("0"));
    }

    /// `GUIBookback::GUIBookback` (0x007178B0) registers itself as the token "GUIBookback" (0x007179C8) and names its two
    /// attributes "ShowContents" (+0xC0, 0x00717A3F) and "ShowBlack" (+0xD0, 0x00717A9E): each name reads its own value,
    /// 0 or 1, and a name it did not give reads nothing.
    #[test]
    fn gui_bookback_0x007178b0_names_show_contents_and_show_black() {
        let mut tree = Tree::default();
        assert_eq!(tree.get("GUIBookback.ShowContents").as_deref(), Some("0"));
        assert_eq!(tree.get("GUIBookback.ShowBlack").as_deref(), Some("0"));
        tree.bookback.show_contents = true;
        assert_eq!(tree.get("GUIBookback.ShowContents").as_deref(), Some("1"));
        assert_eq!(tree.get("GUIBookback.ShowBlack").as_deref(), Some("0"));
        tree.bookback.show_contents = false;
        tree.bookback.show_black = true;
        assert_eq!(tree.get("GUIBookback.ShowContents").as_deref(), Some("0"));
        assert_eq!(tree.get("GUIBookback.ShowBlack").as_deref(), Some("1"));
        assert_eq!(tree.get("GUIBookback.Filename"), None);
        assert_eq!(tree.get("GUIBookback.BookBack"), None);
    }

    /// `GUIBookback::SetShowContents` (0x00716A20) sets the attribute the movie reads: `GUIBookback.ShowContents` reads 1
    /// after true and 0 after false, and ShowBlack is not moved by it.
    #[test]
    fn set_show_contents_0x00716a20_is_what_the_movie_reads() {
        let mut tree = Tree::default();
        assert_eq!(tree.get("GUIBookback.ShowContents").as_deref(), Some("0"));
        tree.bookback.show_contents = true;
        assert_eq!(tree.get("GUIBookback.ShowContents").as_deref(), Some("1"));
        assert_eq!(tree.get("GUIBookback.ShowBlack").as_deref(), Some("0"));
        tree.bookback.show_contents = false;
        assert_eq!(tree.get("GUIBookback.ShowContents").as_deref(), Some("0"));
    }

    /// `GUIJournal`'s constructor (0x007083F0) registers the object as "GUIJournal" (0xB15DB8, `SetObject` 0x005C6650): its
    /// members are read under that name, the new scene's as it made them.
    #[test]
    fn gui_journal_0x007083f0_is_reached_as_gui_journal() {
        let mut tree = Tree::default();
        assert_eq!(tree.get("GUIJournal.NotificationQuest").as_deref(), Some(""));
        assert_eq!(tree.get("GUIJournal.LastSelectedCodexGroup").as_deref(), Some("0"));
        assert_eq!(tree.get("GUIJournal.NotificationOpenPRCTab").as_deref(), Some("0"));
        tree.journal_scene.go_to_codex("c".into());
        assert_eq!(tree.get("GUIJournal.NotificationCodex").as_deref(), Some("c"));
    }

    /// The backpack list `Refresh` (0x007FB570) makes of `items`, each entry built by `Entry::Entry` (0x007F8800).
    /// Only GUIInventory's backpack view has a creature (`SetCreatureId` 0x007FBBF0 from 0x007319E0), so only its entries
    /// hold an instance (`Refresh` 0x007FB9CB); the store's and the plot items' views have none (0x007FBA35).
    #[test]
    fn only_the_inventorys_backpack_view_shows_the_entrys_instance() {
        let mut tree = backpack(vec![stacked(5, 0)]);
        tree.plot_items = vec![stacked(6, 0)];
        tree.backpack_instances = vec![Some(Slot {
            ability: 7,
            status: 1,
            ..Slot::default()
        })];
        assert_eq!(
            tree.get("GUIInventory.PartyBackpackView.0.AbilityInstance").as_deref(),
            Some("7")
        );
        assert_eq!(
            tree.get("GUIInventory.PartyBackpackView.0.AbilityInstance.Status")
                .as_deref(),
            Some("1")
        );
        assert_eq!(
            tree.get("GUIInventory.PartyPlotItemsView.0.AbilityInstance").as_deref(),
            Some("0")
        );
        assert_eq!(
            tree.get("GUIInventory.PartyPlotItemsView.0.AbilityInstance.Status"),
            None
        );
        assert_eq!(
            tree.get("GUIStore.PartyBackpackView.0.AbilityInstance").as_deref(),
            Some("0")
        );
    }

    /// `GUIInventory::OnShow` (0x00731280) makes its backpack view over the backpack's location and its plot items' view
    /// over the plot items' (0x007313A2): each view's entries and count are its own location's.
    #[test]
    fn the_plot_items_view_lists_the_plot_items_not_the_backpack() {
        let mut tree = backpack(vec![stacked(11, 0), stacked(12, 0)]);
        tree.plot_items = vec![stacked(21, 0)];
        assert_eq!(
            tree.get("GUIInventory.PartyPlotItemsView.0.Item.ID").as_deref(),
            Some("21")
        );
        assert_eq!(tree.get("GUIInventory.PartyPlotItemsView.1.Item.ID"), None);
        assert_eq!(tree.count("GUIInventory.PartyPlotItemsView"), 1);
        assert_eq!(tree.count("GUIInventory.PartyBackpackView"), 2);
    }

    fn backpack(items: Vec<ItemView>) -> Tree {
        Tree {
            backpack_items: refresh(items, ItemFilter::All, &[], 2, false),
            ..Tree::default()
        }
    }

    fn stacked(id: u32, group: i32) -> ItemView {
        ItemView {
            id,
            stacking_group: group,
            ..Default::default()
        }
    }

    /// `Entry::Entry` (0x007F8800) builds its `Item` member (+0x58, 0x0060C110) from the item it is given and
    /// registers it under "Item" (0x007F88C2): the entry's `Item` path reads that item.
    #[test]
    fn an_entrys_item_is_the_item_it_was_built_for() {
        let tree = backpack(vec![stacked(11, 0)]);
        assert_eq!(
            tree.get("GUIInventory.PartyBackpackView.0.Item.ID").as_deref(),
            Some("11")
        );
        assert_eq!(tree.get("GUIStore.PartyBackpackView.0.Item.ID").as_deref(), Some("11"));
    }

    /// A store whose list is what `Refresh` (0x007FB570) makes of `items`.
    fn store(items: Vec<ItemView>) -> Tree {
        Tree {
            store: Some(StoreView {
                items: refresh(items, ItemFilter::All, &[], 2, false),
                ..StoreView::default()
            }),
            ..Tree::default()
        }
    }

    /// `FilteredGroupedItemView::GetEntry` (0x007F85C0): an index below the count gives the entry at that index of the
    /// list as built and sorted (base +0x64 + index * 0x88, 0x007F85E9): every index reads its own entry's item and size.
    #[test]
    fn get_entry_0x007f85c0_an_index_below_the_count_gives_that_entry() {
        let tree = store(vec![stacked(11, 0), stacked(12, 3), stacked(13, 3), stacked(14, 0)]);
        let built = &tree.store.as_ref().unwrap().items;
        assert_eq!(built.len(), 3);
        for (n, entry) in built.iter().enumerate() {
            assert_eq!(
                tree.get(&format!("GUIStore.StoreView.{n}.Item.ID")),
                Some(entry.id.to_string())
            );
            assert_eq!(
                tree.get(&format!("GUIStore.StoreView.{n}.GroupSize")),
                Some(entry.group_size.to_string())
            );
        }
        let sizes: Vec<_> = (0..3)
            .map(|n| tree.get(&format!("GUIStore.StoreView.{n}.GroupSize")).unwrap())
            .collect();
        assert!(sizes.contains(&"2".to_string()));
    }

    /// `GetEntry` (0x007F85C0) compares the index unsigned to the count (JNC at 0x007F85E7), and `FindMember`
    /// (0x00729AC0) answers the null attribute for an index at or past `GetEntryCount` before asking: no entry there.
    #[test]
    fn get_entry_0x007f85c0_an_index_at_or_past_the_count_gives_none() {
        let tree = store(vec![stacked(11, 0), stacked(12, 0)]);
        assert!(tree.get("GUIStore.StoreView.1.Item.ID").is_some());
        assert_eq!(tree.get("GUIStore.StoreView.2.Item.ID"), None);
        assert_eq!(tree.get("GUIStore.StoreView.2.GroupSize"), None);
        assert_eq!(tree.get("GUIStore.StoreView.7.Item.ID"), None);
        assert_eq!(tree.get("GUIStore.StoreView.-1.Item.ID"), None);
    }

    /// `GetEntry` (0x007F85C0): a list with no entries (no buffer, JZ at 0x007F85C9) gives no entry for any index.
    #[test]
    fn get_entry_0x007f85c0_an_empty_list_gives_none() {
        let tree = store(Vec::new());
        assert_eq!(tree.count("GUIStore.StoreView"), 0);
        assert_eq!(tree.get("GUIStore.StoreView.0.Item.ID"), None);
        assert_eq!(tree.get("GUIStore.StoreView.0.GroupSize"), None);
        assert_eq!(Tree::default().get("GUIStore.StoreView.0.Item.ID"), None);
    }

    /// `FilteredGroupedItemView::GetEntryCount` (0x007F89C0): the count is the number of entries built, (end - begin)
    /// / 0x88, so items folded into one group count once.
    #[test]
    fn get_entry_count_0x007f89c0_counts_entries_not_items() {
        let tree = store(vec![stacked(11, 0), stacked(12, 3), stacked(13, 3), stacked(14, 0)]);
        assert_eq!(tree.count("GUIStore.StoreView"), 3);
        assert!(tree.get("GUIStore.StoreView.2.Item.ID").is_some());
        assert_eq!(tree.get("GUIStore.StoreView.3.Item.ID"), None);
        let tree = store(vec![stacked(11, 0), stacked(12, 0)]);
        assert_eq!(tree.count("GUIStore.StoreView"), 2);
        let tree = backpack(vec![stacked(1, 7), stacked(2, 7), stacked(3, 7), stacked(4, 0)]);
        assert_eq!(tree.count("GUIInventory.PartyBackpackView"), 2);
        assert_eq!(tree.count("GUIStore.PartyBackpackView"), 2);
    }

    /// `GetEntryCount` (0x007F89C0): a list with no buffer (begin null, JNZ at 0x007F89C5 not taken) counts 0.
    #[test]
    fn get_entry_count_0x007f89c0_a_list_without_a_buffer_counts_zero() {
        assert_eq!(Tree::default().count("GUIStore.StoreView"), 0);
        assert_eq!(store(Vec::new()).count("GUIStore.StoreView"), 0);
        assert_eq!(backpack(Vec::new()).count("GUIInventory.PartyBackpackView"), 0);
    }

    /// `Entry::Entry` (0x007F8800) builds its `GroupSize` member (+0x68, 0x00403510) from the count `Refresh` passes:
    /// one for an item alone, one more for each item folded into its group.
    #[test]
    fn an_entrys_group_size_is_the_count_it_was_built_with() {
        let tree = backpack(vec![stacked(1, 7), stacked(2, 7), stacked(3, 7), stacked(4, 0)]);
        let sizes: Vec<_> = (0..tree.backpack_items.len())
            .map(|n| {
                let id = tree
                    .get(&format!("GUIInventory.PartyBackpackView.{n}.Item.ID"))
                    .unwrap();
                let size = tree
                    .get(&format!("GUIInventory.PartyBackpackView.{n}.GroupSize"))
                    .unwrap();
                (id, size)
            })
            .collect();
        assert_eq!(sizes.len(), 2);
        assert!(sizes.contains(&("4".into(), "1".into())));
        assert!(sizes.contains(&("3".into(), "3".into())));
        assert_eq!(
            tree.get("GUIStore.PartyBackpackView.0.GroupSize"),
            tree.get("GUIInventory.PartyBackpackView.0.GroupSize")
        );
    }

    /// `Entry::Entry` (0x007F8800) builds its `AbilityInstance` member (+0x78, 0x00498650) from the 0 stored at
    /// 0x007F8879: a null pointer, read as 0, which `Refresh` leaves null where it finds no instance.
    #[test]
    fn an_entrys_ability_instance_is_null_until_one_is_found() {
        let tree = backpack(vec![stacked(5, 0), stacked(6, 9)]);
        for n in 0..2 {
            assert_eq!(
                tree.get(&format!("GUIInventory.PartyBackpackView.{n}.AbilityInstance"))
                    .as_deref(),
                Some("0")
            );
            assert_eq!(
                tree.get(&format!("GUIStore.PartyBackpackView.{n}.AbilityInstance"))
                    .as_deref(),
                Some("0")
            );
        }
    }

    /// `Entry::Entry` (0x007F8800) registers exactly three members, Item, GroupSize and AbilityInstance (0x007F88AF,
    /// 0x007F890D, 0x007F8969): any other name below an entry, or an entry past the list, finds nothing.
    #[test]
    fn an_entry_has_only_its_three_members() {
        let tree = backpack(vec![stacked(5, 0)]);
        assert_eq!(tree.get("GUIInventory.PartyBackpackView.0.Count"), None);
        assert_eq!(tree.get("GUIStore.PartyBackpackView.0.StackSize"), None);
        assert_eq!(tree.get("GUIInventory.PartyBackpackView.1.GroupSize"), None);
        assert_eq!(tree.get("GUIInventory.PartyBackpackView.1.AbilityInstance"), None);
    }

    /// `GUIInventory::OnShow` (0x00731280): ContainerHasPlotItems is the byte the show set, kept while the panel is up
    /// even after its items change; with no container up it is the 0 written at 0x00731423.
    #[test]
    fn gui_inventory_on_show_0x00731280_container_has_plot_items_is_the_shows_byte() {
        let shown = |has_plot_items, plot| Tree {
            front_end: 2,
            container: Some(ContainerView {
                items: vec![crate::gui::views::ItemView {
                    plot,
                    ..Default::default()
                }],
                has_plot_items,
                ..Default::default()
            }),
            ..Default::default()
        };
        assert_eq!(
            shown(true, false).get("GUIInventory.ContainerHasPlotItems").as_deref(),
            Some("1")
        );
        assert_eq!(
            shown(false, true).get("GUIInventory.ContainerHasPlotItems").as_deref(),
            Some("0")
        );
        assert_eq!(
            Tree::default().get("GUIInventory.ContainerHasPlotItems").as_deref(),
            Some("0")
        );
    }

    /// `GUIMain::GUIMain` (0x00733320) makes its one attribute, MinimapDistance, from the float s_defaultMinimapDistance
    /// (0x00B1A72C, 36.0, 0x007333D4) and files it under that name (0x00733480): read before any write, it is 36; no other
    /// name under GUIMain is made.
    #[test]
    fn gui_main_0x00733320_minimap_distance_starts_at_its_default() {
        let t = Tree::default();
        assert_eq!(t.get("GUIMain.MinimapDistance").as_deref(), Some("36"));
        assert_eq!(t.get("GUIMain.minimapdistance"), None);
        assert_eq!(t.get("GUIMain.MinimapZoom"), None);
    }

    /// 0x00733320's attribute keeps its own value (an `Attribute<float, …, InternalStorage>`, 0x005DDB90): a write to it
    /// is what is read after.
    #[test]
    fn gui_main_0x00733320_minimap_distance_reads_back_a_write() {
        let mut t = Tree::default();
        t.written.insert("GUIMain.MinimapDistance".into(), "50".into());
        assert_eq!(t.get("GUIMain.MinimapDistance").as_deref(), Some("50"));
    }

    /// `GUISystem::GUISystem` 0x00524240 files `TestString` in the GUI node (0x005244B1-0x00524500), made from "Default"
    /// (0x00AE75C0, 0x005242CB); a write to it is what is read after.
    #[test]
    fn gui_system_0x00524240_test_string_is_default() {
        let mut t = tree();
        assert_eq!(t.get("GUI.TestString").as_deref(), Some("Default"));
        t.written.insert("GUI.TestString".into(), "Other".into());
        assert_eq!(t.get("GUI.TestString").as_deref(), Some("Other"));
    }

    /// `GUISystem::GUISystem` 0x00524240 files `TestInt` (+0xAC) and `TestInt2` (+0xBC), both made from 0 (0x00524316,
    /// 0x0052432A); a write to one is what is read after, the other as it was.
    #[test]
    fn gui_system_0x00524240_test_ints_are_zero() {
        let mut t = tree();
        assert_eq!(t.get("GUI.TestInt").as_deref(), Some("0"));
        assert_eq!(t.get("GUI.TestInt2").as_deref(), Some("0"));
        t.written.insert("GUI.TestInt".into(), "7".into());
        assert_eq!(t.get("GUI.TestInt").as_deref(), Some("7"));
        assert_eq!(t.get("GUI.TestInt2").as_deref(), Some("0"));
    }

    /// `GUISystem::GUISystem` 0x00524240 files `DebugDirtyTokenObservers` (+0x124), `DebugMoviesUnderMouse` (+0xE0) and
    /// `TestBool` (+0xCC), each made from a clear byte (0x005243A2, 0x00524358, 0x0052433E); a write to one is what is
    /// read after.
    #[test]
    fn gui_system_0x00524240_switches_are_clear() {
        let mut t = tree();
        for path in [
            "GUI.DebugDirtyTokenObservers",
            "GUI.DebugMoviesUnderMouse",
            "GUI.TestBool",
        ] {
            assert_eq!(t.get(path).as_deref(), Some("0"), "{path}");
        }
        t.written.insert("GUI.TestBool".into(), "1".into());
        assert_eq!(t.get("GUI.TestBool").as_deref(), Some("1"));
        assert_eq!(t.get("GUI.DebugMoviesUnderMouse").as_deref(), Some("0"));
    }

    /// A Tattoo slider (0x22) at the given value, as the creation page lists it.
    fn tattoo_slider(value: f32) -> crate::gui::panels::appearance::Slider {
        crate::gui::panels::appearance::Slider {
            id: 0x22,
            name: String::new(),
            group: 1,
            value,
            stored: value,
            min: 0.0,
            max: 4.0,
            integral: true,
        }
    }

    /// `GUIPaperdoll::RegisterTokens` (0x007BD030) files the paperdoll as the token `Paperdoll` (SetObject at 0x007BD099):
    /// the names it gives read under that root, and a name it did not give reads nothing.
    #[test]
    fn register_tokens_0x007bd030_files_the_paperdoll_as_paperdoll() {
        let mut t = Tree::default();
        t.paperdoll.camera_mode = 1;
        assert_eq!(t.get("Paperdoll.CameraMode").as_deref(), Some("1"));
        assert_eq!(t.get("Paperdoll.Rotation"), None);
        assert_eq!(t.get("GUIPaperdoll.CameraMode"), None);
    }

    /// `Paperdoll.CameraMode` is the paperdoll's +0x144 (0x007BD15B): the preset its camera is in, 0 the body until one is
    /// set, and what was last set after.
    #[test]
    fn register_tokens_0x007bd030_camera_mode_reads_the_preset() {
        let mut t = Tree::default();
        assert_eq!(t.get("Paperdoll.CameraMode").as_deref(), Some("0"));
        t.paperdoll.camera_mode = 1;
        assert_eq!(t.get("Paperdoll.CameraMode").as_deref(), Some("1"));
        t.paperdoll.camera_mode = 0;
        assert_eq!(t.get("Paperdoll.CameraMode").as_deref(), Some("0"));
    }

    /// `Paperdoll.PaperCreature` is the paper creature (+0x5C, 0x007BD0FC): its portrait and its portrait's tint read
    /// through it; no portrait made reads nothing.
    #[test]
    fn register_tokens_0x007bd030_paper_creature_reads_its_portrait() {
        let mut t = Tree::default();
        assert_eq!(t.get("Paperdoll.PaperCreature.Portrait"), None);
        t.paperdoll.portrait = Some("head".into());
        t.paperdoll.tint = 3;
        assert_eq!(t.get("Paperdoll.PaperCreature.Portrait").as_deref(), Some("head"));
        assert_eq!(
            t.get("Paperdoll.PaperCreature.PortraitProperties.PortraitTint")
                .as_deref(),
            Some("3")
        );
    }

    /// `Paperdoll.HasTattoo` is the paperdoll's +0x154 (0x007BD21F), which SetTattoo (0x008039B0) makes `value != 0`: the
    /// Tattoo slider's value as the movie last wrote it, else as listed.
    #[test]
    fn register_tokens_0x007bd030_has_tattoo_is_the_tattoo_value_not_zero() {
        let mut t = Tree::default();
        t.appearance.sliders = vec![tattoo_slider(0.0)];
        assert_eq!(t.get("Paperdoll.HasTattoo").as_deref(), Some("0"));
        t.appearance.sliders = vec![tattoo_slider(2.0)];
        assert_eq!(t.get("Paperdoll.HasTattoo").as_deref(), Some("1"));
        t.written
            .insert("GUICharGen.AppearanceSliders.0.Value".into(), "0".into());
        assert_eq!(t.get("Paperdoll.HasTattoo").as_deref(), Some("0"));
        t.written
            .insert("GUICharGen.AppearanceSliders.0.Value".into(), "1".into());
        assert_eq!(t.get("Paperdoll.HasTattoo").as_deref(), Some("1"));
    }

    #[test]
    fn equipment_is_locked_by_the_scripts_switch_and_not_by_combat() {
        let mut t = tree();
        t.members[0].in_combat = true;
        assert_eq!(t.get("Party.Members.0.CanChangeEquipment").as_deref(), Some("1"));
        assert_eq!(t.get("Party.Members.0.InCombat").as_deref(), Some("1"));
        t.members[0].equipment_locked = true;
        assert_eq!(t.get("Party.Members.0.CanChangeEquipment").as_deref(), Some("0"));
    }

    /// `Party.Members` is the bar's four slots whatever the party's size (`resize(4)` at CCParty.cpp:3391, `RebuildBar`
    /// 0x00635B60 sets four ids, -1 past the members): a party of one counts four, its member reads by path, and a -1
    /// slot reads nothing (`FindMember` 0x00631AB0), so the interface hides it.
    #[test]
    fn the_party_is_read_by_path() {
        let t = tree();
        assert_eq!(t.get("Party.Members.0.Attributes.7.Current").as_deref(), Some("25"));
        assert_eq!(t.get("Party.Members.0.Attributes.7.Total").as_deref(), Some("90"));
        assert_eq!(t.get("Party.Members.0").as_deref(), Some("4"));
        assert_eq!(t.count("Party.Members"), 4);
        for slot in 1..4 {
            assert_eq!(t.get(&format!("Party.Members.{slot}")), None, "slot {slot}");
            assert_eq!(t.get(&format!("Party.Members.{slot}.ID")), None, "slot {slot}");
        }
    }

    #[test]
    fn creation_reads_the_heros_points() {
        // The pages skip themselves on points they cannot read (#224): AttributesScene reads `Attributes.34.Total`,
        // SkillsScene 35, SpellsTalentsScene 36, and every message names `CharGenCreature.ID`.
        let mut t = tree();
        t.front_end = 1;
        let mut hero = t.members[0].clone();
        hero.attributes.insert(34, (0.0, 5.0));
        hero.attributes.insert(1, (0.0, 15.0));
        hero.bases.insert(1, (15.0, 0.0));
        t.members.clear();
        t.chargen_creature = Some(hero);
        assert_eq!(t.get("CharGenCreature.ID").as_deref(), Some("4"));
        assert_eq!(t.get("CharGenCreature.Attributes.34.Total").as_deref(), Some("5"));
        assert_eq!(t.get("CharGenCreature.Attributes.35.Total").as_deref(), Some("0"));
        assert_eq!(t.get("CharGenCreature.Attributes.1.Modifier").as_deref(), Some("0"));
        assert_eq!(t.get("GUI.SelectedChar.Attributes.1.Total").as_deref(), Some("15"));
    }

    /// The select handlers (0x00736760 race, 0x007369F0 class, 0x00736C80 background) only raise the events, whose scripts
    /// set the creature: creation's race, class (property 27) and background (property 37) are the creature's own. Outside
    /// creation and the level-up `CharGenCreature` is cleared (`ClearToken`, 0x00738410, 0x007386B0; filed only by
    /// STARTCHARGEN 0x0066B0E0), so nothing below it answers.
    #[test]
    fn creations_race_class_and_background_are_the_creatures_own() {
        let mut t = tree();
        t.front_end = 1;
        let mut hero = t.members[0].clone();
        hero.race = 3;
        hero.attributes.insert(27, (2.0, 2.0));
        hero.attributes.insert(37, (5.0, 5.0));
        t.chargen_creature = Some(hero);
        assert_eq!(t.get("CharGenCreature.Stats.Race").as_deref(), Some("3"));
        assert_eq!(t.get("CharGenCreature.Attributes.27.Total").as_deref(), Some("2"));
        assert_eq!(t.get("GUI.SelectedChar.Attributes.37.Total").as_deref(), Some("5"));
        t.front_end = crate::gui::tree::IN_GAME;
        t.chargen_creature = None;
        assert_eq!(t.get("CharGenCreature.Stats.Race"), None);
        assert_eq!(t.get("CharGenCreature.ID"), None);
    }

    #[test]
    fn the_secondary_map_enables_the_toggle_and_names_its_type() {
        // No secondary: 0, which disables worldmap.gfx's toggle button; a secondary: no value of its own, and its Type.
        let mut t = tree();
        t.worldmap.kind = 2;
        assert_eq!(t.get("WorldMap.SecondaryMap").as_deref(), Some("0"));
        assert_eq!(t.get("WorldMap.SecondaryMap.Type"), None);
        t.worldmap.other = Some(1);
        assert_eq!(t.get("WorldMap.SecondaryMap"), None);
        assert_eq!(t.get("WorldMap.SecondaryMap.Type").as_deref(), Some("1"));
        assert_eq!(t.get("WorldMap.PrimaryMap.Type").as_deref(), Some("2"));
    }

    #[test]
    fn a_members_action_is_blank_not_missing() {
        // The portraits movie loads the icon it reads: a missing one was undefined, a black square (#182).
        let mut t = tree();
        assert_eq!(t.get("Party.Members.0.CurrentActionIcon").as_deref(), Some(""));
        assert_eq!(t.get("Party.Members.0.PendingAction").as_deref(), Some(""));
        t.members[0].action = ("Attacking".into(), "ic_attack".into());
        assert_eq!(t.get("Party.Members.0.CurrentAction").as_deref(), Some("Attacking"));
        assert_eq!(t.get("Party.Members.0.CurrentActionIcon").as_deref(), Some("ic_attack"));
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
        use crate::input::bindings::{RemapMessage, Remapping};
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
        remap.handle(RemapMessage::Enable {
            action: Action::ToggleJournal,
            slot: 1,
        });
        t.remapping = remap;
        assert_eq!(t.get(secondary).as_deref(), Some("1"));
        assert_eq!(t.get(primary).as_deref(), Some("0"));
        t.remapping_error = "Key remapped".to_owned();
        assert_eq!(t.get("InputMappings.RemappingError").as_deref(), Some("Key remapped"));
    }

    #[test]
    fn the_selected_creature_has_two_names_and_the_quickbar() {
        let t = tree();
        assert_eq!(t.get("GUI.SelectedChar.ID"), t.get("SelectedChar.ID"));
        assert_eq!(t.get("GUI.SelectedChar.Stats.QuickSlots.0").as_deref(), Some("11106"));
        assert_eq!(t.get("GUI.SelectedChar.Stats.QuickSlots.1").as_deref(), Some("0"));
        assert_eq!(
            t.get("GUI.SelectedChar.Stats.QuickSlots.0.ItemIcon").as_deref(),
            Some("ab_fire")
        );
        // The slot's ability instance's Status (SetAbilityGuiAttribute 0x00719A40): 1 for a mode on, as the movie's
        // ActiveHighlight reads it (AbilityIcon.as:144-155).
        assert_eq!(
            t.get("GUI.SelectedChar.Stats.QuickSlots.0.Status").as_deref(),
            Some("1")
        );
    }

    /// A second member of the party, beside `tree()`'s hero.
    fn with_second_member(mut t: Tree) -> Tree {
        t.members.push(Member {
            id: 5,
            name: "Follower".into(),
            ..Member::default()
        });
        t
    }

    /// 0x0071AB10 files the party data's +0 (the bar's lock) under each creature's Stats as `QuickbarLocked`
    /// (0x0071ABBE to 0x0071AC18): each member reads its own flag.
    #[test]
    fn register_party_data_attributes_0x0071ab10_files_each_members_quickbar_lock() {
        let mut t = with_second_member(tree());
        t.members[1].quickbar_locked = true;
        assert_eq!(t.get("Party.Members.0.Stats.QuickbarLocked").as_deref(), Some("0"));
        assert_eq!(t.get("Party.Members.1.Stats.QuickbarLocked").as_deref(), Some("1"));
        assert_eq!(t.get("GUI.SelectedChar.Stats.QuickbarLocked").as_deref(), Some("0"));
    }

    /// 0x0071AB10 files the party data's +0x30 under the creature's Stats as `AutoLevelUp` (0x0071AC2B to 0x0071AC86).
    #[test]
    fn register_party_data_attributes_0x0071ab10_files_each_members_auto_level_up() {
        let mut t = with_second_member(tree());
        t.members[0].auto_level = true;
        assert_eq!(t.get("Party.Members.0.Stats.AutoLevelUp").as_deref(), Some("1"));
        assert_eq!(t.get("Party.Members.1.Stats.AutoLevelUp").as_deref(), Some("0"));
    }

    /// 0x0071AB10 files the party data's +0x10 under the creature's Stats as `QuickSlots` (0x0071AB46 to 0x0071ABAB): the
    /// selected member's bar is read slot by slot, an empty slot 0; the other member's slots read 0.
    #[test]
    fn register_party_data_attributes_0x0071ab10_files_the_selected_members_quick_slots() {
        let mut t = with_second_member(tree());
        t.slots.push(Slot::default());
        t.slots.push(Slot {
            ability: 200,
            ..Slot::default()
        });
        assert_eq!(t.get("Party.Members.0.Stats.QuickSlots.0").as_deref(), Some("11106"));
        assert_eq!(t.get("Party.Members.0.Stats.QuickSlots.1").as_deref(), Some("0"));
        assert_eq!(t.get("Party.Members.0.Stats.QuickSlots.2").as_deref(), Some("200"));
        assert_eq!(t.get("Party.Members.1.Stats.QuickSlots.0").as_deref(), Some("0"));
    }

    /// 0x0071AB10 files the party data's +0xB0, +0xCC and +0xE8 under the creature's Stats as `TalentChains`,
    /// `SpellChains` and `SkillChains` (0x0071AE54 to 0x0071AF89): each name reaches its own list.
    #[test]
    fn register_party_data_attributes_0x0071ab10_files_the_three_chain_lists_by_name() {
        let mut t = tree();
        t.full_screens.show_only(Screen::Skills);
        let chain = |id: i32, state: i32| ChainView {
            entry: crate::gui::chains::ChainEntry {
                id,
                state,
                ..crate::gui::chains::ChainEntry::default()
            },
            name: format!("a{id}"),
            ..ChainView::default()
        };
        t.chains.insert(1, vec![chain(10, 1)]);
        t.chains.insert(2, vec![chain(20, 2)]);
        t.chains.insert(3, vec![chain(30, 3)]);
        let lists = [
            ("TalentChains", "a10", "1"),
            ("SpellChains", "a20", "2"),
            ("SkillChains", "a30", "3"),
        ];
        for (list, name, state) in lists {
            let at = format!("GUI.SelectedChar.Stats.{list}.0");
            assert_eq!(
                t.get(&format!("{at}.AbilityTemplate.Name")).as_deref(),
                Some(name),
                "{list}"
            );
            assert_eq!(t.get(&format!("{at}.DisplayState")).as_deref(), Some(state), "{list}");
            assert_eq!(
                t.get(&format!("GUI.SelectedChar.Stats.{list}.1.DisplayState")),
                None,
                "{list}"
            );
        }
    }

    /// The effect bar's icons (EffectBar.as UpdateEffectList): the list's notice changes when an icon comes, so the movie
    /// pulls the count and each icon's ability, hostility and what is left of it.
    #[test]
    fn the_effect_list_notices_a_mode_and_gives_its_icon() {
        use crate::gui::views::EffectIcon;
        let mut t = tree();
        t.file_lists();
        let empty = t.walk("GUI.SelectedChar.EffectList");
        assert_eq!(empty.text.as_deref(), Some(""), "a list's own text is empty");
        assert_eq!(t.count("GUI.SelectedChar.EffectList"), 0);
        t.members[0].effects.push(EffectIcon {
            ability: 704,
            ..EffectIcon::default()
        });
        t.file_lists();
        assert_ne!(
            t.walk("GUI.SelectedChar.EffectList"),
            empty,
            "the list tells its observers"
        );
        assert_eq!(t.count("GUI.SelectedChar.EffectList"), 1);
        assert_eq!(t.get("GUI.SelectedChar.EffectList.0.AbilityID").as_deref(), Some("704"));
        assert_eq!(
            t.get("GUI.SelectedChar.EffectList.0.IsConsideredHostile").as_deref(),
            Some("0")
        );
        assert_eq!(
            t.get("GUI.SelectedChar.EffectList.0.RemainingPercent").as_deref(),
            Some("0")
        );
        assert_eq!(
            t.get("GUI.SelectedChar.EffectList.0.RemainingTime").as_deref(),
            Some("0")
        );
    }

    /// `CCCreature::RefreshEffectList` 0x006B9470 notifies through the list's slot 0x24 (0x006B95F9) after the rebuild: the
    /// list's value changes when an icon goes, and the members read are the new list's.
    #[test]
    fn refresh_effect_list_0x006b9470_notices_an_icon_that_goes() {
        let effect = |ability| crate::game::effects::EffectData {
            ability,
            duration_type: 3,
            ..Default::default()
        };
        let mut t = tree();
        t.members[0].effects = crate::gui::views::effect_icons(&[effect(704), effect(705)], |_| false);
        t.file_lists();
        let both = t.walk("GUI.SelectedChar.EffectList");
        assert_eq!(t.count("GUI.SelectedChar.EffectList"), 2);
        t.members[0].effects = crate::gui::views::effect_icons(&[effect(705)], |_| false);
        t.file_lists();
        assert_ne!(t.walk("GUI.SelectedChar.EffectList"), both);
        assert_eq!(t.count("GUI.SelectedChar.EffectList"), 1);
        assert_eq!(t.get("GUI.SelectedChar.EffectList.0.AbilityID").as_deref(), Some("705"));
    }

    /// `GUIPopupLayer::GUIPopupLayer` (0x00709C30) sets the layer under its GUIPopupLayer token (0x0070A045): its attributes
    /// answer by that path, not by the scene's own name.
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

    /// The book's switches answer as they are set, and the layer's unwritten attributes as ResetPopup leaves them (0x00708C70).
    #[test]
    fn the_scenes_answer_their_attributes() {
        let mut t = tree();
        assert_eq!(t.get("GUIBookback.ShowContents").as_deref(), Some("0"));
        t.bookback.show_contents = true;
        assert_eq!(t.get("GUIBookback.ShowContents").as_deref(), Some("1"));
        assert_eq!(t.get("GUIBookback.ShowBlack").as_deref(), Some("0"));
        assert_eq!(t.get("GUIBookback.NoSuch"), None);
        assert_eq!(t.get("GUIPopupLayer.CheckboxText").as_deref(), Some(""));
        assert_eq!(t.get("GUIPopupLayer.ItemStack").as_deref(), Some("4294967295"));
        t.written
            .insert("GUIPopupLayer.CheckboxText".into(), "Don't ask again".into());
        assert_eq!(t.get("GUIPopupLayer.CheckboxText").as_deref(), Some("Don't ask again"));
        assert_eq!(t.get("GUIPopupLayer.NoSuch"), None);
        assert_eq!(t.get("GUIJournal.LastSelectedCodexGroup").as_deref(), Some("0"));
        assert_eq!(t.get("GUIJournal.NoSuch"), None);
    }

    /// `SaveLoadProxy::SaveLoadProxy` (0x006D2230) registers CurrentHero (+0xBC) and CurrentHeroDir (+0xE4); both answer the
    /// chosen hero's folder.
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

    /// `SaveLoadProxy::SetFlag_0x170` (0x006CBA90): ImportItemIssues, the attribute the constructor (0x006D2230) registers
    /// by that name at 0x006D26CF, false at first (0x006D23C9), reads what the setter stored once it tells the observers
    /// (slot +0x24 at 0x006CBAAB).
    #[test]
    fn save_load_proxy_set_flag_0x170_0x006cba90_the_movie_reads_import_item_issues() {
        let mut t = tree();
        assert_eq!(t.get("SaveLoad.ImportItemIssues").as_deref(), Some("0"));
        t.saves.set_flag_0x170(true);
        assert_eq!(t.get("SaveLoad.ImportItemIssues").as_deref(), Some("1"));
        t.saves.set_flag_0x170(false);
        assert_eq!(t.get("SaveLoad.ImportItemIssues").as_deref(), Some("0"));
    }

    #[test]
    fn what_the_interface_wrote_is_read_back() {
        let mut t = tree();
        assert_eq!(t.get("GUI.SelectedBookPage").as_deref(), Some("-1"));
        assert_eq!(t.get("GUI.MinimapOpen").as_deref(), Some("1"));
        assert_eq!(t.get("GUI.ShowRawFormattingTags").as_deref(), Some("0"));
        assert_eq!(t.get("GUI.QuickbarXMax").as_deref(), Some("0"));
        t.written.insert("GUI.SelectedBookPage".into(), "2".into());
        assert_eq!(t.get("GUI.SelectedBookPage").as_deref(), Some("2"));
    }

    /// `GUI.GuiHighlights.<n>` is the gui's array of `HighlightInfo` (0x00613B40 makes 0x20; ctor 0x0060E840 names its
    /// members `Highlight` and `HighlightArg`): the movie reads what `SetGuiHighlight` (0x0060EA60) wrote, false and 0 for a
    /// slot not on, and no member past the last slot.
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

    /// The quick bar's lock and expansion are the party's (saved with it, 16292 and 16310): the movie reads the world's
    /// values, a new party's 0 and 0.0 as the constructor (0x0063A3C0) makes them.
    #[test]
    fn the_quickbars_settings_are_the_partys() {
        let mut t = tree();
        assert_eq!(t.get("Party.QuickbarExpandValue").as_deref(), Some("0"));
        assert_eq!(t.get("Party.QuickbarLocked").as_deref(), Some("0"));
        t.quickbar_expand = 94.0;
        t.quickbar_locked = true;
        assert_eq!(t.get("Party.QuickbarExpandValue").as_deref(), Some("94"));
        assert_eq!(t.get("Party.QuickbarLocked").as_deref(), Some("1"));
    }

    /// `DragonAgeGUISystem::DragonAgeGUISystem` 0x00613B40: `SelectedBookPage` (+0x138) is made from -1 (0x00613B99).
    #[test]
    fn dragon_age_gui_system_0x00613b40_selected_book_page_starts_at_none() {
        assert_eq!(Tree::default().get("GUI.SelectedBookPage").as_deref(), Some("-1"));
    }

    /// 0x00613BCD: `MinimapOpen` (+0x148) is made from a byte of 1.
    #[test]
    fn dragon_age_gui_system_0x00613b40_minimap_starts_open() {
        assert_eq!(Tree::default().get("GUI.MinimapOpen").as_deref(), Some("1"));
    }

    /// 0x00613BFF-0x00613C13: `TooltipText` (+0x16C) is made from an empty string.
    #[test]
    fn dragon_age_gui_system_0x00613b40_tooltip_text_starts_empty() {
        assert_eq!(Tree::default().get("GUI.TooltipText").as_deref(), Some(""));
    }

    /// `Dragging` (+0x194, 0x00613C34), `ShowRawFormattingTags` (+0x238, 0x00613D16), `QuickbarXMax` (+0x258, 0x00613D3E) and
    /// `ShowBookBack` (+0x268, 0x00613D52) are made clear.
    #[test]
    fn dragon_age_gui_system_0x00613b40_switches_and_quickbar_max_start_clear() {
        let t = Tree::default();
        for path in [
            "GUI.Dragging",
            "GUI.ShowRawFormattingTags",
            "GUI.QuickbarXMax",
            "GUI.ShowBookBack",
        ] {
            assert_eq!(t.get(path).as_deref(), Some("0"), "{path}");
        }
    }

    /// 0x00614C0C (resize to 0x20) and the fill loop to 0x00614C74: [`crate::interface::GUI_HIGHLIGHTS`] slots, each a fresh
    /// `HighlightInfo`: off, its argument 0; no slot past them.
    #[test]
    fn dragon_age_gui_system_0x00613b40_makes_its_highlight_slots_cleared() {
        let t = Tree::default();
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
}
