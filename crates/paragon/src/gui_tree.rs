//! The data tree the game's interface reads (issue #19): `Party.Members.0.Attributes.7.Current`,
//! `GUI.SelectedChar.Stats.QuickSlots.3`, ... The engine's is `SmartData::TokenManager`, a tree of named objects whose
//! attributes answer as text and as a number; a path is walked by splitting on `.`, a list's member by its number, and a
//! path that is not there answers null. This is a snapshot of what the script world holds, made once a frame, and the
//! lookup over it (lib-agent-2's `dev` notes, 2026-10-18: `gui2-paths`).

use std::collections::{HashMap, HashSet};

/// A creature of the party, as the interface sees it.
#[derive(Clone, Debug, Default)]
pub struct Member {
    pub id: u32,
    pub name: String,
    pub tag: String,
    /// The `Portrait` token: the name of its picture, once there is one.
    pub portrait: Option<String>,
    /// Property (the attribute's number) to (current, total); the depletable ones have a current, the others read -1.
    pub attributes: HashMap<i32, (f32, f32)>,
    pub class_has_mana: bool,
}

/// One quickbar slot: an ability, with what its tooltip and icon read.
#[derive(Clone, Debug, Default)]
pub struct Slot {
    pub ability: i32,
    pub name: String,
    /// Its icon, a texture's name (abi_base's Icon).
    pub icon: String,
    /// The row's columns the interface reads, by their names in abi_base.
    pub columns: HashMap<&'static str, f32>,
    /// What is left of its cooldown, 0 ready and (0,1] cooling (`CooldownPercentage`).
    pub cooling: f32,
    /// The engine's "cannot use now" (the disabled overlay): its cooldown running or its cost past what the creature has.
    pub unusable: bool,
}

/// The conversation shown, as the movie reads it (`Conversation.*`): the NPC line, the replies with their icons, whether the
/// replies are offered yet.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConversationView {
    pub line: String,
    /// Each reply's text (empty for a lone "continue") and icon (0 none).
    pub responses: Vec<(String, i32)>,
    pub ready: bool,
    pub has_voice: bool,
    /// The line's voice has played out (`Conversation.OnNPCLineFinished` is the movie's to be told).
    pub voice_over: bool,
}

/// An item as the inventory movie reads it (`<token>.ID`, `.Name`, `.Icon`, ...).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ItemView {
    pub id: u32,
    pub tag: String,
    pub name: String,
    pub description: String,
    pub icon: String,
    pub base_item: i32,
    pub stack: i32,
    pub cost: i32,
    pub unique: bool,
    pub damaged: bool,
    pub plot: bool,
}

/// The container the loot panel shows (`Container.*`, `GUIInventory.ContainerView`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ContainerView {
    pub id: u32,
    pub tag: String,
    pub name: String,
    pub items: Vec<ItemView>,
    /// Whether the panel takes items put into it (`CanAddItemsToContainer`: not a body's or a chest OpenInventory shut to it).
    pub can_add: bool,
}

/// What the movies read of the paperdoll (`Paperdoll.CameraMode`, `Paperdoll.PaperCreature.*`).
#[derive(Clone, Debug, Default)]
pub struct PaperdollView {
    pub camera_mode: i32,
    /// The picture of the figure's head, once there is one.
    pub portrait: Option<String>,
    /// The backdrop's tint (`PortraitProperties.PortraitTint`).
    pub tint: i32,
}

#[derive(Default)]
pub struct Tree {
    /// The loot panel's container, while one is open (the world's `OpenInventory`).
    pub container: Option<ContainerView>,
    /// `Party.BackpackSize` and `Party.BackpackMaxSize`.
    pub backpack: (usize, usize),
    /// The party's backpack as the inventory's right page lists it (`GUIInventory.PartyBackpackView`), while the panel is up.
    pub backpack_items: Vec<ItemView>,
    /// `Party.Money.Total`, in copper.
    pub money: i32,
    /// `ClientOptions.GameOptions.SubtitlesLevel`, DragonAge.ini's: 0 shows a voiced line's text only once its voice is over.
    pub subtitles: i32,
    /// The front end: 0 the start menu, 1 character creation, 2 the game (the menu's New Game began creation, its end the game).
    pub front_end: u8,
    /// The paperdoll of character creation (`Paperdoll.*`).
    pub paperdoll: PaperdollView,
    /// What character creation has chosen so far (`CharGenCreature.*`).
    pub chargen_race: i32,
    pub chargen_class: i32,
    pub chargen_background: i32,
    /// `GameModeController.CurrentGameMode`: the game's `GM_*` (0 explore, 4 conversation, 5 cutscene).
    pub game_mode: i32,
    pub conversation: Option<ConversationView>,
    /// `Cutscene.SubtitleText`: what a script's cutscene says now.
    pub subtitle: String,
    pub members: Vec<Member>,
    /// The member whose screen it is (`GUI.SelectedChar`), an index into `members`.
    pub selected: usize,
    pub selection: Vec<u32>,
    pub hero: u32,
    /// The area's name, for the minimap.
    pub area: String,
    pub slots: Vec<Slot>,
    /// What the interface itself wrote (`SetValue`), by path.
    pub written: HashMap<String, String>,
    /// The window's size, which the game's video options hold.
    pub resolution: (u32, u32),
    /// The characters a text field takes none of, as `FilterKeyboardInput` set them.
    pub illegal: String,
    /// Paths asked and not found, for the log.
    pub missing: HashSet<String>,
}

fn number(n: f32) -> String {
    if n.fract() == 0.0 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

impl ItemView {
    /// A path below the item's token.
    fn field(&self, rest: &[&str]) -> Option<String> {
        let flag = |b: bool| Some(u8::from(b).to_string());
        match rest {
            ["ID"] => Some(self.id.to_string()),
            ["Tag"] => Some(self.tag.clone()),
            ["Name"] => Some(self.name.clone()),
            ["Description"] => Some(self.description.clone()),
            ["Icon"] => Some(self.icon.clone()),
            ["BaseItemID"] => Some(self.base_item.to_string()),
            ["StackSize"] => Some(self.stack.to_string()),
            ["Cost"] => Some(self.cost.to_string()),
            ["Unique"] => flag(self.unique),
            ["Damaged"] => flag(self.damaged),
            ["EquippableSlots"] | ["AbilityID"] | ["StoreFlag"] | ["RuneSlotMask"] | ["RecipeID"] => Some("0".into()),
            ["NewlyAcquired"] | ["Irremovable"] | ["Indestructible"] | ["InfiniteStock"] => Some("0".into()),
            _ => None,
        }
    }
}

impl Tree {
    /// A path's text, or none where the tree has nothing there.
    pub fn get(&self, path: &str) -> Option<String> {
        if let Some(v) = self.written.get(path) {
            return Some(v.clone());
        }
        // The interface's own settings, as a new profile has them.
        match path {
            "Party.QuickbarExpandValue" | "GUI.SelectedBookPage" => return Some("0".into()),
            "GUI.MinimapOpen" => return Some("1".into()),
            "Area.Name" => return Some(self.area.clone()),
            _ => {}
        }
        // The creature being made, under either of its names (`CharGenCreature`, or the screen's `GUI.SelectedChar` while
        // creation is up): its race, and its class (property 27) and background (property 37) as the creation movie asks them
        // for the background defaults' row (CreatureUtils.BackgroundDefaultsIndex).
        if self.front_end == 1
            && let Some(tail) = path
                .strip_prefix("CharGenCreature.")
                .or_else(|| path.strip_prefix("GUI.SelectedChar."))
        {
            match tail {
                "Stats.Race" => return Some(self.chargen_race.to_string()),
                "Attributes.27.Total" => return Some(self.chargen_class.to_string()),
                "Attributes.37.Total" => return Some(self.chargen_background.to_string()),
                _ => {}
            }
        }
        let parts: Vec<&str> = path.split('.').collect();
        let (root, rest) = parts.split_first()?;
        match *root {
            "Party" => self.party(rest),
            // The screen's creature, under either name.
            "GUI" if rest.first() == Some(&"SelectedChar") => self.member(self.selected, &rest[1..]),
            "SelectedChar" => self.member(self.selected, rest),
            "GameModeController" => match rest {
                ["CurrentGameMode"] => Some(self.game_mode.to_string()),
                _ => None,
            },
            "GUIInventory" => match rest {
                ["ShowContainer"] => Some(u8::from(self.container.is_some()).to_string()),
                ["ContainerHasPlotItems"] => {
                    Some(u8::from(self.container.as_ref().is_some_and(|c| c.items.iter().any(|i| i.plot))).to_string())
                }
                ["CanAddItemsToContainer"] => {
                    Some(u8::from(self.container.as_ref().is_some_and(|c| c.can_add)).to_string())
                }
                // The list's notice: its string form.
                ["ContainerView"] => Some(
                    self.container
                        .as_ref()?
                        .items
                        .iter()
                        .map(|i| format!("{}x{}", i.id, i.stack))
                        .collect::<Vec<_>>()
                        .join(","),
                ),
                ["PartyBackpackView"] => Some(
                    self.backpack_items
                        .iter()
                        .map(|i| format!("{}x{}", i.id, i.stack))
                        .collect::<Vec<_>>()
                        .join(","),
                ),
                ["PartyBackpackView", n, tail @ ..] => {
                    let item = self.backpack_items.get(n.parse::<usize>().ok()?)?;
                    match tail {
                        ["GroupSize"] => Some("1".into()),
                        ["AbilityInstance"] => Some("0".into()),
                        ["Item", field @ ..] => item.field(field),
                        _ => None,
                    }
                }
                ["ContainerView", n, tail @ ..] => {
                    let item = self.container.as_ref()?.items.get(n.parse::<usize>().ok()?)?;
                    match tail {
                        ["GroupSize"] => Some("1".into()),
                        ["AbilityInstance"] => Some("0".into()),
                        ["Item", field @ ..] => item.field(field),
                        _ => None,
                    }
                }
                _ => None,
            },
            // The book the inventory is read in, drawn behind and over it while a screen of it is up.
            "GUI" if rest == ["ShowBookBack"] => Some(u8::from(self.container.is_some()).to_string()),
            "GUIBookback" => match rest {
                ["ShowBlack"] => Some("0".into()),
                ["ShowContents"] => Some(u8::from(self.container.is_some()).to_string()),
                _ => None,
            },
            "Container" => {
                let c = self.container.as_ref()?;
                match rest {
                    ["ID"] => Some(c.id.to_string()),
                    ["Name"] => Some(c.name.clone()),
                    ["Tag"] => Some(c.tag.clone()),
                    ["Inventory"] => Some(c.items.len().to_string()),
                    _ => None,
                }
            }
            "Paperdoll" => match rest {
                ["CameraMode"] => Some(self.paperdoll.camera_mode.to_string()),
                ["PaperCreature", "Portrait"] => self.paperdoll.portrait.clone(),
                ["PaperCreature", "PortraitProperties", "PortraitTint"] => Some(self.paperdoll.tint.to_string()),
                _ => None,
            },
            "GUICharGen" => match rest {
                ["ImportEnabled"] => Some("0".into()),
                ["CharCreatorRunning"] => Some(u8::from(self.front_end == 1).to_string()),
                _ => None,
            },
            "CharGenCreature" => match rest {
                ["ID"] => Some("1".into()),
                ["Stats", "Race"] => Some(self.chargen_race.to_string()),
                _ => None,
            },
            "Cutscene" => match rest {
                ["SubtitleText"] => Some(self.subtitle.clone()),
                _ => None,
            },
            "Conversation" => {
                let c = self.conversation.as_ref();
                match rest {
                    ["NPCLine"] => Some(c.map_or_else(String::new, |c| c.line.clone())),
                    // The container's notice: its string form (changes with what it holds).
                    ["Responses"] => Some(c.map_or_else(String::new, |c| {
                        c.responses
                            .iter()
                            .map(|(t, i)| format!("{i}:{t}"))
                            .collect::<Vec<_>>()
                            .join(
                                "
",
                            )
                    })),
                    ["Responses", n, "Text"] => c?.responses.get(n.parse::<usize>().ok()?).map(|r| r.0.clone()),
                    ["Responses", n, "Icon"] => c?.responses.get(n.parse::<usize>().ok()?).map(|r| r.1.to_string()),
                    ["ResponsesReady"] => Some(u8::from(c.is_some_and(|c| c.ready)).to_string()),
                    ["HasVO"] => Some(u8::from(c.is_some_and(|c| c.has_voice)).to_string()),
                    _ => None,
                }
            }
            "Scaleform" => match rest {
                ["Platform"] => Some("PC".into()),
                ["IsMac"] => Some("0".into()),
                _ => None,
            },
            "DebugOptions" => Some("0".into()),
            // The configured resolution (DragonAge.ini's [VideoOptions]): the window's here.
            "ClientOptions" => match rest {
                ["VideoOptions", "ResolutionWidth"] => Some(self.resolution.0.to_string()),
                ["VideoOptions", "ResolutionHeight"] => Some(self.resolution.1.to_string()),
                // Subtitles: on (the options' level above none).
                ["GameOptions", "SubtitlesLevel"] => Some(self.subtitles.to_string()),
                _ => None,
            },
            // The keys the game starts with (its default mappings): the quickslots 1 to 9 and 0, and a few screens.
            "InputMappings" => match rest {
                ["Mappings", name, "PrimaryMappedKey"] => {
                    let slot = name
                        .strip_prefix("ActivateQuickslot")
                        .and_then(|n| n.parse::<u32>().ok());
                    Some(match (slot, *name) {
                        (Some(n @ 1..=9), _) => n.to_string(),
                        (Some(10), _) => "0".to_owned(),
                        // The navbar's and the portraits' toggles (keymap.gda).
                        (_, "ToggleCharacterRecord") => "C".to_owned(),
                        (_, "TogglePartyPicker") => "P".to_owned(),
                        (_, "ToggleSkills") => "K".to_owned(),
                        (_, "ToggleInventory") => "I".to_owned(),
                        (_, "ToggleJournal") => "J".to_owned(),
                        (_, "ToggleMap") => "M".to_owned(),
                        (_, "ToggleMainMenu") => "Esc".to_owned(),
                        (_, "ToggleTactics") => "\\".to_owned(),
                        (_, "SwapWeaponSets") => "/".to_owned(),
                        (_, "ToggleFullPartySelect") => "=".to_owned(),
                        (_, "ToggleHoldParty") => "H".to_owned(),
                        (_, "PerformPrimaryAction") => "Right-click".to_owned(),
                        (_, "PerformSecondaryAction") => "Shift + Right-click".to_owned(),
                        _ => String::new(),
                    })
                }
                _ => None,
            },
            _ => None,
        }
    }

    /// ReplaceDesignerTags (0x0051F110, lib-agent-2's reading): first a plain replace-all of each row of `dialog_tags` (table
    /// 143: DialogTag to MarkupTag) in row order, then each `<Name/>` the engine knows (the hero's names, the keys as bound)
    /// by its text; any other tag is left. A replacement is rescanned from the next character.
    pub fn replace_designer_tags(&self, text: &str, rows: &[(String, String)]) -> String {
        let mut text = text.to_owned();
        for (from, to) in rows {
            if !from.is_empty() {
                text = text.replace(from.as_str(), to);
            }
        }
        let mut at = 0;
        while let Some(open) = text[at..].find('<').map(|i| i + at) {
            let Some(close) = text[open..].find('>').map(|i| i + open) else {
                break;
            };
            if let Some(value) = self.designer_token(&text[open..=close]) {
                text.replace_range(open..=close, &value);
            }
            at = open + text[open..].chars().next().map_or(1, char::len_utf8);
        }
        text
    }

    /// What one `<Name/>` stands for, if the engine knows it.
    fn designer_token(&self, tag: &str) -> Option<String> {
        let name = tag.strip_prefix('<')?.strip_suffix("/>")?;
        let full = self
            .members
            .iter()
            .find(|m| m.id == self.hero)
            .map_or_else(String::new, |m| m.name.clone());
        let key = |action: &str| self.get(&format!("InputMappings.Mappings.{action}.PrimaryMappedKey"));
        let action = match name {
            "FirstName" => return Some(full.split_whitespace().next().unwrap_or("").to_owned()),
            "LastName" => return Some(full.split_whitespace().skip(1).collect::<Vec<_>>().join(" ")),
            "FullName" => return Some(full),
            "DogName" => return Some(String::new()),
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
            "LeftClickDefault" | "LeftClickingDefault" => return Some("left-clicking".into()),
            "RightClickDefault" | "RightClickingDefault" => return Some("right-clicking".into()),
            _ => return None,
        };
        key(action)
    }

    /// How many members a list has (`GetNumMembers`).
    pub fn count(&self, path: &str) -> usize {
        match path {
            "Party.Members" => self.members.len(),
            "Party.Summons" | "Party.PoolMembers" | "Party.Approval" => 0,
            "GUIInventory.PartyBackpackView" => self.backpack_items.len(),
            "Container.Inventory" | "GUIInventory.ContainerView" => {
                self.container.as_ref().map_or(0, |c| c.items.len())
            }
            "Conversation.Responses" => self.conversation.as_ref().map_or(0, |c| c.responses.len()),
            "GUI.SelectedChar.EffectList" | "SelectedChar.EffectList" => 0,
            _ => 0,
        }
    }

    fn party(&self, rest: &[&str]) -> Option<String> {
        match rest {
            ["Members", n, tail @ ..] => {
                let i: usize = n.parse().ok()?;
                self.member(i, tail)
            }
            ["Hero", "ID"] => Some(self.hero.to_string()),
            ["MemberSelected", n] => {
                let m = self.members.get(n.parse::<usize>().ok()?)?;
                Some(u8::from(self.selection.contains(&m.id)).to_string())
            }
            ["Money", "Total"] => Some(self.money.to_string()),
            ["BackpackSize"] => Some(self.backpack.0.to_string()),
            ["BackpackMaxSize"] => Some(self.backpack.1.to_string()),
            ["SelectableMemberCount"] => Some(self.members.len().to_string()),
            ["SelectedCount"] => Some(self.selection.len().to_string()),
            ["QuickbarLocked"] => Some("0".into()),
            ["HoldPositions"] => Some("0".into()),
            ["PartyPickerGUIStatus"] => Some("0".into()),
            _ => None,
        }
    }

    /// A member's path below `Party.Members.<i>`: nothing for no such member (so the interface hides it).
    fn member(&self, i: usize, rest: &[&str]) -> Option<String> {
        let m = self.members.get(i)?;
        match rest {
            [] | ["ID"] => Some(m.id.to_string()),
            ["Name"] => Some(m.name.clone()),
            ["Portrait"] => m.portrait.clone(),
            ["UserSelected"] => Some(u8::from(self.selection.contains(&m.id)).to_string()),
            ["Attributes", n, which] => {
                // An attribute the creature does not have reads 0.
                let (current, total) = m.attributes.get(&n.parse::<i32>().ok()?).copied().unwrap_or((0.0, 0.0));
                match *which {
                    "Current" => Some(number(current)),
                    "Total" | "Base" => Some(number(total)),
                    _ => None,
                }
            }
            ["Stats", "ClassHasMana"] => Some(u8::from(m.class_has_mana).to_string()),
            ["Stats", "QuickbarLocked"] => Some("0".into()),
            ["Stats", "QuickSlots", n] => {
                let s = self.slots.get(n.parse::<usize>().ok()?).filter(|_| i == self.selected);
                Some(s.map_or(0, |s| s.ability).to_string())
            }
            ["Stats", "QuickSlots", n, tail @ ..] if i == self.selected => {
                let s = self.slots.get(n.parse::<usize>().ok()?)?;
                self.slot(s, tail)
            }
            _ => None,
        }
    }

    /// What a quickbar slot's ability answers, below `...QuickSlots.<n>`.
    fn slot(&self, s: &Slot, rest: &[&str]) -> Option<String> {
        let column = |name: &str| s.columns.get(name).copied().map(number);
        match rest {
            ["AbilityTemplate", "ID"] => Some(s.ability.to_string()),
            ["AbilityTemplate", "Name"] => Some(s.name.clone()),
            ["AbilityTemplate", "AbilityType"] => column("AbilityType"),
            ["AbilityTemplate", "UseType"] => column("UseType"),
            ["AbilityTemplate", "NameStrRef"] => column("NameStrRef"),
            ["AbilityTemplate", "DescStrRef"] => column("DescStrRef"),
            ["AbilityTemplate", "TooltipStrRef"] => column("TooltipStrRef"),
            ["AbilityTemplate", "Cost"] => column("Cost"),
            ["AbilityTemplate", "CostUpkeep"] => column("CostUpkeep"),
            ["AbilityTemplate", "Cooldown"] => column("Cooldown"),
            ["IsWarning"] | ["PendingActivation"] | ["Error"] | ["Status"] => Some("0".into()),
            ["IsError"] => Some(u8::from(s.unusable).to_string()),
            ["CooldownPercentage"] => Some(number(s.cooling)),
            ["ItemIcon"] => Some(s.icon.clone()),
            ["SourceItem"] => Some("-1".into()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree() -> Tree {
        let mut m = Member {
            id: 4,
            name: "Hero".into(),
            tag: "player".into(),
            ..Member::default()
        };
        m.attributes.insert(7, (25.0, 90.0));
        Tree {
            members: vec![m],
            hero: 4,
            selection: vec![4],
            slots: vec![Slot {
                ability: 11106,
                icon: "ab_fire".into(),
                ..Slot::default()
            }],
            ..Tree::default()
        }
    }

    #[test]
    fn the_party_is_read_by_path() {
        let t = tree();
        assert_eq!(t.get("Party.Members.0.Attributes.7.Current").as_deref(), Some("25"));
        assert_eq!(t.get("Party.Members.0.Attributes.7.Total").as_deref(), Some("90"));
        assert_eq!(t.get("Party.Members.0").as_deref(), Some("4"));
        // A member that is not there answers nothing, so the interface hides it.
        assert_eq!(t.get("Party.Members.1"), None);
        assert_eq!(t.count("Party.Members"), 1);
    }

    #[test]
    fn designer_tags_as_the_engine_does() {
        let t = tree();
        let rows = vec![
            ("<emp>".to_owned(), "<b>".to_owned()),
            ("</emp>".to_owned(), "</b>".to_owned()),
        ];
        assert_eq!(
            t.replace_designer_tags("a <emp>b</emp> <font size='14'>c</font>", &rows),
            "a <b>b</b> <font size='14'>c</font>"
        );
        assert_eq!(
            t.replace_designer_tags("<InventoryKey/> and <Nope/> <", &rows),
            "I and <Nope/> <"
        );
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
    }

    #[test]
    fn what_the_interface_wrote_is_read_back() {
        let mut t = tree();
        assert_eq!(t.get("Party.QuickbarExpandValue").as_deref(), Some("0"));
        t.written.insert("Party.QuickbarExpandValue".into(), "120".into());
        assert_eq!(t.get("Party.QuickbarExpandValue").as_deref(), Some("120"));
    }
}
