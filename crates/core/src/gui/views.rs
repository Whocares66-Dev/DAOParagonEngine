//! The views the interface's data tree holds (issue #19; moved from the app's tree.rs, #392): a creature of the party, an item,
//! a quest, a save, a store, as the movies read them. Plain data, and the text each answers for a path below it.

use std::collections::HashMap;

use crate::gui::panels::messages::Value;
use crate::{
    game::{
        combat::{abilities::Abilities, tactics::TacticsData},
        effects::EffectData,
    },
    gui::chains::ChainEntry,
};

/// A creature of the party, as the interface sees it.
#[derive(Clone, Debug, Default)]
pub struct Member {
    pub id: u32,
    pub name: String,
    pub tag: String,
    /// The `Portrait` token: the name of its picture, once there is one.
    pub portrait: Option<String>,
    /// `PortraitProperties.PortraitTint`: the backdrop the ring shows behind the picture, its portraits row's, which the
    /// record takes from the table when its renderer is made (0x007F3740); the hero's is the constant 1, the table skipped for its tag
    /// (`JZ` at 0x007F379B), until the appearance page's Background slider writes it (`SetPortraitBackground` 0x007FF450).
    pub portrait_tint: i32,
    /// Property (the attribute's number) to (current, total); the depletable ones have a current, the others read -1.
    pub attributes: HashMap<i32, (f32, f32)>,
    /// Property to (base, modifier): what `Attributes.N.Base` and `.Modifier` read.
    pub bases: HashMap<i32, (f32, f32)>,
    /// Whether the quickbar's lock keeps it from items with an ability ([`crate::game::items::can_use::quickbar_locked_out`]).
    pub quickbar_locked_out: bool,
    pub class_has_mana: bool,
    /// `Stats.ClassName`: the class's name in the talk table.
    pub class_name: String,
    /// The race (`Stats.Race`) and the hero's background, the ranks of the record's icons.
    pub race: i32,
    /// `Stats.RaceName`: the race's name as `CCCreatureStats::SetRacialType` (0x00719EB0) sets it when the race is set.
    pub race_name: String,
    /// Its gender, as `GetGender` answers it (`CCCreature::GetGender` 0x006A3650: the appearance record's byte +0x50; 2 female).
    pub gender: i32,
    /// Whether the creature is in combat (`InCombat`), and its auto level-up switch (`Stats.AutoLevelUp`).
    pub in_combat: bool,
    /// `AbilityUpkeepCost` (creature+0x754): minus the reserve of the sustained abilities, which the bar draws.
    pub ability_upkeep_cost: f32,
    /// `SetCanChangeEquipment(FALSE)` (creature +0x5F4, the attribute `CanChangeEquipment` that `CCCreature::InitMembers` 0x006B4DB4 files
    /// under the creature's token, which the save writer stores as SavegameCreatureCanChangeEquipment): the paperdoll and the
    /// inventory lock their slots.
    pub equipment_locked: bool,
    /// The `EquipmentLayout` token (creature +0x634, `CCCreature::LoadEquipmentLayout` 0x006A3EB0's `Layout`).
    pub equipment_layout: u32,
    /// The `CanSwitchWeaponSets` token (creature +0x644, `EnableWeaponSets != 0`, 0x006A3F9F).
    pub can_switch_weapon_sets: bool,
    pub auto_level: bool,
    /// Whether it can level up from its sheet (`CanLevelUpFromCharacterSheet`).
    pub can_level_up: bool,
    /// The creature's stored level-up flag (+0xB84, `UpdateCanLevelUp` 0x006ACA10), the party bar's `PortraitLevelUp` mark.
    pub portrait_level_up: bool,
    /// The slot to item map of what it wears in its active weapon set, and which set that is.
    pub equipment: HashMap<i32, ItemView>,
    pub weapon_set: i32,
    /// The abilities it has (`HasAbility`), in the script world's order (its per-type lists: `Abilities::of_type`).
    pub abilities: Abilities,
    /// Its quick bar's lock (LockQuickslotBar).
    pub quickbar_locked: bool,
    /// What the party bar says of the command under way and of the one waiting: its text and its icon (`CurrentAction`,
    /// `CurrentActionIcon`, `PendingAction`, `PendingActionIcon`), blank for none.
    pub action: (String, String),
    pub pending: (String, String),
    /// Its tactics (`Tactics`, the tactics screen's), as the script world keeps them; none outside the party's pool.
    pub tactics: Option<TacticsData>,
    /// Its effect bar's icons (`EffectList`), one per ability that has a lasting effect on it.
    pub effects: Vec<EffectIcon>,
}

/// One of a creature's effect icons (`EffectDisplayEntry`, filled by `SyncFromEffect` 0x006A4360): `AbilityID` and
/// `IsConsideredHostile`, which the effect bar reads (the movie's own `GetValue`s), and the entry's `RemainingPercent` and
/// `RemainingTime`: `(duration - elapsed) / duration` (0 for a duration of 0, a permanent effect, and so for a sustained
/// ability's icon) and the milliseconds left (`SyncFromEffect` 0x006A4360, which `GameModeExplore::Update` 0x00712F90 runs
/// on the controlled creature every frame through `CCCreature::UpdateAbilityEffectStatus` 0x006BCF50).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EffectIcon {
    pub ability: i32,
    pub hostile: bool,
    pub remaining_percent: f32,
    pub remaining_ms: i32,
}

/// What `CCCreature::RefreshEffectList` (0x006B9470) lists for a creature: the effects `EffectsHolder::GetAbilityEffects`
/// (0x00A64FA0) collects, one icon per ability, in the holder's order. A matcher rejects an effect when its test equals
/// the matcher's flag (`CGameEffect::MatchesAll` 0x00A64770): an ability of 0, a duration type of INSTANT (1), a type of 4
/// (visual), 6 or 10; and `EffectsHolder::CollectEffects` (0x00A64D80) adds a duration type of 5 (innate) or 6 (death) and
/// an invalid effect. An icon's hostility is the effects table's `BConsiderHostile` at the effect's type
/// (`CGameEffect::ConsidersHostile` 0x00A653B0, table 0x88).
pub fn effect_icons(effects: &[EffectData], now: f64, hostile_type: impl Fn(i32) -> bool) -> Vec<EffectIcon> {
    let mut icons: Vec<EffectIcon> = Vec::new();
    for e in effects {
        let shown = e.ability != 0
            && !matches!(e.duration_type, 1 | 5 | 6)
            && !matches!(e.kind, 4 | 6 | 10)
            && !e.invalid
            && icons.iter().all(|i| i.ability != e.ability);
        if shown {
            // A temporary effect's time left on the world's clock (its elapsed time is the duration less this).
            let left = e.ends.map_or(0.0, |end| (end - now).max(0.0));
            let duration = f64::from(e.duration);
            icons.push(EffectIcon {
                ability: e.ability,
                hostile: hostile_type(e.kind),
                remaining_percent: if e.ends.is_none() || duration <= 0.0 {
                    0.0
                } else {
                    (left / duration) as f32
                },
                remaining_ms: if e.ends.is_none() {
                    0
                } else {
                    (left * 1000.0).round() as i32
                },
            });
        }
    }
    icons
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
    /// The engine's "cannot use now" (the disabled overlay) and its reason, a string reference (0 for none): the one rule
    /// the commands' checks run too (`crate::gui::quickbar::quickslot_usable`; DAOLib dev/ABILITIES.md, "Why an ability is
    /// greyed").
    pub unusable: bool,
    pub error: i32,
    /// The ability instance's Status (`SetAbilityGuiAttribute` 0x00719A40): 1 for a sustained ability switched on, which
    /// the slot's ActiveHighlight shows.
    pub status: i32,
    /// The item an item slot is used from (`SourceItem`, the AbilityInstance's +0xB8; -1 where none) and its template
    /// (`RefTemplate`, item +0x1CC), as 0x0062D760 fills them (DAOLib dev/GUI.md gui4a).
    pub source: Option<ItemView>,
    pub ref_template: String,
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
    /// A slideshow's: the line's picture (`Conversation.Picture`, a texture's name), empty for none; and whether the
    /// conversation is one, its scene the Slideshow (0x30) in place of the Conversation.
    pub picture: String,
    pub slideshow: bool,
}

/// An item as the inventory movie reads it (`<token>.ID`, `.Name`, `.Icon`, ...): what `GetItemAttributes` (0x007141F0,
/// [`get_item_attributes`]) reads of the item through its getters, `GetDescription` (0x007141A0, the +0x51C text), `GetIconName` (0x00743990, the +0x570 string) and
/// `GetRuneSlotMask` (0x007532D0, +0x4D8).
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
    /// bitm_base's EquippableSlots, a mask of the equipment slots (`Item.EquippableSlots`).
    pub slots: i32,
    /// The item's MaterialType (a row of materialtypes).
    pub material: i32,
    /// Its `MaterialProgression` (item +0x50C, registered by `CCItem::RegisterDataTree` 0x007546F0 at 0x00754914).
    pub material_progress: i32,
    /// Its `SizeX` and `SizeY` (item +0x550, +0x560): `CItem::GetInventorySize` 0x00A66570 of its base item, set once by
    /// `CCItem::RegisterDataTree` (0x007546F0, the call at 0x0075473A and the sets at 0x00754771, 0x00754787).
    pub size: [i32; 2],
    /// Its ability (`AbilityID`, item +0x660), as the item holds it: 200000 (`NO_ITEM_ABILITY`) for none.
    pub ability: i32,
    /// Its row's StorePanel, which the inventory's category tabs filter by.
    pub panel: i32,
    /// Its template's InvSubgroup (item +0x5BC), which the lists' sort by type orders by (item_order.rs).
    pub sub_group: i32,
    pub irremovable: bool,
    /// Its trade state (item +0x5C0: 1 just bought from a store, 2 just sold to one), the store screen's prices read it.
    pub store_flag: i32,
    /// Item +0x620.
    pub newly_acquired: bool,
    /// Its `StackingGroupID` (item +0x600), which a list folds equal items by (item_list.rs); 0 for none.
    pub stacking_group: i32,
    /// Its `RecipeID` (item +0x670), a recipe's row of crafting_recipes.
    pub recipe: i32,
    /// The entry's `GroupSize` (`FilteredGroupedItemView::Entry` +0x68): how many items of a stacking group the list's
    /// entry stands for, set by item_list.rs; 0 on an item not listed.
    pub group_size: i32,
    /// The ability (item +0x660) and tag (+0xB8) the entry's `AbilityInstance` (`Entry` +0x78) is looked up by: the ones of
    /// the item of its group `Refresh` walked last (0x007FB9CB, after every item); set by item_list.rs.
    pub instance_key: (i32, String),
    /// A store holds it in infinite supply.
    pub infinite: bool,
    /// bitm_base's RuneSlots of its base item (item +0x4D8, `RuneSlotMask`, 0x007532D0): the equipment slots a rune fits.
    pub rune_mask: i32,
    /// Its rune slots (item +0x4BC, `RuneSlots`), each the rune in it or none.
    pub runes: Vec<Option<ItemView>>,
    /// Its item properties (item +0x680, rows of itemprps).
    pub properties: Vec<i32>,
    /// Their powers (item +0x69C), one for each of `properties`.
    pub powers: Vec<i32>,
    /// The properties among them that are restrictions (itemprps `IPType` 3), worked out when the view is made.
    pub restrictions: Vec<i32>,
    /// Item +0x640, `Indestructible`.
    pub indestructible: bool,
    /// Item +0x5D0, `DefaultAmmo`: the engine's made ammunition.
    pub default_ammo: bool,
}

/// An ability listed for the level-up screen: its place in the list and what the screen reads of its abi_base row.
#[derive(Clone, Debug, Default)]
pub struct ChainView {
    pub entry: ChainEntry,
    pub name: String,
    /// The row's numbers by the names the movie reads them under (`AbilityTemplate.<name>`).
    pub columns: HashMap<&'static str, f32>,
}

impl ChainView {
    /// A path below the member: `AbilityTemplate.*`, `DisplayState`.
    pub fn field(&self, rest: &[&str]) -> Option<String> {
        let column = |name: &str| self.columns.get(name).copied().map(number);
        match rest {
            ["AbilityTemplate", "Name"] => Some(self.name.clone()),
            ["AbilityTemplate", "Rank"] => Some((self.entry.column + 1).to_string()),
            ["AbilityTemplate", "RequiresCombatTraining"] => Some("0".into()),
            ["AbilityTemplate", c] => column(c).or_else(|| Some("0".into())),
            ["DisplayState"] => Some(self.entry.state.to_string()),
            ["IsError"] | ["IsWarning"] | ["PendingActivation"] | ["Error"] | ["Warning"] | ["Status"] => {
                Some("0".into())
            }
            ["CooldownPercentage"] => Some("0".into()),
            _ => None,
        }
    }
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
    /// `ContainerHasPlotItems` (`GUIInventory` +0x23C), set as the panel shows: every entry a plot item
    /// ([`super::panels::item_list::gui_inventory_on_show`]).
    pub has_plot_items: bool,
}

/// What the movies read of the paperdoll (`Paperdoll.CameraMode`, `Paperdoll.PaperCreature.*`).
/// The store the store screen shows (`Store`, the token OpenStoreMessage binds): its name, its mark-up and mark-down (in
/// percent, which the movie prices the items by) and what it holds, as the screen's category filter lists it.
#[derive(Clone, Debug, Default)]
pub struct StoreView {
    pub id: u32,
    pub name: String,
    pub markup: i32,
    pub markdown: i32,
    pub items: Vec<ItemView>,
}

#[derive(Clone, Debug, Default)]
pub struct PaperdollView {
    pub camera_mode: i32,
    /// The picture of the figure's head, once there is one.
    pub portrait: Option<String>,
    /// The backdrop's tint (`PortraitProperties.PortraitTint`).
    pub tint: i32,
}

/// A world map pin (`WorldMap.PrimaryMap.Locations.<n>.*`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PinView {
    pub name: String,
    pub tooltip: String,
    pub tag: String,
    pub area: String,
    pub kind: i32,
    /// 1 not active, 2 active, 3 greyed out, 4 unlockable, 5 completed, 6 destroyed.
    pub state: i32,
    pub x: i32,
    pub y: i32,
}

/// A quest as the journal lists it (`Journal.PlotList.<n>.*`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QuestView {
    pub resref: String,
    pub parent: String,
    pub group: String,
    pub name: String,
    pub description: String,
    pub completed: bool,
    pub updated: bool,
    pub area: String,
}

/// A quest group (`Journal.PlotGroups.<n>.*`), a plot of the group type.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GroupView {
    pub resref: String,
    pub name: String,
    pub priority: i32,
}

/// A codex entry (`...CodexList.<n>.*`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CodexView {
    pub resref: String,
    pub name: String,
    pub locked: bool,
    pub updated: bool,
    pub index: i32,
    pub descriptions: Vec<String>,
}

/// A codex group (`Journal.CodexGroups.<n>.*`), a row of plottypes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CodexGroupView {
    pub group: i32,
    pub name: String,
    pub entries: Vec<CodexView>,
}

/// What the journal screen reads (`Journal.*`), made while it is up.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct JournalView {
    pub plots: Vec<QuestView>,
    pub completed: Vec<QuestView>,
    pub groups: Vec<GroupView>,
    pub codex: Vec<CodexGroupView>,
    /// The quest `SetActiveQuest` marked.
    pub active: String,
    /// The conversation history (`Journal.Conversations`), the journal's records as it keeps them (`World`'s
    /// `journal.conversations`, newest first): each line its speaker's name id, its text's id and whether it is the player's.
    pub conversations: Vec<Vec<[u32; 3]>>,
}

impl QuestView {
    pub fn field(&self, rest: &[&str]) -> Option<String> {
        let flag = |b: bool| Some(u8::from(b).to_string());
        match rest {
            ["ResRef"] => Some(self.resref.clone()),
            ["ParentPlot"] => Some(self.parent.clone()),
            ["PlotGroup"] => Some(self.group.clone()),
            ["Name"] | ["Title"] => Some(self.name.clone()),
            ["Description"] => Some(self.description.clone()),
            ["Completed"] => flag(self.completed),
            ["Updated"] => flag(self.updated),
            ["AreaTag"] => Some(self.area.clone()),
            ["OfferId"] => Some(String::new()),
            _ => None,
        }
    }
}

/// One save of the list the save and load screens show (`SaveLoad.SaveFileList.<n>.*`), a `SaveFileInfo` of the indexed-pointer
/// list attribute (members named by their decimal index, `GetMemberName` 0x006CD870).
#[derive(Clone, Debug, Default)]
pub struct SaveEntry {
    pub name: String,
    /// The slot and kind the movie hands back (gui_saves.rs: -1 for "New Save").
    pub slot: i32,
    pub kind: i32,
    pub area: String,
    pub time_played: String,
    pub last_played: String,
    pub story: String,
    pub class_id: i32,
    pub level: i32,
    /// The picture's file (a DDS), or none.
    pub screenshot: String,
    /// What opens it (`savegame::open`'s name).
    pub load: String,
    pub hero: String,
    pub own: bool,
    pub at: u64,
}

/// One character of the hero list (`SaveLoad.HeroList.<n>.*`). The fields are the attributes `HeroInfo::HeroInfo` 0x006CCF30
/// registers by name (Level, Name, Class, ClassID, Race, Gender, Background, LastPlayed, TimePlayed, LastLocation, Screenshot),
/// read from the newest save's `.das.met` (`ReadMetaName` 0x006CC090, the name at 0x41A7); the list is an indexed-pointer
/// attribute whose members are named by their decimal index (`IndexedPointerMemberLookup::GetMemberName` 0x006CDA80), which
/// the tree's path segments are.
#[derive(Clone, Debug, Default)]
pub struct HeroEntry {
    /// `Name` (HeroInfo +0x70): the character's name as its newest save's `.das.met` holds it ([`read_meta_name`]).
    pub name: String,
    /// The character's folder, which `SaveLoadProxy::AddHero` (0x006CEA00) is given and the list is keyed by: what the
    /// current hero ([`SaveView::hero`]) takes when this entry is chosen.
    pub folder: String,
    pub race: String,
    pub gender: String,
    pub background: String,
    pub class: String,
    pub class_id: i32,
    pub level: i32,
    pub time_played: String,
    pub last_played: String,
    pub location: String,
    pub screenshot: String,
}

/// What `SaveLoadProxy` holds for the screens.
#[derive(Clone, Debug, Default)]
pub struct SaveView {
    /// `SaveLoad.Mode`: 1 save, 2 load, 0 none.
    pub mode: i32,
    pub hero: String,
    pub heroes: Vec<HeroEntry>,
    pub files: Vec<SaveEntry>,
    /// `SaveLoad.OpenSlot`: the next free slot, 0 where there is none.
    /// `SaveLoadProxy` +0x6C (the attribute the constructor 0x006D2230 registers by that name, 0x006D2437), -1 once the saves
    /// are cleared ([`SaveView::clear_saves`]).
    pub open_slot: i32,
    /// `SaveLoad.ImportItemIssues` (`SaveLoadProxy` +0x170, a bool attribute with observer notice registered by that name in
    /// `SaveLoadProxy::SaveLoadProxy` 0x006D2230, false at first, 0x006D23C9): an item of a hero imported in character
    /// creation could not be made from its template (`ItemLocation::LoadItemList` 0x007626C0, the call at 0x00762880).
    pub import_item_issues: bool,
    /// `SaveLoad.CurrentHero` (+0xBC) where `ChooseHero` (0x006CBF10) gave it the party's hero's own name (`Set` through
    /// slot 0x54 at 0x006CC016); none where it holds a listed hero's Name, which [`SaveView::current_hero`] finds by the
    /// folder chosen.
    pub hero_name: Option<String>,
}

/// The party's hero as `SaveLoadProxy::ChooseHero` (0x006CBF10) reads it, where the party (`CClientExoApp::GetParty`
/// 0x005D57C0, the test at 0x006CBFD9) and its hero object (`GetObjectById` 0x005D5BE0, the test at 0x006CBFF2) exist.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PartyHero {
    /// CurrentHeroDir's value: the client's save game's character folder (`g_clientExoApp` +0x14C, its string at +0x18,
    /// 0x006CC032).
    pub folder: String,
    /// CurrentHero's value: the hero object's name (its LocString at +0xD4, `LocString::GetText` at 0x006CC001).
    pub name: String,
}

impl SaveView {
    /// The open slot of a cleared list (`PUSH -0x1` at 0x006CF4EC).
    pub const CLEARED_SLOT: i32 = -1;

    /// `GUI::GUISaveLoad::Close` 0x0072DFB0, the save and load screen's close after the scene's own (`GUIScene::Close`
    /// 0x00A55910, the scene hooks' work): `SaveLoadProxy::SetMode(0)` (0x006D1A50, the call at 0x0072DFC2), which stores
    /// the mode (0x006D1A65) and, the mode being 0, clears the saves (0x006D1AA4 not taken, [`SaveView::clear_saves`]). The
    /// hero chosen and the hero list are not touched. The mode attribute's notice to its observers (slot +0x24,
    /// 0x006D1A6E) is the movie's reading of `SaveLoad.Mode`.
    pub fn gui_save_load_close(&mut self) {
        // Mode 0 neither chooses a hero nor lists the saves, so neither is given.
        self.set_mode(crate::gui::panels::saves::MODE_NONE, None, |_| {});
    }

    /// `SaveLoadProxy::SetMode` 0x006D1A50: `mode` is stored (0x006D1A65), then by the mode read back
    /// ([`crate::gui::panels::saves::mode_effect`]): the load and save modes (0x006D1A7A, 0x006D1A86) choose the hero
    /// (`ChooseHero` 0x006CBF10, the call at 0x006D1A8A, [`SaveView::choose_hero`] with `party_hero`) and then list the
    /// saves again (`RefreshSaves` 0x006D1160, the call at 0x006D1A91, `refresh_saves`), the two calls
    /// [`SaveView::choose_hero_and_refresh_saves`] makes; mode 0 clears the saves ([`SaveView::clear_saves`],
    /// 0x006D1AA8); another mode does nothing more. `party_hero` and `refresh_saves` are used by the load and save modes
    /// alone.
    ///
    /// Not carried: the mode attribute's notice to its observers (slot +0x24 at 0x006D1A6E) is the movie's reading of
    /// `SaveLoad.Mode`, which the tree reads from `mode` itself; the three reads of the attribute (0x006D1A72,
    /// 0x006D1A7E, 0x006D1A9D) all return the value just stored and are one match here.
    pub fn set_mode(&mut self, mode: i32, party_hero: Option<PartyHero>, refresh_saves: impl FnOnce(&mut SaveView)) {
        use crate::gui::panels::saves::{ModeEffect, mode_effect};
        self.mode = mode;
        match mode_effect(self.mode) {
            ModeEffect::Refresh => self.choose_hero_and_refresh_saves(party_hero, refresh_saves),
            ModeEffect::Clear => self.clear_saves(),
            ModeEffect::Nothing => {}
        }
    }

    /// `SaveLoadProxy::HandleMessage_SetSaveLoadModeMessage` 0x006D1C40: the message's mode (its dword at +4, 0x006D1C44)
    /// handed to [`SaveView::set_mode`] (`SetMode` 0x006D1A50, the call at 0x006D1C48), `party_hero` and `refresh_saves`
    /// passed on as SetMode takes them; the message is handled whatever the mode (`MOV AL, 0x1` at 0x006D1C4D).
    pub fn handle_message_set_save_load_mode_message(
        &mut self,
        mode: i32,
        party_hero: Option<PartyHero>,
        refresh_saves: impl FnOnce(&mut SaveView),
    ) -> bool {
        self.set_mode(mode, party_hero, refresh_saves);
        true
    }

    /// `SaveLoadProxy::ClearSaves` 0x006CF4E0: the open slot (+0x6C) is set to [`SaveView::CLEARED_SLOT`] (0x006CF4EC) and
    /// the save list (+0x134) is emptied (`DestroyAll` 0x006CF534), whose notice (slot +0x24, 0x006CF541) is the movie's
    /// reading of `SaveLoad.SaveFileList`. The three slot attributes beside it (+0x7C, +0x8C, +0x9C, set at 0x006CF4F9,
    /// 0x006CF50C and 0x006CF51F) have no name the movie reads and are not kept here.
    pub fn clear_saves(&mut self) {
        self.open_slot = Self::CLEARED_SLOT;
        self.files.clear();
    }

    /// The open slot `RefreshSaves` (0x006D1160) sets once a hero is chosen, before the listing (`PUSH 0x1` at 0x006D11B4):
    /// what OpenSlot keeps where the hero's folder is empty and nothing is gathered.
    pub const REFRESHED_SLOT: i32 = 1;

    /// `SaveLoadProxy::RefreshSaves` (0x006D1160): the saves of the hero chosen listed again.
    /// - The saves are cleared first ([`SaveView::clear_saves`], 0x006D1191); with no current hero (CurrentHero +0xBC empty,
    ///   [`SaveView::current_hero`], 0x006D11A5) nothing more: the list empty, OpenSlot -1.
    /// - OpenSlot is set to [`SaveView::REFRESHED_SLOT`] (0x006D11B6).
    /// - Where the hero's folder (CurrentHeroDir +0xE4, [`SaveView::hero`]) is not empty (0x006D1200), `gather` lists its
    ///   saves (`GatherSaves` 0x006D0A50), and OpenSlot takes the free manual slot of those listed, the kind 0 ones
    ///   ([`crate::gui::panels::saves::free_manual_slot`], kind 0's gather at 0x006D1217, set at 0x006D122A), in every mode:
    ///   `gather`'s flag is false in the save mode, which lists the manual saves alone (kind 0, 0x006D123A), true in
    ///   another, which lists the autosaves, quicksave and post-campaign save too (kinds 1 to 3, 0x006D124D, 0x006D126F,
    ///   0x006D1290). A profile's saves, which Paragon lists under kinds of 10 more and never writes, take no slot here.
    /// - In the save mode (0x006D12B1), `new_save` (the "New Save" entry, slot -1, made at 0x006D1302, given the folder) goes
    ///   first in the list (`InsertAt` 0x006CE860 at index 0), with or without a folder.
    ///
    /// Not carried: the slots kinds 1 to 3 gather (+0x7C, +0x8C, +0x9C, each 1 first at 0x006D11C5, 0x006D11DA and
    /// 0x006D11EF) have no name the movie reads and are not kept here, as [`SaveView::clear_saves`] says; the list's
    /// notice (slot +0x24, 0x006D1412) is the movie's reading of `SaveLoad.SaveFileList`.
    pub fn refresh_saves(
        &mut self,
        gather: impl FnOnce(&str, bool) -> Vec<SaveEntry>,
        new_save: impl FnOnce(&str) -> SaveEntry,
    ) {
        use crate::gui::panels::saves::{MODE_SAVE, free_manual_slot};
        self.clear_saves();
        if self.current_hero().is_empty() {
            return;
        }
        self.open_slot = Self::REFRESHED_SLOT;
        if !self.hero.is_empty() {
            self.files = gather(&self.hero, self.mode != MODE_SAVE);
            self.open_slot = free_manual_slot(self.files.iter().filter(|e| e.kind == 0).map(|e| e.slot));
        }
        if self.mode == MODE_SAVE {
            let entry = new_save(&self.hero);
            self.files.insert(0, entry);
        }
    }

    /// `SaveLoadProxy::SetFlag_0x170` (0x006CBA90): ImportItemIssues (+0x170) takes `value` (0x006CBAA2), then the attribute
    /// tells its observers (vtable slot +0x24, 0x006CBAAB), whose notice is the movie's reading of `SaveLoad.ImportItemIssues`.
    pub fn set_flag_0x170(&mut self, value: bool) {
        self.import_item_issues = value;
    }

    /// `SaveLoadProxy::ResetForPregame` (0x006D0720), the start menu's hero choice once the list is made again: CurrentHero
    /// (+0xBC) and CurrentHeroDir (+0xE4) are both emptied first (`Attribute<ECString>::Set` through slot 0x54, 0x006D077C
    /// and 0x006D07BA), then the list's first hero becomes the current one, its name and its folder (0x006D086F). An empty
    /// list (0x006D07DB, 0x006D07E9 taken) leaves the choice empty, not the one chosen before as `ChooseHero` would.
    /// `hero` holds the folder the list is keyed by (HeroInfo +0x98, set into CurrentHeroDir at 0x006D086F); CurrentHero
    /// takes the entry's Name (HeroInfo +0x70's string, assigned at 0x006D0824), which [`SaveView::current_hero`] answers.
    /// `RefreshHeroes(0)` (0x006D074B) is the caller's here: it reads the install, and the list is given made again.
    ///
    /// Not carried: the Name is assigned straight into CurrentHero's string with the attribute's +8 word beside it
    /// (0x006D0824, 0x006D0837), not through `Set`, so no notice goes out; the tree is read on demand and keeps neither
    /// the word nor a notice. The list's default entry (0x00C357C8 at 0x006D080D and 0x006D0859) is not reachable: the
    /// tests at 0x006D07DB and 0x006D07E9 have already left for an empty list.
    pub fn reset_for_pregame(&mut self) {
        self.hero.clear();
        self.hero_name = None;
        if let Some(first) = self.heroes.first() {
            self.hero.clone_from(&first.folder);
        }
    }

    /// `SaveLoad.CurrentHero` (`SaveLoadProxy` +0xBC): the Name of the listed hero whose folder is the one chosen, as
    /// `ResetForPregame` (0x006D0720) and `ChooseHero` (0x006CBF10) copy the first entry's Name attribute (HeroInfo +0x70,
    /// its string at +0x7C, `wstring::operator=` at 0x006D0824) beside its folder (+0x98 into CurrentHeroDir at
    /// 0x006D086F); the folder itself where no listed hero has it. Where `ChooseHero` gave it the party's hero's own name
    /// ([`SaveView::hero_name`]), that name.
    pub fn current_hero(&self) -> &str {
        if let Some(name) = &self.hero_name {
            return name;
        }
        self.heroes
            .iter()
            .find(|h| h.folder == self.hero)
            .map_or(&self.hero, |h| &h.name)
    }

    /// `SaveLoadProxy::ChooseHero` (0x006CBF10), the first call of `ChooseHeroAndRefreshSaves` (0x006D15D0), on the hero list
    /// as it stands (it is not made again):
    /// - the list's first hero where there is one (0x006CBF35): its Name into CurrentHero (0x006CBF74) and its folder into
    ///   CurrentHeroDir (+0x98, 0x006CBFCA); an empty list leaves both as chosen before;
    /// - then, where the party and its hero object exist (0x006CBFD9, 0x006CBFF2), `party_hero` over it: the hero object's
    ///   name into CurrentHero (0x006CC016) and the save game's folder into CurrentHeroDir (0x006CC036).
    ///
    /// The hero list is left as it is.
    ///
    /// Not carried:
    /// - the list's Name is assigned straight into CurrentHero's string with the Name attribute's +8 word beside it
    ///   (0x006CBF74, 0x006CBF87), not through `Set`, so no notice goes out; the tree is read on demand
    ///   ([`SaveView::current_hero`]) and keeps neither the word nor a notice;
    /// - the list's default entry (0x00C357C8 at 0x006CBF59 and 0x006CBFAD) and `_invalid_parameter_noinfo` (0x006CBF4F,
    ///   0x006CBFA3) are not reachable: the tests at 0x006CBF27 and 0x006CBF35 have already left for an empty list;
    /// - the null test on the entry's Name attribute (0x006CBF64, 0x006CBF7B): the list holds the `HeroInfo`s `AddHero`
    ///   (0x006CEA00) allocates, never a null.
    pub fn choose_hero(&mut self, party_hero: Option<PartyHero>) {
        if let Some(first) = self.heroes.first() {
            self.hero.clone_from(&first.folder);
            self.hero_name = None;
        }
        if let Some(party) = party_hero {
            self.hero = party.folder;
            self.hero_name = Some(party.name);
        }
    }

    /// `SaveLoadProxy::ChooseHeroAndRefreshSaves` (0x006D15D0): `ChooseHero` (0x006CBF10, the call at 0x006D15D3,
    /// [`SaveView::choose_hero`] with `party_hero`), then `RefreshSaves` (0x006D1160, the tail jump at 0x006D15DB) on the
    /// same proxy, `refresh_saves`, which lists the saves of the hero just chosen. The hero list is not made again (no
    /// `RefreshHeroes` 0x006CFB60) and the mode is not touched.
    pub fn choose_hero_and_refresh_saves(
        &mut self,
        party_hero: Option<PartyHero>,
        refresh_saves: impl FnOnce(&mut SaveView),
    ) {
        self.choose_hero(party_hero);
        refresh_saves(self);
    }

    /// `SaveLoadProxy::ImportHeroFromSave` (0x006D1850, `ret 0x10`: the hero's and the save's places in the lists, whether
    /// only the looks are taken, whether the saves are listed again): creation's ImportHero and UpdateHeroAppearance.
    /// - ImportItemIssues (+0x170) is cleared first, whatever follows (`MOV byte ptr [EAX], 0x0` at 0x006D1863 and the
    ///   attribute's notice through slot +0x24 at 0x006D186D, as [`SaveView::set_flag_0x170`] does).
    /// - The hero list's entry becomes the current hero, its name and its folder (CurrentHero +0xC8, CurrentHeroDir +0xE4,
    ///   0x006D18B4 and 0x006D1903; `hero` here is the folder the list is keyed by). An index past the list reads through
    ///   the list's default pointer (0x006D1891 taken: 0x00C357C8, no entry), which nothing the movie sends reaches; the
    ///   current hero is left.
    /// - `refresh` lists that hero's saves again (`RefreshSaves` 0x006D1160, 0x006D190A not taken).
    /// - An empty save list or an index past it answers false with nothing loaded (0x006D1925, 0x006D192F, 0x006D193E,
    ///   0x006D194E).
    /// - Else the entry's save is loaded and put in creation's hero (`import`: `LoadFromSlot` 0x006461B0, `ParseData`
    ///   0x006488A0 and `CreateHeroFromChargen` 0x0069DF10, the call at 0x006D19E4, each failing at 0x006D19C5,
    ///   0x006D19D0, 0x006D19EB); `import` answers the folder the imported hero is given (`CreateCharacterFolder` 0x00645FC0 on the save's emptied folder
    ///   name, 0x006D1A00), which becomes the current hero (0x006D1A2C), or none where it failed.
    ///
    /// Not carried:
    /// - CurrentHero's own string (+0xC8, assigned at 0x006D18B4 with the Name attribute's word beside it, 0x006D18C7) keeps
    ///   the listed hero's Name after a done import, while CurrentHeroDir is the new folder; [`SaveView::current_hero`]
    ///   answers by the folder, so the new folder's name there. Nothing reads it so: the load and save screen, whose movie
    ///   reads `SaveLoad.CurrentHero`, opens through `SetMode` (0x006D1A50), whose `ChooseHero` (0x006CBF10) writes both
    ///   again (0x006CBF74, 0x006CC016) with a hero listed or a party's hero, and creation has the party's hero.
    /// - The two bytes at +0x180 and +0x181 (0x006D1957, 0x006D1960) say which import runs and are cleared before the
    ///   return (0x006D1A37, 0x006D1A3E): they hold nothing once the call is over.
    /// - The client's `SaveGame` (+0x14C, the test at 0x006D197A) is made with the client and is never null here.
    pub fn import_hero_from_save(
        &mut self,
        hero: usize,
        save: usize,
        refresh: bool,
        refresh_saves: impl FnOnce(&mut SaveView),
        import: impl FnOnce(&SaveEntry) -> Option<String>,
    ) -> bool {
        self.set_flag_0x170(false);
        if let Some(h) = self.heroes.get(hero) {
            self.hero = h.folder.clone();
            // CurrentHero takes the entry's Name (0x006D18B4), not a name `ChooseHero` gave it.
            self.hero_name = None;
        }
        if refresh {
            refresh_saves(self);
        }
        let Some(entry) = self.files.get(save) else {
            return false;
        };
        match import(entry) {
            Some(folder) => {
                self.hero = folder;
                true
            }
            None => false,
        }
    }
}

impl SaveEntry {
    pub fn field(&self, rest: &[&str]) -> Option<String> {
        Some(match rest {
            ["Name"] => self.name.clone(),
            ["Slot"] => self.slot.to_string(),
            ["SaveType"] => self.kind.to_string(),
            ["Area"] => self.area.clone(),
            ["TimePlayed"] => self.time_played.clone(),
            ["LastPlayed"] => self.last_played.clone(),
            ["Story"] => self.story.clone(),
            ["ClassID"] => self.class_id.to_string(),
            ["Level"] => self.level.to_string(),
            ["Screenshot"] => self.screenshot.clone(),
            _ => return None,
        })
    }
}

/// `HeroInfo::ReadMetaName` (0x006CC090): a hero's `Name` is the `.das.met`'s character name (its field 0x41A7, read with
/// the empty string as the default, 0x006CC0B3), `character` here, the empty string where the file has none. The
/// caller, `SaveLoadProxy::AddHero` (0x006CEA00), gives a name left empty, by that or by no `.das.met` at all, the
/// character's folder (0x006CEEFF, 0x006CEF0E).
pub fn read_meta_name(character: &str, folder: &str) -> String {
    if character.is_empty() { folder } else { character }.to_owned()
}

/// The genders' table (m2da_base 92), the one `HeroInfo::ReadMetaGender` asks `GdaStore::FindTable` for (`PUSH 0x5c` at
/// 0x006CC630).
pub const GENDERS_TABLE: i32 = 0x5C;

/// The hash of the name of the genders' `Name` column, the immediate `HeroInfo::ReadMetaGender` hands the table's getter
/// (`PUSH 0xb22d0123` at 0x006CC647).
pub const GENDER_NAME_HASH: u32 = 0xB22D_0123;

/// `HeroInfo::ReadMetaGender` (0x006CC570): a hero's `Gender` is the text of the string the genders' table
/// ([`GENDERS_TABLE`]) names in its `Name` column ([`GENDER_NAME_HASH`]) at the row whose ID is the `.das.met`'s gender
/// (its field 0x41A4, read as a dword with 0 as the default, 0x006CC5EA to 0x006CC622), `gender` here. The gender is
/// first made the empty string (0x006CC599 to 0x006CC5DA) and stays so where the install has no such table (`JZ` at
/// 0x006CC63B) or the table's int getter by row ID and column hash (its slot +0x28, `CALL EDX` at 0x006CC64F) answers
/// false, no such row or cell (`JZ` at 0x006CC653); else it is the string of the id the getter wrote (0x006CC655 to
/// 0x006CC66E). `name`: that getter, by table, row ID and column hash; `string`: the talk table's text of an id.
///
/// Left: the exe keeps the string's id in the LocString (0x004D1C70, 0x00401E90) for the interface to resolve, where
/// the hero list here holds the text itself, the empty string where the talk table has none. The field is read from
/// the GFF through its template view (0x004D54D0, 0x004D5230, 0x004E4300), here by the native `Meta::parse`. The table
/// store's global (0x00C1D090) and `FindTable` loading a worksheet on first use (0x004DF580) are the host's tables.
/// The SEH frame, the security cookie and the temporaries' destructors (0x004C0DB0) are the compiler's.
pub fn read_meta_gender(
    gender: i32,
    name: impl Fn(i32, i32, u32) -> Option<u32>,
    string: impl Fn(u32) -> Option<String>,
) -> String {
    name(GENDERS_TABLE, gender, GENDER_NAME_HASH)
        .and_then(string)
        .unwrap_or_default()
}

/// The classes' table (m2da_base 3), the one `SaveLoadProxy::ReadMetaClass` asks `GdaStore::FindTable` for (`PUSH 0x3` at
/// 0x006CC3C9).
pub const CLASSES_TABLE: i32 = 3;

/// The hash of the name of the classes' `NameStrRef` column, the immediate `SaveLoadProxy::ReadMetaClass` hands the
/// table's getter (`PUSH 0x3273f70d` at 0x006CC3E3).
pub const CLASS_NAME_HASH: u32 = 0x3273_F70D;

/// `SaveLoadProxy::ReadMetaClass` (0x006CC300): a hero's `Class` is the text of the string the classes' table
/// ([`CLASSES_TABLE`]) names in its `NameStrRef` column ([`CLASS_NAME_HASH`]) at the row whose ID is the `.das.met`'s
/// class (its field 0x41A3, read as a dword with 0 as the default, 0x006CC37A to 0x006CC3B2, which is also handed back
/// as the class ID, 0x006CC3BE), `class` here. The name is first made the empty string (0x006CC325 to 0x006CC375) and
/// stays so where the install has no such table (`JZ` at 0x006CC3D2) or the table's int getter by row ID and column hash
/// (its slot +0x28, `CALL EDX` at 0x006CC3EB) answers false, no such row or cell (`JZ` at 0x006CC3EF); else it is the
/// string of the id the getter wrote (0x006CC3F1 to 0x006CC40D). `name`: that getter, by table, row ID and column hash;
/// `string`: the talk table's text of an id.
///
/// Left: the exe keeps the string's id in the LocString (0x004D1C70, 0x00401E90) for the interface to resolve, where
/// the hero list here holds the text itself, the empty string where the talk table has none. The field is read from
/// the GFF through its template view (0x004D54D0, 0x004D5230, 0x004E4300), here by the native `Meta::parse`. The table
/// store's global (0x00C1D090) and `FindTable` loading a worksheet on first use (0x004DF580) are the host's tables.
/// The SEH frame, the security cookie, the empty LocString's copy field by field (0x006CC330 to 0x006CC36A) and the
/// temporaries' destructors (0x004C0DB0) are the compiler's.
pub fn read_meta_class(
    class: i32,
    name: impl Fn(i32, i32, u32) -> Option<u32>,
    string: impl Fn(u32) -> Option<String>,
) -> String {
    name(CLASSES_TABLE, class, CLASS_NAME_HASH)
        .and_then(string)
        .unwrap_or_default()
}

/// The backgrounds' names' table (m2da_base 210), the second `HeroInfo::ReadMetaBackground` asks `GdaStore::FindTable`
/// for (`PUSH 0xd2` at 0x006CC7B4).
pub const BACKGROUND_NAMES_TABLE: i32 = 0xD2;

/// The hash of the name of the races' `Label` column, the immediate `HeroInfo::ReadMetaBackground` hands the races'
/// string getter (`PUSH 0xb49ca166` at 0x006CC7E7).
pub const RACE_LABEL_HASH: u32 = 0xB49C_A166;

/// `HeroInfo::ReadMetaBackground` (0x006CC6A0): a hero's `Background` is the text of the string the backgrounds' names'
/// table ([`BACKGROUND_NAMES_TABLE`]) names at the row whose ID is the `.das.met`'s background (its field 0x41A6, read
/// as a dword with 0 as the default, 0x006CC761 to 0x006CC793), `background` here, in the column named as the race is
/// labelled: the races' table ([`RACES_TABLE`], `PUSH 0x5` at 0x006CC7A1) gives its `Label` ([`RACE_LABEL_HASH`]) at the row whose ID is the
/// `.das.met`'s race (field 0x41A5, 0x006CC72E to 0x006CC75C), `race` here, by its string getter by row ID and column
/// hash (its slot +0x20, `CALL EDX` at 0x006CC7FA); the label has its A to Z lowered (`String::ToLowerAscii`
/// 0x004C3970, at 0x006CC809) and its UTF-16 text hashed (`Crc32Wide` 0x004CA9A0 through 0x004C1150, at 0x006CC820),
/// and that hash is the column the names' table's int getter (its slot +0x28, `CALL EDX` at 0x006CC82C) is asked for.
/// The background is first made the empty string (0x006CC6DC to 0x006CC71B) and stays so where the install lacks
/// either table (`JZ` at 0x006CC7C2 and 0x006CC7CA), the race has no label (`JZ` at 0x006CC7FE) or the names' table
/// has no such row or cell (`JZ` at 0x006CC846); else it is the string of the id the getter wrote (0x006CC848 to
/// 0x006CC861). `label`: the string getter and `name`: the int getter, each by table, row ID and column hash;
/// `string`: the talk table's text of an id.
///
/// Left: the exe keeps the string's id in the LocString (0x004D1C70, 0x00401E90) for the interface to resolve, where
/// the hero list here holds the text itself, the empty string where the talk table has none. The fields are read from
/// the GFF through its template view (0x004D54D0, 0x004D5230, 0x004E4300), here by the native `Meta::parse`. The table
/// store's global (0x00C1D090) and `FindTable` loading a worksheet on first use (0x004DF580), both tables before
/// either is tested, are the host's tables. The SEH frame, the security cookies and the strings' constructor and
/// destructors (0x004C0D90, 0x004C0DB0) are the compiler's.
pub fn read_meta_background(
    race: i32,
    background: i32,
    label: impl Fn(i32, i32, u32) -> Option<String>,
    name: impl Fn(i32, i32, u32) -> Option<u32>,
    string: impl Fn(u32) -> Option<String>,
) -> String {
    label(RACES_TABLE, race, RACE_LABEL_HASH)
        .and_then(|label| {
            let lowered: Vec<u16> = label.to_ascii_lowercase().encode_utf16().collect();
            name(
                BACKGROUND_NAMES_TABLE,
                background,
                crate::world::pool::crc_32_wide(&lowered),
            )
        })
        .and_then(string)
        .unwrap_or_default()
}

impl HeroEntry {
    pub fn field(&self, rest: &[&str]) -> Option<String> {
        Some(match rest {
            ["Name"] => self.name.clone(),
            ["Race"] => self.race.clone(),
            ["Gender"] => self.gender.clone(),
            ["Background"] => self.background.clone(),
            ["Class"] => self.class.clone(),
            ["ClassID"] => self.class_id.to_string(),
            ["Level"] => self.level.to_string(),
            ["TimePlayed"] => self.time_played.clone(),
            ["LastPlayed"] => self.last_played.clone(),
            ["LastLocation"] => self.location.clone(),
            ["Screenshot"] => self.screenshot.clone(),
            _ => return None,
        })
    }
}

/// What `DragonAgeGUISystem::OnGameModeChanged` (0x0060BC60) does with the HUD's seven scenes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Hud {
    /// All seven up (`ShowHud`, slot 0x6C): explore and combat.
    #[default]
    Up,
    /// NavBar, ArmyControl, Minimap, Portraits and Quickbar shown, FloatyLayer and Notifications hidden: the GUI mode over a
    /// full-screen panel or a box, creation over a panel, a save's load.
    Panel,
    /// All seven down (`HideHud` 0x00606D50 or `CloseHud` 0x00606CF0).
    Down,
}

/// The load kind whose loading mode keeps the HUD over it: the loading object's slot 0x34 compared with 3 (`CMP AX, 0x3` at
/// 0x0060BCDA in `OnGameModeChanged` 0x0060BC60).
pub const LOADING_KIND_HUD_KEPT: i32 = 3;

/// What `DragonAgeGUISystem::OnGameModeChanged` (0x0060BC60) does with the HUD. Explore and combat show it; the GUI mode and
/// creation keep it over one of the twelve panels (`IsFullScreenPanelShown` 0x00606DB0), as does the GUI mode with a box up
/// (+0x1FA) and a save's load (the loading mode's state 3), with the floaty layer and the alerts hidden; the GUI mode with
/// neither hides it (`HideHud` 0x00606D50), any other mode closes it (`CloseHud` 0x00606CF0).
pub fn hud_on_mode(mode: super::GameMode, panel: bool, popup: bool, loading_kind: i32) -> Hud {
    use super::GameMode;
    match mode {
        GameMode::Explore | GameMode::Combat => Hud::Up,
        GameMode::Gui | GameMode::CharGen if panel => Hud::Panel,
        GameMode::Gui if popup => Hud::Panel,
        GameMode::Loading if loading_kind == LOADING_KIND_HUD_KEPT => Hud::Panel,
        _ => Hud::Down,
    }
}

/// Whether the mode switch's down HUD was closed, not hidden: the GUI mode with neither a panel nor a box hides it (`HideHud`),
/// any other mode closes it (`CloseHud` 0x00606CF0, `CloseScene` of each of the seven by slot 0x38: their movies are dropped).
pub fn hud_closed_on_mode(mode: super::GameMode, hud: Hud) -> bool {
    hud == Hud::Down && mode != super::GameMode::Gui
}

/// A call the engine makes into a movie: `object.method` on the movie named, with its arguments.
#[derive(Clone, Debug, PartialEq)]
pub struct Invoke {
    pub movie: String,
    pub object: String,
    pub method: String,
    /// A string argument: InvokeCallbackMessage always passes one (0x0060EDC1); the engine's own calls none.
    pub argument: Option<String>,
}

impl Invoke {
    pub fn new(movie: &str, object: &str, method: &str) -> Self {
        Self {
            movie: movie.into(),
            object: object.into(),
            method: method.into(),
            argument: None,
        }
    }

    /// Whether the call is a stop of its movie: a posted `StopMovieMessage` (`GuiFSCommand::StopMovie` 0x0051CBF0), which
    /// carries the movie's name alone and waits here as `_root.FinishSceneFromGame` with no argument, the call
    /// `StopMovie` 0x00511940 ends in.
    pub fn is_stop_movie(&self) -> bool {
        self.object == "_root" && self.method == "FinishSceneFromGame" && self.argument.is_none()
    }

    /// `GUI::DragonAgeGUISystem::HandleMessage_InvokeCallbackMessage` (0x0060ED40), the call it makes, from the message's
    /// text `<movie> <function path> [<argument>]`: `object.method` of the path (`_root` where the path has no dot) on the
    /// movie named (its `.swf` or `.gfx` dropped and lowercased, as the host names its movies). The argument is the rest of
    /// the line, the message's +0x3C trimmed of spaces and tabs (`ECString::Trim` 0x004C3310 with " \t", 0x0060ED69), and
    /// is always passed as one string argument (type 5, 0x0060EDC1; the count 1 at 0x0060EDF8): empty where there is none,
    /// or where it is only spaces and tabs (the exe's `substr` throws there). None for a text with no path.
    ///
    /// Left to the host: the call is made only on a movie that is loaded (`ScaleformManager::FindMovie` 0x00511730, the
    /// test at 0x0060ED60): a call for a movie that is not is dropped where the host plays its invokes.
    pub fn invoke_callback(text: &str) -> Option<Invoke> {
        let (movie, rest) = text.trim_start().split_once(' ')?;
        let movie = movie
            .trim_end_matches(".swf")
            .trim_end_matches(".gfx")
            .to_ascii_lowercase();
        let rest = rest.trim_start();
        let (path, argument) = rest.split_once(' ').unwrap_or((rest, ""));
        let (object, method) = path.rsplit_once('.').unwrap_or(("_root", path));
        let argument = crate::trim(argument, &crate::SPACE_AND_TAB).unwrap_or_default();
        Some(Invoke {
            argument: Some(argument.to_owned()),
            ..Invoke::new(&movie, object, method)
        })
    }
}

/// `GUI::ScaleformManager::HandleMessage_StopMovieMessage` 0x00511A50: the message's name (its +4) is given to `StopMovie`
/// 0x00511940 (the call at 0x00511A58), and the message is answered handled (AL 1 at 0x00511A5D) whether or not a movie
/// was stopped.
///
/// `loaded` is the names of the manager's movies, hidden ones too, in its order. The answer's first part is the place in
/// it of the movie to stop: the first whose name is the message's exactly (`FindMovie` 0x00511730, the compare at
/// 0x00511785), none when no loaded movie has the name, and then the stop is dropped: it does not wait for a movie of
/// that name to be loaded (0x00511952). The second part is the handler's answer.
///
/// Not here: the message pointer on the stack and `RET 0x4` (0x00511A5F) are the message registry's calling convention.
/// Paragon's posted stop is an entry of the tree's `invokes` ([`Invoke::is_stop_movie`]) that carries the name itself, so
/// there is no `+4` to add (0x00511A54).
pub fn handle_message_stop_movie_message(name: &str, loaded: &[&str]) -> (Option<usize>, bool) {
    (loaded.iter().position(|movie| *movie == name), true)
}

/// The object of PlayOutro's call into a movie: the `_root` of the path `_root.PlayScene` (the ASCII string at 0x00AF5510,
/// pushed at 0x00511A10).
pub const PLAY_OUTRO_OBJECT: &str = "_root";
/// The method of PlayOutro's call: the `PlayScene` of the same path (0x00AF5510).
pub const PLAY_OUTRO_METHOD: &str = "PlayScene";
/// The call's one argument, the scene's label: the wide string at 0x00AF5504, stored at 0x00511A27.
pub const PLAY_OUTRO_SCENE: &str = "Outro";

/// `GUI::ScaleformManager::PlayOutro` 0x005119F0: the movie named is told to play its outro. `outro_played` is what
/// `FindMovie` (0x00511730) gave for `name`: the found movie's outro byte (+0x101), or None with no movie of that name among
/// those the manager plays, where nothing is done (the JZ at 0x00511A02). For a movie found, the answer is the call to make
/// into it now, `_root.PlayScene("Outro")` with that one string argument (0x00511A2F), and the byte is set (0x00511A34),
/// whatever it was: from then `MovieRecord::Step` (0x0051AE72) reads the movie's `_root.WaitingToBeStopped` each frame and
/// closes the scene it names.
///
/// Left: the call's result slot, zeroed at 0x00511A17, is never read. `GuiMovie::Invoke` (0x00518850) is a jump to the
/// view's slot 0x48, Scaleform's own, which the host's player stands in for. The byte is written after the call returns
/// and read only by a later step, so the order of the two is not kept apart here.
pub fn play_outro(name: &str, outro_played: Option<&mut bool>) -> Option<Invoke> {
    let outro_played = outro_played?;
    *outro_played = true;
    Some(Invoke {
        argument: Some(PLAY_OUTRO_SCENE.into()),
        ..Invoke::new(name, PLAY_OUTRO_OBJECT, PLAY_OUTRO_METHOD)
    })
}

/// The conversation's movie, as `FindMovie` is asked for it: the ASCII string at 0x00B0E090, pushed at 0x0068CC84.
pub const CONVERSATION_MOVIE: &str = "conversation";
/// The object of the line-finished call: the `Conversation` of the path `Conversation.OnNPCLineFinished` (0x00B0E070).
pub const NPC_LINE_FINISHED_OBJECT: &str = "Conversation";
/// The method of the line-finished call: the `OnNPCLineFinished` of the same path (0x00B0E070, pushed at 0x0068CCCA).
pub const NPC_LINE_FINISHED_METHOD: &str = "OnNPCLineFinished";

/// `GUI::InvokeConversationOnNPCLineFinished` 0x0068CC60: the conversation movie is told a line's voice has finished. `loaded`
/// is the names of the manager's movies; with none named [`CONVERSATION_MOVIE`] (`FindMovie` 0x00511730 null, the JZ at
/// 0x0068CCBF) nothing is done. Otherwise the answer is the call to make into it now, `Conversation.OnNPCLineFinished` with
/// no arguments (the count 0 and null array at 0x0068CCC1). It keeps nothing: every call that finds the movie makes the call
/// again, the movie's own `m_bDoCallback` being what lets only the first do its work.
///
/// Left: the result slot zeroed at 0x0068CCD1 is never read; `GuiMovie::Invoke` (0x00518850) is the view's slot 0x48,
/// Scaleform's own, which the host's player stands in for.
pub fn invoke_conversation_on_npc_line_finished(loaded: &[&str]) -> Option<Invoke> {
    loaded
        .contains(&CONVERSATION_MOVIE)
        .then(|| Invoke::new(CONVERSATION_MOVIE, NPC_LINE_FINISHED_OBJECT, NPC_LINE_FINISHED_METHOD))
}

/// Character creation's movie, as `FindMovie` is asked for it by the go-back handler (`s_charGenScreenName`, 0x00C36490,
/// pushed at 0x007192A9): the creation scene's movie, chargen.gfx.
pub const CHARGEN_MOVIE: &str = "chargen";
/// The object of the go-back call: the `CharGen` of the path `CharGen.GoBack` (the ASCII string at 0x00B1744C, pushed at
/// 0x007192C0).
pub const CHARGEN_GO_BACK_OBJECT: &str = "CharGen";
/// The method of the go-back call: the `GoBack` of the same path (0x00B1744C).
pub const CHARGEN_GO_BACK_METHOD: &str = "GoBack";

/// `GameModeCharGen::HandleMessage_CharGenGoBackMessage` 0x007192A0: the creation movie is told to go back a page.
/// `chargen_up` is whether `FindMovie` (0x00511730) finds [`CHARGEN_MOVIE`] among the loaded movies; with none (the JZ at
/// 0x007192B5) nothing is done. Otherwise the answer's first part is the call to make into it now, `CharGen.GoBack` with no
/// arguments (the count 0 and the null array pushed at 0x007192B7, 0x007192B9). The second part is the handler's answer:
/// handled (AL 1 at 0x007192D4) whether or not the movie was found. The handler reads no field of the message and keeps
/// no state.
///
/// Left: the result slot zeroed at 0x007192C7 is never read; `GuiMovie::Invoke` (0x00518850) is the view's slot 0x48,
/// Scaleform's own, which the host's player stands in for.
pub fn handle_message_char_gen_go_back_message(chargen_up: bool) -> (Option<Invoke>, bool) {
    let invoke = chargen_up.then(|| Invoke::new(CHARGEN_MOVIE, CHARGEN_GO_BACK_OBJECT, CHARGEN_GO_BACK_METHOD));
    (invoke, true)
}

/// The interface's external drag (`StartDraggingMessage` 0x0060F3D0, `StopDraggingMessage` 0x0060F5E0): the GUI's dragging
/// attribute (`GUI.Dragging`, +0x194, which turns the cursor to hand2), the front movie recorded when it began (+0x234), and
/// the work the host does in the movies: the Tooltips movie told to follow the pointer (`Tooltips.StartDragging`, and joined
/// to the manager's drag list, 0x005159A0, which sends it the pointer's moves and releases) and the recorded movie told it
/// has ended (`Behaviour.DragAndDropable.StopExternalDrag`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExternalDrag {
    /// `GUI.Dragging`.
    pub active: bool,
    /// The `StartDraggingMessage`'s two floats (its +4 and +8), which `HandleMessage_StartDraggingMessage` 0x0060F3D0 widens
    /// to doubles (0x0060F53E-0x0060F554) and hands to `Tooltips.StartDragging` as its two arguments.
    pub at: (f32, f32),
    /// The movie in front when the drag began; none when no movie was up.
    pub from: Option<String>,
    /// Asked to begin or to end: the host settles them where it has the movies (`settle`).
    pub beginning: bool,
    pub ending: bool,
    /// Tooltips is to be given [`handle_message_start_dragging_message`]'s calls, with [`ExternalDrag::at`].
    pub tell_tooltips: bool,
    /// The movie to tell `StopExternalDrag`, if the exe tells one.
    pub end: Option<String>,
    /// The `StopDraggingMessage`'s bool (its +4), the one value `StopExternalDrag` is called with (a GFx bool, 0x0060F648-0x0060F669).
    pub end_value: bool,
}

impl ExternalDrag {
    /// `StartDragging` (`HandleMessage_StartDraggingMessage` 0x0060F3D0): the attribute set (+0x194's slot 0x54 with 1,
    /// 0x0060F40F), the message's two floats kept for `Tooltips.StartDragging`, and the host asked to begin.
    pub fn start(&mut self, at: (f32, f32)) {
        self.active = true;
        self.at = at;
        self.beginning = true;
        self.ending = false;
    }

    /// `StopDragging` (`HandleMessage_StopDraggingMessage` 0x0060F5E0): the attribute cleared and the host asked to end, the
    /// message's bool kept for the call it makes.
    pub fn stop(&mut self, value: bool) {
        self.active = false;
        self.end_value = value;
        self.ending = true;
        self.beginning = false;
    }

    /// The host's turn, with the movie in front now (the last under the pointer). A begin records it and has Tooltips told;
    /// an end tells the front movie if there is one, else the one recorded (0x0060F5E0 tests both, and tells nothing when
    /// neither exists), and clears the record.
    pub fn settle(&mut self, front: Option<String>) {
        if self.beginning {
            self.beginning = false;
            self.from = front;
            self.tell_tooltips = true;
        } else if self.ending {
            self.ending = false;
            self.end = front.or_else(|| self.from.clone());
            self.from = None;
        }
    }
}

/// The button of the press `HandleMessage_StartDraggingMessage` 0x0060F3D0 sends Tooltips: the event's button field,
/// zeroed at 0x0060F4C5, which is the left button.
pub const START_DRAGGING_BUTTON: u8 = 0;

/// A call `HandleMessage_StartDraggingMessage` 0x0060F3D0 makes on the Tooltips movie.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StartDraggingCall {
    /// A press of this button at the pointer, sent to the movie's view itself (event type 2, 0x0060F4B9, through the view's
    /// slot 0x98 at 0x0060F4F6) and not through `GuiMovie::MouseDown`, so the movie's held mask is not touched.
    Press(u8),
    /// A mouse move to the pointer (`GuiMovie::SendMouseMove` 0x00518860 with the inside flag 1, 0x0060F51E).
    Move,
    /// The movie stepped by this time (`MovieRecord::Step(0, 0, 0)`, 0x0060F532).
    Step(f32),
    /// `Tooltips.StartDragging` invoked with these two numbers (0x0060F56E).
    Invoke([f64; 2]),
}

/// `GUI::DragonAgeGUISystem::HandleMessage_StartDraggingMessage` 0x0060F3D0, what it does to the Tooltips movie when
/// `FindMovie` answers one (0x0060F478), in its order: a left press at the pointer, a move to the same point, a zero-time
/// step, then `Tooltips.StartDragging` with the message's two floats (`at`, its +4 and +8) widened to doubles
/// (0x0060F53E-0x0060F554). The attribute and the record of the front movie are [`ExternalDrag::start`] and
/// [`ExternalDrag::settle`].
///
/// Left: the pointer is input 0x2B's raw pair (`Input::AxisPair`, 0x0060F499), where the host has it mapped into the
/// interface's viewport; the wide strings, the view's reference released (0x0060F513), the cookie and the SEH frame are
/// plumbing; `ScaleformManager::StartDragging` (0x0060F5A3) is the host's, where the movies are, and does nothing for a
/// Tooltips that is not loaded (the null test at 0x005159A3).
pub fn handle_message_start_dragging_message(at: (f32, f32)) -> [StartDraggingCall; 4] {
    [
        StartDraggingCall::Press(START_DRAGGING_BUTTON),
        StartDraggingCall::Move,
        StartDraggingCall::Step(0.0),
        StartDraggingCall::Invoke([f64::from(at.0), f64::from(at.1)]),
    ]
}

/// `GUI.DragData`'s fields as the constructor leaves them (`DragData::DragData` 0x0060DD80, which names each attribute by the CRC of
/// its name): the eight strings empty, the rest 0 or false. The movies fill them for the drag they begin; this is what a field
/// holds before that. None for a name the object has no attribute under.
pub fn drag_data_default(field: &str) -> Option<&'static str> {
    // The string attributes `DragData::DragData` 0x0060DD80 makes, each from an empty wstring (0x0060DD80).
    const STRINGS: [&str; 8] = [
        "DragImage",
        "ItemTag",
        "RefTemplate",
        "DragSource",
        "OnPickupCallback",
        "OnValidDropCallback",
        "OnInvalidDropCallback",
        "DragAbortAttribute",
    ];
    // The uint, int and bool attributes the same constructor 0x0060DD80 makes, from 0 or false.
    const NUMBERS: [&str; 9] = [
        "AbilityID",
        "ObjectID",
        "StackSize",
        "InfiniteStock",
        "OwnedByStore",
        "OwnedByBook",
        "OwnedByInventory",
        "OwnedByQuickbar",
        "Indestructible",
    ];
    if STRINGS.contains(&field) {
        Some("")
    } else {
        NUMBERS.contains(&field).then_some("0")
    }
}

/// `GUIBookback` (scene 0x3B; `SetShowBlack` 0x00716A00 and `SetShowContents` 0x00716A20 only set the two attributes below; both false from the constructor 0x007178B0).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BookBack {
    /// `ShowContents` (+0xC0): 0 on a fresh show (0x007169D0), on the close (0x00717090) and when the book is hidden
    /// (`SetShowBookBack` 0x0060B1A0), 1 only on `ShowBookContents` (0x00716A40), which the book's own frame 2 sends. The pages
    /// wait on it (`BookContents.SetupShowContents`).
    pub show_contents: bool,
    /// `ShowBlack` (+0xD0): 1 while the world map is the loading screen (0x006C60D5), 0 on the world map's close (0x0072EF61).
    pub show_black: bool,
    /// Scene 0x3C (BookFront) shown: up with a book screen (`ShowBookFront`, 0x007170C0, which the book's movies send), down on
    /// `HideBookFront` (0x00717100), which the book's movie sends, and by `CloseInGameScenes` (0x006065C0, with the back, 0x3B); the
    /// book's going (`SetShowBookBack(false)`, 0x0060B1A0) closes neither scene.
    pub front_up: bool,
    /// Scene 0x3B (BookBack) shown: up with a book screen, down on `HideBookBack` (0x00717120, the movie's outro end) unless
    /// `ShowBookBack` is still set (what `SetShowBookBack(false)`, 0x0060B1A0, clears), and by `CloseInGameScenes` (0x006065C0).
    pub back_up: bool,
}

impl BookBack {
    /// A book screen went up (`SetShowBookBack(true)`): both scenes are shown.
    pub fn book_shown(&mut self) {
        self.front_up = true;
        self.back_up = true;
    }

    /// The book went away (`SetShowBookBack(false)`, 0x0060B1A0): it sets the attribute, the contents hidden and the blur, and closes
    /// neither scene (the movie's `HideBookBack` and `HideBookFront` do, [`Self::hide_book_back`], [`Self::hide_book_front`]).
    pub fn book_hidden(&mut self) {
        self.show_contents = false;
    }

    /// `ShowBookFrontMessage` (0x007170C0): shows scene 0x3C unless the world map is travelling to its destination
    /// (`WorldMap::GetTravelState` 2); the message is always handled.
    pub fn show_book_front(&mut self, travel_state: Option<u8>) {
        if travel_state != Some(2) {
            self.front_up = true;
        }
    }

    /// `HideBookFrontMessage` (0x00717100): hides scene 0x3C.
    pub fn hide_book_front(&mut self) {
        self.front_up = false;
    }

    /// `HideBookBackMessage` (0x00717120): hides scene 0x3B unless `GetShowBookBack` (0x00610B50) is true, as it is while a
    /// book screen is up; the hide (`DragonAgeGUISystem::CloseScene` 0x00606650) runs the scene's close ([`Self::close`])
    /// only on a scene that is shown (+0xBC, 0x00606665), so a back already down keeps its contents as they were.
    pub fn hide_book_back(&mut self, show_book_back: bool) {
        if !show_book_back && self.back_up {
            self.close();
        }
    }

    /// `GUI::GUIBookback::Close` (0x00717090): the base close takes scene 0x3B down (`GUIScene::Close` 0x00A55910) and
    /// ShowContents (+0xC0) goes to 0 (0x007170BB). Its third step, the blur behind the book off (`ScreenFade::SetBlurState`
    /// mode 2, 0x007170A5), is the frame effects' and follows the back's going down
    /// ([`crate::rendering::frame_effects::lists::FrameEffects::book_blur`]).
    pub fn close(&mut self) {
        self.back_up = false;
        self.show_contents = false;
    }
}

/// A float attribute's text, as the data tree answers a movie: `Attribute<float>::GetText` (0x005E6110, and the
/// instantiations' GetTextInto 0x005E60E0, 0x0073B340, GetText 0x0073B370) is `String::FromFloat` (0x00458520), a wide `stringstream << float` at the C++ default (six significant digits, `%g`:
/// `33.3333`, `1e+006`, no trailing zeros, and an exponent only below 1e-4 or from 1e6).
pub fn number(n: f32) -> String {
    // The exe's stream operator formats through its statically linked Visual C++ CRT. Its float conversion
    // (0x009071FF) gives a non-finite the digits "1#INF", "1#QNAN", "1#SNAN" or, for the sign-set default NaN alone,
    // "1#IND" (0x00907302), which the `%g` writes as `1.#INF` and so on, and the sign as `-`. Its exponent
    // (`__cftoe2_l` 0x008EEA64) is the template "e+000" filled by digits, three of them: the flag that drops one
    // (0x00C3F99C) is read there and written nowhere in the exe.
    if !n.is_finite() {
        let sign = if n.is_sign_negative() { "-" } else { "" };
        // 0x009071FF's tests on the extended mantissa (the float's 23 bits under the integer bit, as the x87 holds it):
        // 0x80000000 alone is infinity, 0xC0000000 with the sign set the indefinite, the quiet bit 0x40000000 a QNAN.
        let mantissa = 0x8000_0000 | (n.to_bits() << 8);
        return if n.is_infinite() {
            format!("{sign}1.#INF")
        // 0x009071FF at 0x00907302: the sign set and the mantissa 0xC0000000 give "1#IND".
        } else if n.is_sign_negative() && mantissa == 0xC000_0000 {
            "-1.#IND".into()
        // 0x009071FF: the quiet bit 0x40000000 gives "1#QNAN", else "1#SNAN".
        } else if mantissa & 0x4000_0000 != 0 {
            format!("{sign}1.#QNAN")
        } else {
            format!("{sign}1.#SNAN")
        };
    }
    let n = f64::from(n);
    if n == 0.0 {
        return if n.is_sign_negative() { "-0".into() } else { "0".into() };
    }
    // Six significant digits, then the exponent the rounding settled on decides the style.
    let sci = format!("{n:.5e}");
    let (mantissa, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    if !(-4..6).contains(&exp) {
        let mantissa = if mantissa.contains('.') {
            mantissa.trim_end_matches('0').trim_end_matches('.')
        } else {
            mantissa
        };
        return format!("{mantissa}e{}{:03}", if exp < 0 { '-' } else { '+' }, exp.abs());
    }
    let fixed = format!("{n:.*}", (5 - exp).max(0) as usize);
    if fixed.contains('.') {
        fixed.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        fixed
    }
}

/// The variable of the movie `GuiExternal::GetItemAttributes` (0x007141F0) sets to the item's values (the string at 0x00B16AB4,
/// pushed at 0x0071451B), rather than answering the call.
pub const RETURNED_ITEM_ATTRIBUTES: &str = "_root.ReturnedItemAttributes";

/// How many values `GuiExternal::GetItemAttributes` (0x007141F0) sets: the count pushed at 0x00714512 (0x11), the 17 the
/// array's clearing loop (0x00714263, 0x10 down to 0) makes.
pub const ITEM_ATTRIBUTE_COUNT: usize = 17;

/// `GuiExternal::GetItemAttributes` (0x007141F0), the movie's `ExternalInterface.call("GetItemAttributes", id)`: the item is
/// the one whose id is the first argument's number cut toward zero (the FPU control word's rounding set to chop, `OR 0xC00`
/// at 0x00714230, then `FISTP` to 64 bits and its low half, 0x0071423D), found by `CClientExoApp::GetItemById` (0x005D5870,
/// `item` here). No such item sets nothing (0x00714259). Else the item's [`ItemView::item_attributes`] are what the movie's
/// [`RETURNED_ITEM_ATTRIBUTES`] is set to (`SetVariableArray` of 17 values, the view's slot 0x34 at 0x0071452C); the call
/// itself answers nothing.
///
/// Left: the set itself (0x0071452C). No shipped movie calls `GetItemAttributes` (dev/exe_ledger.csv), so the game cannot
/// reach it, and the interface's `Hook::external` has no arm for it: the call answers nothing, as the exe's does. A
/// movie's variable can be set during its own call only by the bridge script (crates/paragon-gui/as/bridge.as, as it does
/// for `GetAbilityAttributes`), not by answering the values, which would give the call an answer the exe's has not.
pub fn get_item_attributes<'a>(id: f64, item: impl FnOnce(u32) -> Option<&'a ItemView>) -> Option<Vec<Value>> {
    // Chopped to 64 bits, then the low 32 (`MOV ECX,[ESP+0x14]` at 0x00714241).
    let id = id.trunc() as i64 as u32;
    item(id).map(ItemView::item_attributes)
}

impl ItemView {
    /// The 17 values `GuiExternal::GetItemAttributes` (0x007141F0) gives the movie, in its order and of its kinds (GFx type 3 a
    /// number, 5 a string, 2 a bool). The unsigned ones (`FILD` then `+2^32` where negative, the constant at 0x00AEAB08) read a
    /// negative value as its 32-bit unsigned number; the signed ones (no such add) as it is.
    /// 0. the id (+0x4, unsigned); 1. the tag (+0xB8's string); 2. the name (+0xD4's `LocString::GetText`); 3. the
    ///    description (`CCItem::GetDescription` 0x007141A0); 4. the icon's name (+0x48C, the string +0x570 is set from);
    /// 5. the base item (+0x464, a 16-bit word); 6. `EquippableSlots` (`CItem::GetEquippableSlots` 0x00A66440, unsigned);
    /// 7. the stack size (+0x5F0, signed); 8. the ability (+0x660, unsigned); 9. the cost (+0x5A8, signed); 10. the trade
    ///    state (+0x5C0, unsigned); 11. damaged (+0x5E0 not 0); 12. the rune slots' count (`CCItem::GetRuneSlotCount`
    ///    0x00753D90, unsigned: the slots the item holds, which `SetItemMaterialType` 0x00756540 sizes to it); 13. the rune
    ///    slot mask (`GetRuneSlotMask` 0x007532D0, unsigned); 14. newly acquired (+0x620); 15. irremovable (+0x630);
    ///    16. indestructible (+0x640).
    ///
    /// Left: `GetRuneSlotCount` works the count out anew at each call (the item's rune variable, then bitm_base's and the
    /// material's RuneCount, 0 to 5), where this reads the slots as they were last sized to that count
    /// (`Functions::rune_slot_count`, items/runes.rs): the two differ only for an item whose variable or tables changed
    /// since, and no shipped movie asks.
    pub fn item_attributes(&self) -> Vec<Value> {
        let unsigned = |n: i32| Value::Number(f64::from(n as u32));
        let signed = |n: i32| Value::Number(f64::from(n));
        let count = u32::try_from(self.runes.len()).unwrap_or(u32::MAX);
        vec![
            Value::Number(f64::from(self.id)),
            Value::String(self.tag.clone()),
            Value::String(self.name.clone()),
            Value::String(self.description.clone()),
            Value::String(self.icon.clone()),
            // MOVZX of the word at 0x0071435B: the base item's low 16 bits, never negative.
            Value::Number(f64::from(self.base_item as u16)),
            unsigned(self.slots),
            signed(self.stack),
            unsigned(self.ability),
            signed(self.cost),
            unsigned(self.store_flag),
            Value::Bool(self.damaged),
            Value::Number(f64::from(count)),
            unsigned(self.rune_mask),
            Value::Bool(self.newly_acquired),
            Value::Bool(self.irremovable),
            Value::Bool(self.indestructible),
        ]
    }

    /// A path below the item's token: the members `CCItem::RegisterDataTree` (0x007546F0) names on the item's data tree, each
    /// the item's attribute as it holds it (the `AddMember` and `SetMemberName` pairs, 0x00754845 to 0x0075523C), and the
    /// object's own (ID, Tag, Name, ObjectID).
    pub fn field(&self, rest: &[&str]) -> Option<String> {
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
            ["ObjectID"] => Some(self.id.to_string()),
            ["MaterialType"] => Some(self.material.to_string()),
            ["EquippableSlots"] => Some(self.slots.to_string()),
            ["MaterialProgression"] => Some(self.material_progress.to_string()),
            ["SizeX"] => Some(self.size[0].to_string()),
            ["SizeY"] => Some(self.size[1].to_string()),
            ["StackingGroupID"] => Some(self.stacking_group.to_string()),
            // The attribute +0x660 itself (registered at 0x00754C48): an item with none holds 200000, ITEM_ABILITY_INVALID
            // (ItemUtils.as), from its template's load; any other value, 0 included, is read as it is.
            ["AbilityID"] => Some(self.ability.to_string()),
            ["Irremovable"] => flag(self.irremovable),
            ["StoreFlag"] => Some(self.store_flag.to_string()),
            ["InfiniteStock"] => flag(self.infinite),
            ["RuneSlotMask"] => Some(self.rune_mask.to_string()),
            ["RecipeID"] => Some(self.recipe.to_string()),
            ["NewlyAcquired"] => flag(self.newly_acquired),
            ["Indestructible"] => flag(self.indestructible),
            ["DefaultAmmo"] => flag(self.default_ammo),
            // The two lists as the movies read them (ItemUtils.as: `GetNumMembers` of the list, then each member by its
            // index): the count, then a property's itemprps row or its power.
            ["Properties"] => Some(self.properties.len().to_string()),
            ["Properties", k] => self.properties.get(k.parse::<usize>().ok()?).map(i32::to_string),
            ["PropertyPowers"] => Some(self.powers.len().to_string()),
            ["PropertyPowers", k] => self.powers.get(k.parse::<usize>().ok()?).map(i32::to_string),
            ["RuneSlots"] => Some(self.runes.len().to_string()),
            // A slot: the rune's id, nothing for an empty one (the movie reads it as null).
            ["RuneSlots", k] => self
                .runes
                .get(k.parse::<usize>().ok()?)?
                .as_ref()
                .map(|r| r.id.to_string()),
            ["RuneSlots", k, rest @ ..] => self.runes.get(k.parse::<usize>().ok()?)?.as_ref()?.field(rest),
            _ => None,
        }
    }
}

/// What `CCCreature::RefreshCommandDisplayStrings` (0x006AE550) gives a command: its name and icon by
/// `Command::GetDisplayName` (0x00744A80) and `GetIconName` (0x00743B20). `number` and `text` read a worksheet's cell (table,
/// row, column), `string` is the talk table and `item_icon` an item's icon (`CCItem::GetIconName` 0x00743990).
pub fn command_strings(
    c: &crate::game::commands::CommandData,
    number: &dyn Fn(i32, i32, &str) -> Option<f64>,
    text: &dyn Fn(i32, i32, &str) -> Option<String>,
    string: &dyn Fn(u32) -> Option<String>,
    item_icon: &mut dyn FnMut(u32) -> Option<String>,
) -> (String, String) {
    let text = |table, row, column: &str| text(table, row, column).unwrap_or_default();
    // A name: the row's string, else "?(" and its Label, ")" (0x00744B7C).
    let named = |table, row, column: &str| match number(table, row, column).map(|n| n as u32) {
        Some(n) if n != 0 => string(n).unwrap_or_default(),
        _ => format!("?({})", text(table, row, "Label")),
    };
    if number(COMMANDS_TABLE, c.kind, "DisplayInGUI") != Some(1.0) {
        return Default::default();
    }
    if c.kind == crate::game::commands::USE_ABILITY {
        let ability = c.ints.first().copied().unwrap_or(0);
        let icon = match c.objects.get(1).and_then(|&item| item_icon(item)) {
            Some(icon) => icon,
            None => text(1, ability, "Icon"),
        };
        return (named(1, ability, "NameStrRef"), icon);
    }
    (
        named(COMMANDS_TABLE, c.kind, "StrRef"),
        text(COMMANDS_TABLE, c.kind, "Icon"),
    )
}

/// The strings a creature's party bar entry shows for its commands (`CurrentAction` +0x654, `CurrentActionIcon` +0x688,
/// `PendingAction` +0x6B0, `PendingActionIcon` +0x6E4), each a (name, icon).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommandDisplayStrings {
    pub action: (String, String),
    pub pending: (String, String),
}

/// `CCCreature::RefreshCommandDisplayStrings` (0x006AE550): the command under way (`GetCurrentCommand` 0x0073C5F0) gives
/// the current action's name and icon, and the front of the queue (+0x2CC, `std::list::front` 0x00697BF0) the pending
/// one's. Where there is no command, the name and icon are blank (0x006AE5CF, 0x006AE703). `strings` gives a command's
/// `GetDisplayName` and `GetIconName` ([`command_strings`]).
pub fn refresh_command_display_strings(
    current: Option<&crate::game::commands::CommandData>,
    queue: &std::collections::VecDeque<crate::game::commands::CommandData>,
    strings: &mut dyn FnMut(&crate::game::commands::CommandData) -> (String, String),
) -> CommandDisplayStrings {
    CommandDisplayStrings {
        action: current.map(&mut *strings).unwrap_or_default(), // 0x006AE581
        pending: queue.front().map(strings).unwrap_or_default(), // 0x006AE632
    }
}

/// The races' table (m2da_base 5), which `CCCreatureStats::SetRacialType` (0x00719EB0) looks the race's name up in
/// (`GdaStore::FindTable(5)`).
pub const RACES_TABLE: i32 = 5;

/// What `CCCreatureStats::SetRacialType` (0x00719EB0, CALL from `CCCreature::SetRacialType` at 0x006A7D74) gives the stats'
/// `RaceName`: the race's row's `Name` (column hash 0xB22D0123) as the string id of the LocString, shown as its text; where
/// the row or cell is missing, the LocString is given the text "Failed race name lookup!".
pub fn race_name(name: Option<f64>, string: impl Fn(u32) -> Option<String>) -> String {
    match name {
        Some(strref) => string(strref as u32).unwrap_or_default(),
        None => FAILED_RACE_NAME.to_owned(),
    }
}

/// The text `SetRacialType` (0x00719EB0) gives `RaceName` when the races table has no name for the race (the wstring it
/// builds before `LocString::AssignText`).
pub const FAILED_RACE_NAME: &str = "Failed race name lookup!";

/// commands.gda, the table (0x5E) `Command::GetDisplayName` 0x00744A80 reads a command's DisplayInGUI, StrRef and Icon from
/// (`CRules::GetBool(0x5e, type, 0x749a882a)` at 0x00744AD0).
pub const COMMANDS_TABLE: i32 = 0x5E;

/// The fraction of the HUD's bars (the app's ui/hud.rs): `current / total`, 0 where the total is not above 0, within 0 and 1.
pub fn fill_of(current: f32, total: f32) -> f32 {
    if total > 0.0 {
        (current / total).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::Invoke;

    /// InvokeCallback 0x0060ED40: the call is `object.method` of the path on the movie named, its argument the rest of the
    /// line trimmed of spaces and tabs (0x0060ED69), always one string (0x0060EDC1).
    #[test]
    fn invoke_callback_0x0060ed40_calls_the_path_with_the_trimmed_rest() {
        let call = Invoke::invoke_callback("PopupLayer.swf _root.DialogBoxCallback0 \t yes no \t").unwrap();
        assert_eq!(call.movie, "popuplayer");
        assert_eq!(
            (call.object.as_str(), call.method.as_str()),
            ("_root", "DialogBoxCallback0")
        );
        assert_eq!(call.argument.as_deref(), Some("yes no"), "only the ends are cut");
    }

    /// InvokeCallback 0x0060ED40: with no argument, or one of only spaces and tabs, the call still passes one string, empty;
    /// a path with no dot is `_root`'s; a text with no path is no call.
    #[test]
    fn invoke_callback_0x0060ed40_passes_an_empty_string_and_roots_a_bare_name() {
        let call = Invoke::invoke_callback("quickbar Quickbar.SwitchWeaponSet").unwrap();
        assert_eq!(
            (call.object.as_str(), call.method.as_str()),
            ("Quickbar", "SwitchWeaponSet")
        );
        assert_eq!(call.argument.as_deref(), Some(""));
        let call = Invoke::invoke_callback("map Refresh  \t ").unwrap();
        assert_eq!((call.object.as_str(), call.method.as_str()), ("_root", "Refresh"));
        assert_eq!(call.argument.as_deref(), Some(""));
        assert_eq!(Invoke::invoke_callback("map"), None);
    }

    /// PlayOutro 0x005119F0 with no movie of the name (FindMovie 0x00511730 gives null, the JZ at 0x00511A02): no call is
    /// made, and there is no outro byte to set.
    #[test]
    fn play_outro_0x005119f0_does_nothing_with_no_movie_of_the_name() {
        assert_eq!(super::play_outro("load_town", None), None);
    }

    /// For a movie found, the one call is `_root.PlayScene` (0x00AF5510) into that movie with the one string argument
    /// "Outro" (0x00AF5504, the count 1 pushed at 0x00511A04).
    #[test]
    fn play_outro_0x005119f0_calls_root_play_scene_with_outro_on_the_movie_found() {
        let mut played = false;
        let call = super::play_outro("savescreen", Some(&mut played)).expect("a movie found is called");
        assert_eq!(call.movie, "savescreen");
        assert_eq!(call.object, super::PLAY_OUTRO_OBJECT);
        assert_eq!(call.method, super::PLAY_OUTRO_METHOD);
        assert_eq!(call.argument.as_deref(), Some(super::PLAY_OUTRO_SCENE));
        // The strings themselves, as the exe holds them.
        assert_eq!(format!("{}.{}", call.object, call.method), "_root.PlayScene");
        assert_eq!(call.argument.as_deref(), Some("Outro"));
    }

    /// The movie's outro byte (+0x101) is set to 1 (0x00511A34) with no test of what it was: a movie whose outro was
    /// played is called again and its byte stays set.
    #[test]
    fn play_outro_0x005119f0_sets_the_outro_byte_whatever_it_was() {
        let mut played = false;
        assert!(super::play_outro("load_light", Some(&mut played)).is_some());
        assert!(played);
        let again = super::play_outro("load_light", Some(&mut played));
        assert!(played);
        assert_eq!(again, super::play_outro("load_light", Some(&mut false)));
        assert!(again.is_some());
    }

    /// InvokeConversationOnNPCLineFinished 0x0068CC60 with the conversation movie loaded: the one call is
    /// `Conversation.OnNPCLineFinished` (0x00B0E070) into it, with no arguments (0x0068CCC1, 0x0068CCC3).
    #[test]
    fn invoke_conversation_on_npc_line_finished_0x0068cc60_tells_the_movie_found() {
        let call = super::invoke_conversation_on_npc_line_finished(&["minimap", super::CONVERSATION_MOVIE])
            .expect("the movie found is called");
        assert_eq!(call.movie, super::CONVERSATION_MOVIE);
        assert_eq!(call.object, super::NPC_LINE_FINISHED_OBJECT);
        assert_eq!(call.method, super::NPC_LINE_FINISHED_METHOD);
        assert_eq!(call.argument, None, "no arguments");
        // The strings themselves, as the exe holds them.
        assert_eq!(call.movie, "conversation");
        assert_eq!(
            format!("{}.{}", call.object, call.method),
            "Conversation.OnNPCLineFinished"
        );
        // An engine call, not a posted stop or a callback with its string.
        assert!(!call.is_stop_movie());
    }

    /// With no movie named "conversation" (FindMovie 0x00511730 null, the JZ at 0x0068CCBF) nothing is called: with no
    /// movies at all, and with only other movies.
    #[test]
    fn invoke_conversation_on_npc_line_finished_0x0068cc60_does_nothing_without_the_movie() {
        assert_eq!(super::invoke_conversation_on_npc_line_finished(&[]), None);
        assert_eq!(
            super::invoke_conversation_on_npc_line_finished(&["minimap", "floatylayer"]),
            None
        );
    }

    /// The movie is found by its exact name (the string at 0x00B0E090, FindMovie's equality at 0x00511785): another
    /// case, an extension or a longer or shorter name is not it, and it is found wherever it stands among the others.
    #[test]
    fn invoke_conversation_on_npc_line_finished_0x0068cc60_finds_the_movie_by_its_exact_name() {
        assert_eq!(super::CONVERSATION_MOVIE, "conversation");
        for near in [
            "Conversation",
            "CONVERSATION",
            "conversation.gfx",
            "conversations",
            "conversatio",
            "",
        ] {
            assert_eq!(
                super::invoke_conversation_on_npc_line_finished(&[near]),
                None,
                "{near:?}"
            );
        }
        for loaded in [
            &["conversation", "minimap"][..],
            &["minimap", "conversation"][..],
            &["minimap", "conversation", "tooltips"][..],
        ] {
            let call = super::invoke_conversation_on_npc_line_finished(loaded).expect("found among the others");
            assert_eq!(call.movie, "conversation");
        }
    }

    /// The function keeps no state: each call that finds the movie makes the same call again.
    #[test]
    fn invoke_conversation_on_npc_line_finished_0x0068cc60_calls_again_each_time() {
        let loaded = [super::CONVERSATION_MOVIE];
        let first = super::invoke_conversation_on_npc_line_finished(&loaded);
        assert!(first.is_some());
        assert_eq!(super::invoke_conversation_on_npc_line_finished(&loaded), first);
        assert_eq!(super::invoke_conversation_on_npc_line_finished(&loaded), first);
    }

    /// `HandleMessage_CharGenGoBackMessage` 0x007192A0 with creation's movie loaded: the one call is `CharGen.GoBack`
    /// (0x00B1744C) into it, with no arguments (the count 0 and null array at 0x007192B7, 0x007192B9).
    #[test]
    fn handle_message_char_gen_go_back_message_0x007192a0_tells_the_movie_found() {
        let (call, _) = super::handle_message_char_gen_go_back_message(true);
        let call = call.expect("the movie found is called");
        assert_eq!(call.movie, super::CHARGEN_MOVIE);
        assert_eq!(call.object, super::CHARGEN_GO_BACK_OBJECT);
        assert_eq!(call.method, super::CHARGEN_GO_BACK_METHOD);
        assert_eq!(call.argument, None, "no arguments");
        assert_eq!(format!("{}.{}", call.object, call.method), "CharGen.GoBack");
    }

    /// With creation's movie not loaded (FindMovie 0x00511730 null, the JZ at 0x007192B5) nothing is called.
    #[test]
    fn handle_message_char_gen_go_back_message_0x007192a0_does_nothing_without_the_movie() {
        assert_eq!(super::handle_message_char_gen_go_back_message(false).0, None);
    }

    /// The handler answers handled either way (AL 1 at 0x007192D4).
    #[test]
    fn handle_message_char_gen_go_back_message_0x007192a0_is_always_handled() {
        assert!(super::handle_message_char_gen_go_back_message(true).1);
        assert!(super::handle_message_char_gen_go_back_message(false).1);
    }

    /// The handler keeps no state: each message that finds the movie makes the same call again.
    #[test]
    fn handle_message_char_gen_go_back_message_0x007192a0_calls_again_each_time() {
        let first = super::handle_message_char_gen_go_back_message(true);
        assert!(first.0.is_some());
        assert_eq!(super::handle_message_char_gen_go_back_message(true), first);
        assert_eq!(super::handle_message_char_gen_go_back_message(true), first);
    }

    /// A drag's fields read empty or zero until a movie fills them, as the constructor leaves them (0x0060DD80).
    #[test]
    fn a_drag_data_field_starts_empty_or_zero() {
        assert_eq!(super::drag_data_default("ItemTag"), Some(""));
        assert_eq!(super::drag_data_default("StackSize"), Some("0"));
        assert_eq!(super::drag_data_default("NoSuchField"), None);
    }

    /// `DragData::DragData` (0x0060DD80) makes its eight string attributes each from an empty wstring (0x004C0D90, then
    /// the ECString attribute 0x00403280): every one reads empty.
    #[test]
    fn drag_data_0x0060dd80_starts_its_eight_strings_empty() {
        for field in [
            "DragImage",
            "ItemTag",
            "RefTemplate",
            "DragSource",
            "OnPickupCallback",
            "OnValidDropCallback",
            "OnInvalidDropCallback",
            "DragAbortAttribute",
        ] {
            assert_eq!(super::drag_data_default(field), Some(""), "{field}");
        }
    }

    /// 0x0060DD80 makes AbilityID and ObjectID as unsigned attributes from 0 (0x004A9730) and StackSize as an int
    /// attribute from 0 (0x00403510).
    #[test]
    fn drag_data_0x0060dd80_starts_its_ids_and_stack_size_at_zero() {
        for field in ["AbilityID", "ObjectID", "StackSize"] {
            assert_eq!(super::drag_data_default(field), Some("0"), "{field}");
        }
    }

    /// 0x0060DD80 makes its six bool attributes from false (0x00478190 with BL 0), which a movie reads as "0".
    #[test]
    fn drag_data_0x0060dd80_starts_its_six_flags_false() {
        for field in [
            "InfiniteStock",
            "OwnedByStore",
            "OwnedByBook",
            "OwnedByInventory",
            "OwnedByQuickbar",
            "Indestructible",
        ] {
            assert_eq!(super::drag_data_default(field), Some("0"), "{field}");
        }
    }

    /// 0x0060DD80 files each attribute under the CRC-32 of its exact UTF-16 name (Crc32Wide 0x004CA9A0 folds no case):
    /// another case, a near name or a name the constructor never made finds nothing.
    #[test]
    fn drag_data_0x0060dd80_files_only_its_seventeen_names_exactly() {
        for field in [
            "itemtag",
            "ITEMTAG",
            "StackSize ",
            "Stacksize",
            "AbilityId",
            "",
            "DragData",
            "Dragging",
            "Owned",
        ] {
            assert_eq!(super::drag_data_default(field), None, "{field:?}");
        }
    }

    /// Deleting a DragData through its second base (0x0060E690) or its third (0x0060E6A0), both to 0x0060E820, destroys every
    /// attribute (~DragData 0x0060E6C0): nothing of one drag outlives it, so the next drag's fields read as the constructor
    /// leaves them (0x0060DD80).
    #[test]
    fn a_deleted_drag_leaves_no_field_to_the_next() {
        let strings = [
            "DragImage",
            "ItemTag",
            "RefTemplate",
            "DragSource",
            "OnPickupCallback",
            "OnValidDropCallback",
            "OnInvalidDropCallback",
            "DragAbortAttribute",
        ];
        let numbers = [
            "AbilityID",
            "ObjectID",
            "StackSize",
            "InfiniteStock",
            "OwnedByStore",
            "OwnedByBook",
            "OwnedByInventory",
            "OwnedByQuickbar",
            "Indestructible",
        ];
        for _drag in 0..2 {
            for field in strings {
                assert_eq!(super::drag_data_default(field), Some(""), "{field}");
            }
            for field in numbers {
                assert_eq!(super::drag_data_default(field), Some("0"), "{field}");
            }
        }
    }

    /// Destroying a DragData (`~DragData` 0x0060E6C0, which ends its 17 attributes and its SmartObject base 0x005C5B30,
    /// through `scalar_deleting_destructor` 0x0060E820, also reached through its interface's thunk 0x0060E6B0) ends the
    /// whole object: no field a drag set outlives it, so every field of the next one reads as the constructor
    /// 0x0060DD80 leaves it, however many drags came before.
    #[test]
    fn a_destroyed_drag_data_leaves_no_field_behind() {
        let strings = [
            "DragImage",
            "ItemTag",
            "RefTemplate",
            "DragSource",
            "OnPickupCallback",
            "OnValidDropCallback",
            "OnInvalidDropCallback",
            "DragAbortAttribute",
        ];
        let numbers = [
            "AbilityID",
            "ObjectID",
            "StackSize",
            "InfiniteStock",
            "OwnedByStore",
            "OwnedByBook",
            "OwnedByInventory",
            "OwnedByQuickbar",
            "Indestructible",
        ];
        for _drag in 0..2 {
            for field in strings {
                assert_eq!(super::drag_data_default(field), Some(""), "{field}");
            }
            for field in numbers {
                assert_eq!(super::drag_data_default(field), Some("0"), "{field}");
            }
        }
    }

    use super::*;

    /// `GUIBookback::Close` (0x00717090) takes scene 0x3B down (the base close, 0x00717093 into 0x00A55910).
    #[test]
    fn close_0x00717090_takes_the_back_down() {
        let mut b = BookBack::default();
        b.book_shown();
        b.close();
        assert!(!b.back_up);
    }

    /// The close puts ShowContents (+0xC0) to 0 (0x007170BB), whatever ShowBookContents had set.
    #[test]
    fn close_0x00717090_hides_the_contents() {
        for contents in [false, true] {
            let mut b = BookBack {
                show_contents: contents,
                back_up: true,
                ..BookBack::default()
            };
            b.close();
            assert!(!b.show_contents);
        }
    }

    /// The close touches the base close, the blur and +0xC0 alone: ShowBlack (+0xD0) and the front scene 0x3C stay.
    #[test]
    fn close_0x00717090_leaves_show_black_and_the_front() {
        for (black, front) in [(false, false), (true, true), (true, false), (false, true)] {
            let mut b = BookBack {
                show_contents: true,
                show_black: black,
                front_up: front,
                back_up: true,
            };
            b.close();
            assert_eq!((b.show_black, b.front_up), (black, front));
        }
    }

    /// `HideBookBack` (0x00717120) runs the close only with ShowBookBack clear: held, the back and its contents stay.
    #[test]
    fn close_0x00717090_is_reached_from_hide_book_back_only_when_not_held() {
        let up = BookBack {
            show_contents: true,
            back_up: true,
            ..BookBack::default()
        };
        let mut held = up;
        held.hide_book_back(true);
        assert_eq!(held, up);
        let mut let_go = up;
        let_go.hide_book_back(false);
        assert!(!let_go.back_up && !let_go.show_contents);
    }

    /// A second close leaves the scene and its contents down.
    #[test]
    fn close_0x00717090_twice_keeps_them_down() {
        let mut b = BookBack {
            show_contents: true,
            back_up: true,
            ..BookBack::default()
        };
        b.close();
        let once = b;
        b.close();
        assert_eq!(b, once);
    }

    /// `HeroInfo::ReadMetaName` (0x006CC090) reads the `.das.met`'s character name (field 0x41A7) into the hero's Name: the
    /// list shows the name as typed, not the folder the character is saved under.
    #[test]
    fn read_meta_name_0x006cc090_is_the_metas_character_name() {
        assert_eq!(read_meta_name("Lyna Mahariel", "LynaMahariel"), "Lyna Mahariel");
        assert_eq!(read_meta_name("Aeducan", "Hero"), "Aeducan");
        let entry = HeroEntry {
            name: read_meta_name("Lyna Mahariel", "LynaMahariel"),
            folder: "LynaMahariel".into(),
            ..Default::default()
        };
        assert_eq!(entry.field(&["Name"]).as_deref(), Some("Lyna Mahariel"));
    }

    /// A `.das.met` with no field 0x41A7 reads the read's default, the empty string (0x006CC0B3), as no `.das.met` at all
    /// leaves Name; `SaveLoadProxy::AddHero` (0x006CEEFF, 0x006CEF0E) then gives the empty Name the character's folder.
    #[test]
    fn read_meta_name_0x006cc090_leaves_an_absent_name_to_the_folder() {
        assert_eq!(read_meta_name("", "Lyna"), "Lyna");
        assert_eq!(read_meta_name("", ""), "");
    }

    /// A genders' table of one row, ID 2, whose `Name` is string 700, as the table's int getter by row ID and column
    /// hash answers it; any other table, row or column has no cell.
    fn gender_name(table: i32, row: i32, column: u32) -> Option<u32> {
        (table == GENDERS_TABLE && row == 2 && column == GENDER_NAME_HASH).then_some(700)
    }

    /// A talk table of string 700 alone.
    fn gender_text(id: u32) -> Option<String> {
        (id == 700).then(|| "Female".to_owned())
    }

    /// `HeroInfo::ReadMetaGender` (0x006CC570) asks the genders' table (92, 0x006CC630) for the row whose ID is the
    /// `.das.met`'s gender (0x006CC64C) in the column of hash 0xB22D0123 (0x006CC647), once.
    #[test]
    fn read_meta_gender_0x006cc570_asks_the_genders_table_for_the_metas_row_and_the_name_column() {
        let asked = std::cell::RefCell::new(Vec::new());
        read_meta_gender(
            2,
            |table, row, column| {
                asked.borrow_mut().push((table, row, column));
                None
            },
            |_| None,
        );
        assert_eq!(*asked.borrow(), [(92, 2, 0xB22D_0123)]);
        assert_eq!((GENDERS_TABLE, GENDER_NAME_HASH), (92, 0xB22D_0123));
    }

    /// The id the getter writes becomes the hero's gender's string (0x006CC655 to 0x006CC66E): the list shows its text.
    #[test]
    fn read_meta_gender_0x006cc570_is_the_string_the_tables_name_cell_names() {
        assert_eq!(read_meta_gender(2, gender_name, gender_text), "Female");
        let entry = HeroEntry {
            gender: read_meta_gender(2, gender_name, gender_text),
            ..Default::default()
        };
        assert_eq!(entry.field(&["Gender"]).as_deref(), Some("Female"));
    }

    /// With no genders' table (`JZ` at 0x006CC63B) or no such row or cell (`JZ` at 0x006CC653) the gender stays the empty
    /// string it was first made (0x006CC599), and no string is looked up.
    #[test]
    fn read_meta_gender_0x006cc570_is_empty_where_the_table_has_no_such_cell() {
        let no_string = |_: u32| -> Option<String> { panic!("no string is looked up without a cell") };
        assert_eq!(read_meta_gender(3, gender_name, no_string), "");
        assert_eq!(read_meta_gender(2, |_, _, _| None, no_string), "");
        // A `.das.met` without the field reads 0 (0x006CC5FB), a row like any other.
        assert_eq!(read_meta_gender(0, gender_name, no_string), "");
    }

    /// An id the talk table has no text for gives a string with no text: the gender is empty.
    #[test]
    fn read_meta_gender_0x006cc570_is_empty_where_the_string_has_no_text() {
        assert_eq!(read_meta_gender(2, |_, _, _| Some(701), gender_text), "");
    }

    /// A classes' table of one row, ID 1, whose `NameStrRef` is string 900, and a row 0 whose is string 901, as the
    /// table's int getter by row ID and column hash answers it; any other table, row or column has no cell.
    fn class_name(table: i32, row: i32, column: u32) -> Option<u32> {
        match (table == CLASSES_TABLE && column == CLASS_NAME_HASH, row) {
            (true, 1) => Some(900),
            (true, 0) => Some(901),
            _ => None,
        }
    }

    /// A talk table of strings 900 and 901.
    fn class_text(id: u32) -> Option<String> {
        match id {
            900 => Some("Warrior".to_owned()),
            901 => Some("Zero".to_owned()),
            _ => None,
        }
    }

    /// `SaveLoadProxy::ReadMetaClass` (0x006CC300) asks the classes' table (3, 0x006CC3C9) for the row whose ID is the
    /// `.das.met`'s class (0x006CC3E1) in the column of hash 0x3273F70D (0x006CC3E3), once.
    #[test]
    fn read_meta_class_0x006cc300_asks_the_classes_table_for_the_metas_row_and_the_name_column() {
        let asked = std::cell::RefCell::new(Vec::new());
        read_meta_class(
            1,
            |table, row, column| {
                asked.borrow_mut().push((table, row, column));
                None
            },
            |_| None,
        );
        assert_eq!(*asked.borrow(), [(CLASSES_TABLE, 1, CLASS_NAME_HASH)]);
        assert_eq!((CLASSES_TABLE, CLASS_NAME_HASH), (3, 0x3273_F70D));
    }

    /// The id the getter writes becomes the hero's class's string (0x006CC3F1 to 0x006CC40D): the list shows its text.
    #[test]
    fn read_meta_class_0x006cc300_is_the_string_the_tables_name_cell_names() {
        let entry = HeroEntry {
            class: read_meta_class(1, class_name, class_text),
            ..Default::default()
        };
        assert_eq!(entry.field(&["Class"]).as_deref(), Some("Warrior"));
    }

    /// With no classes' table (`JZ` at 0x006CC3D2) the class stays the empty string it was first made (0x006CC325), and
    /// no string is looked up.
    #[test]
    fn read_meta_class_0x006cc300_is_empty_without_the_classes_table() {
        let no_string = |_: u32| -> Option<String> { panic!("no string is looked up without a cell") };
        assert_eq!(read_meta_class(1, |_, _, _| None, no_string), "");
    }

    /// With no row of that ID or no `NameStrRef` cell (`JZ` at 0x006CC3EF) the class is empty; an id the talk table has
    /// no text for gives an empty class too.
    #[test]
    fn read_meta_class_0x006cc300_is_empty_where_the_table_has_no_such_cell() {
        let no_string = |_: u32| -> Option<String> { panic!("no string is looked up without a cell") };
        assert_eq!(read_meta_class(7, class_name, no_string), "");
        assert_eq!(read_meta_class(1, |_, _, _| Some(902), class_text), "");
    }

    /// A `.das.met` without the class field reads 0 (0x006CC38B), and row ID 0 is looked up like any other: a table that
    /// has a row 0 names it.
    #[test]
    fn read_meta_class_0x006cc300_looks_up_row_0_for_an_absent_class() {
        assert_eq!(read_meta_class(0, class_name, class_text), "Zero");
    }

    /// A races' table of one row, ID 4, whose `Label` is "Name", as the table's string getter by row ID and column hash
    /// answers it. The label is a column's name whose hash the exe itself holds: `Name` is 0xB22D0123 (0x006CC647).
    fn race_label(table: i32, row: i32, column: u32) -> Option<String> {
        (table == RACES_TABLE && row == 4 && column == RACE_LABEL_HASH).then(|| "Name".to_owned())
    }

    /// A backgrounds' names' table of one row, ID 6, whose cell in the column named `name` is string 800.
    fn background_name(table: i32, row: i32, column: u32) -> Option<u32> {
        (table == BACKGROUND_NAMES_TABLE && row == 6 && column == GENDER_NAME_HASH).then_some(800)
    }

    /// A talk table of string 800 alone.
    fn background_text(id: u32) -> Option<String> {
        (id == 800).then(|| "Dalish Elf".to_owned())
    }

    /// The column the names' table is asked for when the race's label is `label`.
    fn background_column(label: &str) -> u32 {
        let asked = std::cell::Cell::new(None);
        read_meta_background(
            4,
            6,
            |_, _, _| Some(label.to_owned()),
            |_, _, column| {
                asked.set(Some(column));
                None
            },
            |_| None,
        );
        asked.get().expect("the names' table is asked")
    }

    /// `HeroInfo::ReadMetaBackground` (0x006CC6A0) asks the races' table (5, 0x006CC7A1) for the row whose ID is the
    /// `.das.met`'s race (0x006CC7D9) in the column of hash 0xB49CA166 (0x006CC7E7), once.
    #[test]
    fn read_meta_background_0x006cc6a0_asks_the_races_table_for_the_metas_race_and_the_label_column() {
        let asked = std::cell::RefCell::new(Vec::new());
        read_meta_background(
            4,
            6,
            |table, row, column| {
                asked.borrow_mut().push((table, row, column));
                None
            },
            |_, _, _| None,
            |_| None,
        );
        assert_eq!(*asked.borrow(), [(5, 4, 0xB49C_A166)]);
        assert_eq!((RACES_TABLE, RACE_LABEL_HASH), (5, 0xB49C_A166));
    }

    /// The names' table (210, 0x006CC7B4) is asked for the row whose ID is the `.das.met`'s background (`PUSH EBX` at
    /// 0x006CC829) in the column whose hash is the CRC-32 of the label's UTF-16 text (0x006CC820), once: a race labelled
    /// `name` asks for the column whose hash the exe holds for `Name`, and one labelled `label` for 0xB49CA166.
    #[test]
    fn read_meta_background_0x006cc6a0_asks_the_names_table_for_the_metas_background_in_the_labels_column() {
        let asked = std::cell::RefCell::new(Vec::new());
        read_meta_background(
            4,
            6,
            |_, _, _| Some("name".to_owned()),
            |table, row, column| {
                asked.borrow_mut().push((table, row, column));
                None
            },
            |_| None,
        );
        assert_eq!(*asked.borrow(), [(210, 6, 0xB22D_0123)]);
        assert_eq!(BACKGROUND_NAMES_TABLE, 210);
        assert_eq!(background_column("label"), 0xB49C_A166);
    }

    /// The label is lowered before it is hashed (`String::ToLowerAscii` 0x004C3970 at 0x006CC809), A to Z alone
    /// (`CMP AX, 0x19` at 0x004C39FE): any ASCII case names one column, and no other letter is folded.
    #[test]
    fn read_meta_background_0x006cc6a0_lowers_the_labels_a_to_z_alone() {
        for label in ["name", "Name", "NAME", "nAmE"] {
            assert_eq!(background_column(label), GENDER_NAME_HASH, "{label}");
        }
        assert_ne!(background_column("É"), background_column("é"));
        // The hash is of the whole text as it stands: nothing is trimmed.
        assert_ne!(background_column("name "), GENDER_NAME_HASH);
    }

    /// The id the names' table's getter writes becomes the hero's background's string (0x006CC848 to 0x006CC861): the
    /// list shows its text.
    #[test]
    fn read_meta_background_0x006cc6a0_is_the_string_the_names_cell_names() {
        assert_eq!(
            read_meta_background(4, 6, race_label, background_name, background_text),
            "Dalish Elf"
        );
        let entry = HeroEntry {
            background: read_meta_background(4, 6, race_label, background_name, background_text),
            ..Default::default()
        };
        assert_eq!(entry.field(&["Background"]).as_deref(), Some("Dalish Elf"));
        // An id the talk table has no text for gives a string with no text.
        assert_eq!(
            read_meta_background(4, 6, race_label, |_, _, _| Some(801), background_text),
            ""
        );
    }

    /// A race with no label (`JZ` at 0x006CC7FE) leaves the background the empty string it was first made (0x006CC6DC):
    /// the names' table is not asked and no string is looked up.
    #[test]
    fn read_meta_background_0x006cc6a0_is_empty_where_the_race_has_no_label() {
        let no_name = |_: i32, _: i32, _: u32| -> Option<u32> { panic!("no cell is asked for without a label") };
        let no_string = |_: u32| -> Option<String> { panic!("no string is looked up without a label") };
        assert_eq!(read_meta_background(5, 6, race_label, no_name, no_string), "");
        // A `.das.met` without the field reads 0 (0x006CC73F), a row like any other.
        assert_eq!(read_meta_background(0, 6, race_label, no_name, no_string), "");
        // No races' table at all (`JZ` at 0x006CC7C2).
        assert_eq!(read_meta_background(4, 6, |_, _, _| None, no_name, no_string), "");
    }

    /// With no such row or cell in the names' table (`JZ` at 0x006CC846), or no names' table (`JZ` at 0x006CC7CA), the
    /// background stays empty and no string is looked up.
    #[test]
    fn read_meta_background_0x006cc6a0_is_empty_where_the_names_table_has_no_such_cell() {
        let no_string = |_: u32| -> Option<String> { panic!("no string is looked up without a cell") };
        assert_eq!(read_meta_background(4, 7, race_label, background_name, no_string), "");
        assert_eq!(read_meta_background(4, 0, race_label, background_name, no_string), "");
        assert_eq!(read_meta_background(4, 6, race_label, |_, _, _| None, no_string), "");
        // A label naming a column the table lacks finds no cell.
        let other = |_: i32, _: i32, _: u32| Some("Label".to_owned());
        assert_eq!(read_meta_background(4, 6, other, background_name, no_string), "");
    }

    /// The name read is assigned over the destination (wstring operator= at 0x006CC0EB): the Name is the meta's text alone,
    /// with nothing of the folder or a name before it.
    #[test]
    fn read_meta_name_0x006cc090_replaces_the_name_whole() {
        let mut entry = HeroEntry {
            name: "Lyna".into(),
            folder: "Lyna".into(),
            ..Default::default()
        };
        entry.name = read_meta_name("Ana", &entry.folder);
        assert_eq!(entry.name, "Ana");
        assert_eq!(
            read_meta_name(" ", "Lyna"),
            " ",
            "a name of a space is a name, not an absent one"
        );
    }

    /// The Name ReadMetaName fills is only shown: choosing the hero makes its folder current (`ResetForPregame` 0x006D086F,
    /// `ImportHeroFromSave` 0x006D18B4), so a name a folder cannot hold still finds its saves.
    #[test]
    fn read_meta_name_0x006cc090_leaves_the_list_keyed_by_folder() {
        let hero = |character: &str, folder: &str| HeroEntry {
            name: read_meta_name(character, folder),
            folder: folder.into(),
            ..Default::default()
        };
        let mut v = SaveView {
            heroes: vec![hero("Lyna: the Dalish", "Lyna_ the Dalish"), hero("", "Surana")],
            ..Default::default()
        };
        v.reset_for_pregame();
        assert_eq!(v.hero, "Lyna_ the Dalish");
        assert!(!v.import_hero_from_save(1, 0, false, |_| {}, |_| None));
        assert_eq!(v.hero, "Surana");
        assert_eq!(v.heroes[0].name, "Lyna: the Dalish");
        assert_eq!(v.heroes[1].name, "Surana");
    }

    fn attribute_item() -> ItemView {
        ItemView {
            id: 7,
            tag: "gen_im_wep_swd".into(),
            name: "Sword".into(),
            description: "Sharp.".into(),
            icon: "icon_sword".into(),
            base_item: 1,
            slots: 3,
            stack: 2,
            ability: 10,
            cost: 50,
            store_flag: 1,
            damaged: true,
            rune_mask: 12,
            runes: vec![None, None],
            newly_acquired: true,
            irremovable: false,
            indestructible: true,
            ..Default::default()
        }
    }

    /// bitm_base (table 6) with one sized base item: InvSlotWidth 2 and InvSlotHeight 3 at row 1, nothing else.
    struct SizedBase;

    impl crate::world::game::Data for SizedBase {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column, row) {
                (6, "InvSlotWidth", 1) => Some(2),
                (6, "InvSlotHeight", 1) => Some(3),
                _ => None,
            }
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// `CCItem::RegisterDataTree` (0x007546F0): SizeX and SizeY are `CItem::GetInventorySize` (0x00A66570, the call at
    /// 0x0075473A) of the base item, stored at 0x00754771 and 0x00754787: the row's width and height, -1 each where bitm_base
    /// lacks the row.
    #[test]
    fn register_data_tree_0x007546f0_sizes_are_the_base_items_inventory_size() {
        let sized = ItemView {
            size: crate::game::items::get_inventory_size(&SizedBase, 1),
            ..attribute_item()
        };
        assert_eq!(sized.field(&["SizeX"]).as_deref(), Some("2"));
        assert_eq!(sized.field(&["SizeY"]).as_deref(), Some("3"));
        let rowless = ItemView {
            size: crate::game::items::get_inventory_size(&SizedBase, 9),
            ..attribute_item()
        };
        assert_eq!(rowless.field(&["SizeX"]).as_deref(), Some("-1"));
        assert_eq!(rowless.field(&["SizeY"]).as_deref(), Some("-1"));
    }

    /// 0x00754C48: AbilityID is the attribute +0x660 as the item holds it: `NO_ITEM_ABILITY` for none, and 0 or any other
    /// value as it is, not turned into 200000.
    #[test]
    fn register_data_tree_0x007546f0_ability_id_is_the_items_own() {
        for ability in [crate::game::items::can_use::NO_ITEM_ABILITY, 0, 10, -3] {
            let item = ItemView {
                ability,
                ..attribute_item()
            };
            assert_eq!(item.field(&["AbilityID"]), Some(ability.to_string()));
        }
    }

    /// MaterialProgression (+0x50C, 0x00754914) and StackingGroupID (+0x600, 0x00754BE1) are members of the item's tree.
    #[test]
    fn register_data_tree_0x007546f0_names_material_progression_and_stacking_group() {
        let item = ItemView {
            material_progress: 4,
            stacking_group: 17,
            ..attribute_item()
        };
        assert_eq!(item.field(&["MaterialProgression"]).as_deref(), Some("4"));
        assert_eq!(item.field(&["StackingGroupID"]).as_deref(), Some("17"));
    }

    /// BaseItemID (from +0x464, 0x0075473F), MaterialType (+0x4FC, 0x007548AD) and EquippableSlots (0x007547B3, registered at
    /// 0x00754B17) read the item's own values.
    #[test]
    fn register_data_tree_0x007546f0_base_material_and_slots_are_the_items() {
        let item = ItemView {
            material: 8,
            ..attribute_item()
        };
        assert_eq!(item.field(&["BaseItemID"]).as_deref(), Some("1"));
        assert_eq!(item.field(&["MaterialType"]).as_deref(), Some("8"));
        assert_eq!(item.field(&["EquippableSlots"]).as_deref(), Some("3"));
    }

    /// RuneSlotMask (+0x4D8, registered at 0x00754FE7) is the mask the view was given from bitm_base's RuneSlots (0x007547D6).
    #[test]
    fn register_data_tree_0x007546f0_rune_slot_mask_is_the_base_items() {
        assert_eq!(attribute_item().field(&["RuneSlotMask"]).as_deref(), Some("12"));
    }

    /// The flags read 0 or 1 and the numbers as they are: Damaged, Unique, NewlyAcquired, Irremovable, Indestructible,
    /// InfiniteStock, DefaultAmmo (0x00754DE4 to 0x00755183), StackSize, Cost, StoreFlag, RecipeID.
    #[test]
    fn register_data_tree_0x007546f0_flags_and_numbers_read_as_held() {
        let item = ItemView {
            unique: true,
            infinite: false,
            default_ammo: true,
            recipe: 33,
            ..attribute_item()
        };
        for (member, value) in [
            ("Damaged", "1"),
            ("Unique", "1"),
            ("NewlyAcquired", "1"),
            ("Irremovable", "0"),
            ("Indestructible", "1"),
            ("InfiniteStock", "0"),
            ("DefaultAmmo", "1"),
            ("StackSize", "2"),
            ("Cost", "50"),
            ("StoreFlag", "1"),
            ("RecipeID", "33"),
        ] {
            assert_eq!(item.field(&[member]).as_deref(), Some(value), "{member}");
        }
    }

    /// Properties (+0x680, 0x00754EB2), PropertyPowers (+0x69C, 0x00754F19) and RuneSlots (+0x4BC, 0x00754F80) are lists: a
    /// count, then each member by its index; an empty rune slot reads nothing.
    #[test]
    fn register_data_tree_0x007546f0_lists_read_by_index() {
        let item = ItemView {
            properties: vec![1003, 1010],
            powers: vec![2, 5],
            runes: vec![
                None,
                Some(ItemView {
                    id: 40,
                    ..Default::default()
                }),
            ],
            ..attribute_item()
        };
        assert_eq!(item.field(&["Properties"]).as_deref(), Some("2"));
        assert_eq!(item.field(&["Properties", "1"]).as_deref(), Some("1010"));
        assert_eq!(item.field(&["PropertyPowers", "0"]).as_deref(), Some("2"));
        assert_eq!(item.field(&["RuneSlots"]).as_deref(), Some("2"));
        assert_eq!(item.field(&["RuneSlots", "0"]), None);
        assert_eq!(item.field(&["RuneSlots", "1"]).as_deref(), Some("40"));
    }

    /// Description (+0x51C, 0x0075497B) and Icon (+0x570, set from the icon string +0x48C at 0x0075479F and registered at
    /// 0x00754AB0) read the item's description and its icon's name.
    #[test]
    fn register_data_tree_0x007546f0_description_and_icon_are_the_items() {
        let item = attribute_item();
        assert_eq!(item.field(&["Description"]).as_deref(), Some("Sharp."));
        assert_eq!(item.field(&["Icon"]).as_deref(), Some("icon_sword"));
    }

    /// The registrations end with RecipeID (0x0075523C): the base item's Type and ShowMaterial, cached at 0x007547FF and
    /// 0x00754822 under no name, and any other name are no members, nor is anything below a scalar member.
    #[test]
    fn register_data_tree_0x007546f0_names_no_other_member() {
        let item = attribute_item();
        for name in ["Type", "ShowMaterial", "Plot", "sizex", "Size"] {
            assert_eq!(item.field(&[name]), None, "{name}");
        }
        assert_eq!(item.field(&["SizeX", "0"]), None);
        assert_eq!(item.field(&[]), None);
    }

    fn number_at(values: &[Value], i: usize) -> f64 {
        match values[i] {
            Value::Number(n) => n,
            ref v => panic!("value {i} is {v:?}, not a number"),
        }
    }

    /// `GuiExternal::GetItemAttributes` (0x007141F0) chops the id toward zero (control word | 0xC00 at 0x00714230, FISTP at
    /// 0x0071423D): 7.9 asks for item 7, never 8; -0.5 asks for 0.
    #[test]
    fn get_item_attributes_0x007141f0_cuts_the_id_toward_zero() {
        let item = attribute_item();
        let mut asked = Vec::new();
        for id in [7.9, 7.0, 7.4999, -0.5] {
            let found = get_item_attributes(id, |n| {
                asked.push(n);
                (n == 7).then_some(&item)
            });
            assert_eq!(found.is_some(), id >= 7.0, "{id}");
        }
        assert_eq!(asked, [7, 7, 7, 0]);
    }

    /// No item by that id (GetItemById null, 0x00714259): nothing is given.
    #[test]
    fn get_item_attributes_0x007141f0_gives_nothing_without_an_item() {
        assert_eq!(get_item_attributes(3.0, |_| None), None);
        let item = attribute_item();
        assert_eq!(get_item_attributes(8.0, |n| (n == 7).then_some(&item)), None);
    }

    /// 17 values (0x11 at 0x00714512) in the exe's order, each of its kind: numbers at 0, 5 to 10, 12, 13; strings at 1 to 4;
    /// booleans at 11 and 14 to 16.
    #[test]
    fn get_item_attributes_0x007141f0_gives_seventeen_values_in_order() {
        let item = attribute_item();
        let values = get_item_attributes(7.0, |_| Some(&item)).unwrap();
        assert_eq!(values.len(), ITEM_ATTRIBUTE_COUNT);
        assert_eq!(
            values,
            vec![
                Value::Number(7.0),
                Value::String("gen_im_wep_swd".into()),
                Value::String("Sword".into()),
                Value::String("Sharp.".into()),
                Value::String("icon_sword".into()),
                Value::Number(1.0),
                Value::Number(3.0),
                Value::Number(2.0),
                Value::Number(10.0),
                Value::Number(50.0),
                Value::Number(1.0),
                Value::Bool(true),
                Value::Number(2.0),
                Value::Number(12.0),
                Value::Bool(true),
                Value::Bool(false),
                Value::Bool(true),
            ]
        );
    }

    /// The four texts are the item's as they are (0x007142A1 to 0x00714357), empty where it has none.
    #[test]
    fn get_item_attributes_0x007141f0_passes_the_texts_unchanged() {
        let item = ItemView {
            tag: " Mixed Case ".into(),
            name: "Ä name".into(),
            ..Default::default()
        };
        let values = item.item_attributes();
        assert_eq!(values[1], Value::String(" Mixed Case ".into()));
        assert_eq!(values[2], Value::String("Ä name".into()));
        assert_eq!(values[3], Value::String(String::new()));
        assert_eq!(values[4], Value::String(String::new()));
    }

    /// `CCItem::GetDescription` (0x007141A0) copies the item's description (+0x51C) out: GetItemAttributes gives that text
    /// as its value 3, after the name, and the movie's `Description` token reads the same text.
    #[test]
    fn get_description_0x007141a0_gives_the_items_own_description() {
        let item = ItemView {
            name: "Shield".into(),
            description: "A heavy, \"round\" shield.\nIt is old.".into(),
            ..Default::default()
        };
        let values = item.item_attributes();
        assert_eq!(values[2], Value::String("Shield".into()));
        assert_eq!(
            values[3],
            Value::String("A heavy, \"round\" shield.\nIt is old.".into())
        );
        assert_eq!(
            item.field(&["Description"]).as_deref(),
            Some("A heavy, \"round\" shield.\nIt is old.")
        );
        let other = ItemView {
            description: "Light.".into(),
            ..item.clone()
        };
        assert_eq!(other.item_attributes()[3], Value::String("Light.".into()));
    }

    /// `CCItem::GetDescription` (0x007141A0) only reads the item (0x007141BC to 0x007141E3 write only to the caller's
    /// buffer): asking twice gives the same text and leaves the item as it was.
    #[test]
    fn get_description_0x007141a0_leaves_the_item_unchanged() {
        let item = attribute_item();
        let before = item.clone();
        let first = item.item_attributes();
        let second = item.item_attributes();
        assert_eq!(first[3], Value::String("Sharp.".into()));
        assert_eq!(first[3], second[3]);
        assert_eq!(item.field(&["Description"]).as_deref(), Some("Sharp."));
        assert_eq!(item, before);
    }

    /// The base item is the word at +0x464 (MOVZX at 0x0071435B): never negative.
    #[test]
    fn get_item_attributes_0x007141f0_reads_the_base_item_as_a_word() {
        let item = ItemView {
            base_item: 65535,
            ..Default::default()
        };
        assert_eq!(number_at(&item.item_attributes(), 5), 65535.0);
        let item = ItemView {
            base_item: -1,
            ..Default::default()
        };
        assert_eq!(number_at(&item.item_attributes(), 5), 65535.0);
    }

    /// The id, EquippableSlots, ability, trade state, rune count and rune mask add 2^32 when negative (0x00AEAB08 after each
    /// JGE): an ability of -1 is 4294967295.
    #[test]
    fn get_item_attributes_0x007141f0_reads_six_values_unsigned() {
        let item = ItemView {
            id: u32::MAX,
            slots: -1,
            ability: -1,
            store_flag: -2,
            rune_mask: i32::MIN,
            ..Default::default()
        };
        let values = item.item_attributes();
        assert_eq!(number_at(&values, 0), 4_294_967_295.0);
        assert_eq!(number_at(&values, 6), 4_294_967_295.0);
        assert_eq!(number_at(&values, 8), 4_294_967_295.0);
        assert_eq!(number_at(&values, 10), 4_294_967_294.0);
        assert_eq!(number_at(&values, 12), 0.0);
        assert_eq!(number_at(&values, 13), 2_147_483_648.0);
    }

    /// The stack size (+0x5F0) and the cost (+0x5A8) have no such add: a negative one stays negative.
    #[test]
    fn get_item_attributes_0x007141f0_reads_stack_and_cost_signed() {
        let item = ItemView {
            stack: -1,
            cost: -50,
            ..Default::default()
        };
        let values = item.item_attributes();
        assert_eq!(number_at(&values, 7), -1.0);
        assert_eq!(number_at(&values, 9), -50.0);
    }

    /// Damaged (+0x5E0 not 0, SETNZ at 0x00714449), newly acquired (+0x620), irremovable (+0x630) and indestructible
    /// (+0x640) are booleans, each its own.
    #[test]
    fn get_item_attributes_0x007141f0_gives_four_flags_as_booleans() {
        let flags = |v: &[Value]| [v[11].clone(), v[14].clone(), v[15].clone(), v[16].clone()];
        assert_eq!(
            flags(&ItemView::default().item_attributes()),
            [const { Value::Bool(false) }; 4]
        );
        for (i, item) in [
            ItemView {
                damaged: true,
                ..Default::default()
            },
            ItemView {
                newly_acquired: true,
                ..Default::default()
            },
            ItemView {
                irremovable: true,
                ..Default::default()
            },
            ItemView {
                indestructible: true,
                ..Default::default()
            },
        ]
        .iter()
        .enumerate()
        {
            let got = flags(&item.item_attributes());
            for (j, flag) in got.iter().enumerate() {
                assert_eq!(*flag, Value::Bool(i == j), "item {i}, flag {j}");
            }
        }
    }

    /// The rune count (GetRuneSlotCount 0x00753D90) is the slots the item has, filled or empty, apart from the mask
    /// (+0x4D8, 0x007532D0).
    #[test]
    fn get_item_attributes_0x007141f0_counts_rune_slots_apart_from_the_mask() {
        let rune = ItemView {
            id: 21,
            ..Default::default()
        };
        let item = ItemView {
            rune_mask: 5,
            runes: vec![None, Some(rune), None],
            ..Default::default()
        };
        let values = item.item_attributes();
        assert_eq!(number_at(&values, 12), 3.0);
        assert_eq!(number_at(&values, 13), 5.0);
        let none = ItemView {
            rune_mask: 5,
            ..Default::default()
        };
        assert_eq!(number_at(&none.item_attributes(), 12), 0.0);
    }

    /// `CCItem::GetRuneSlotMask` 0x007532D0: the mask is the item's +0x4D8 as it is held (the tail jump to
    /// `Attribute::Get` at 0x007532D6), whatever runes fill its slots or how many it has; `GetItemAttributes` gives it as
    /// value 13, a negative one as its 32-bit unsigned number.
    #[test]
    fn get_rune_slot_mask_0x007532d0_is_the_items_mask_as_held() {
        let rune = ItemView {
            id: 21,
            rune_mask: 9,
            ..Default::default()
        };
        for runes in [
            vec![],
            vec![None],
            vec![Some(rune.clone()), None],
            vec![Some(rune.clone()); 5],
        ] {
            let item = ItemView {
                rune_mask: 6,
                runes,
                ..Default::default()
            };
            assert_eq!(number_at(&item.item_attributes(), 13), 6.0);
        }
        let negative = ItemView {
            rune_mask: -1,
            ..Default::default()
        };
        assert_eq!(number_at(&negative.item_attributes(), 13), 4_294_967_295.0);
        assert_eq!(number_at(&ItemView::default().item_attributes(), 13), 0.0);
    }

    /// The values go to the movie's `_root.ReturnedItemAttributes` (the string at 0x00B16AB4, 0x0071451B).
    #[test]
    fn get_item_attributes_0x007141f0_sets_returned_item_attributes() {
        assert_eq!(RETURNED_ITEM_ATTRIBUTES, "_root.ReturnedItemAttributes");
        assert!(RETURNED_ITEM_ATTRIBUTES.starts_with("_root."));
    }

    /// The 11 attribute names `HeroInfo::HeroInfo` (0x006CCF30) registers, in its order (0x006CD187 to 0x006CD555).
    const HERO_INFO_NAMES: [&str; 11] = [
        "Level",
        "Name",
        "Class",
        "ClassID",
        "Race",
        "Gender",
        "Background",
        "LastPlayed",
        "TimePlayed",
        "LastLocation",
        "Screenshot",
    ];

    fn new_hero(folder: &str) -> HeroEntry {
        HeroEntry {
            folder: folder.into(),
            ..Default::default()
        }
    }

    /// `HeroInfo::HeroInfo` (0x006CCF30) copies the folder it is given into +0x98 (0x006CCFE3), the key choosing the hero
    /// makes current (`ResetForPregame` 0x006D086F), and leaves Name empty: only AddHero fills it afterwards.
    #[test]
    fn hero_info_0x006ccf30_keeps_the_folder_given() {
        let entry = new_hero("Surana");
        assert_eq!(entry.folder, "Surana");
        assert_eq!(
            entry.field(&["Name"]).as_deref(),
            Some(""),
            "the folder is not the name"
        );
        let mut v = SaveView {
            heroes: vec![entry],
            ..Default::default()
        };
        v.reset_for_pregame();
        assert_eq!(v.hero, "Surana");
    }

    /// A save and load screen as it stands open: the mode given, a hero chosen, two heroes and two saves listed, a free slot
    /// named.
    fn open_save_load(mode: i32) -> SaveView {
        SaveView {
            mode,
            hero: "Surana".into(),
            heroes: vec![new_hero("Surana"), new_hero("Tabris")],
            files: vec![SaveEntry::default(), SaveEntry::default()],
            open_slot: 3,
            import_item_issues: true,
            hero_name: None,
        }
    }

    /// The party's hero kept in `folder`, its own name `name`.
    fn party_named(folder: &str, name: &str) -> PartyHero {
        PartyHero {
            folder: folder.into(),
            name: name.into(),
        }
    }

    /// The party's hero kept in `folder`, named as its folder.
    fn party(folder: &str) -> PartyHero {
        party_named(folder, folder)
    }

    /// `SaveLoadProxy::SetMode` 0x006D1A50 on `v` with no party, counting the runs of the refresh it is handed (0x006D1A91)
    /// and the mode that sees.
    fn set_mode_counting(v: &mut SaveView, mode: i32) -> (u32, Option<i32>) {
        let mut runs = 0;
        let mut seen = None;
        v.set_mode(mode, None, |s| {
            runs += 1;
            seen = Some(s.mode);
        });
        (runs, seen)
    }

    /// The mode given is stored (0x006D1A65), whatever its value, from either screen's mode.
    #[test]
    fn set_mode_0x006d1a50_stores_any_mode_given() {
        use crate::gui::panels::saves::{MODE_LOAD, MODE_NONE, MODE_SAVE};
        for from in [MODE_SAVE, MODE_LOAD] {
            for mode in [MODE_NONE, MODE_SAVE, MODE_LOAD, 3, -1, 7] {
                let mut v = open_save_load(from);
                set_mode_counting(&mut v, mode);
                assert_eq!(v.mode, mode);
            }
        }
    }

    /// The load mode (`CMP EAX, 2` at 0x006D1A77) runs ChooseHero then RefreshSaves once and does not clear: the list and
    /// open slot are what the refresh leaves.
    #[test]
    fn set_mode_0x006d1a50_load_mode_chooses_the_hero_and_refreshes() {
        use crate::gui::panels::saves::{MODE_LOAD, MODE_NONE};
        let mut v = open_save_load(MODE_NONE);
        assert_eq!(set_mode_counting(&mut v, MODE_LOAD).0, 1);
        assert_eq!(v.files.len(), 2);
        assert_eq!(v.open_slot, 3);
    }

    /// The save mode (`CMP EAX, 1` at 0x006D1A83) runs the same hero choice and refresh, once, without clearing.
    #[test]
    fn set_mode_0x006d1a50_save_mode_chooses_the_hero_and_refreshes() {
        use crate::gui::panels::saves::{MODE_LOAD, MODE_SAVE};
        let mut v = open_save_load(MODE_LOAD);
        assert_eq!(set_mode_counting(&mut v, MODE_SAVE).0, 1);
        assert_eq!(v.files.len(), 2);
        assert_eq!(v.open_slot, 3);
    }

    /// ChooseHero runs before RefreshSaves (0x006D1A8A before 0x006D1A91), in the save and the load mode: the refresh sees
    /// the hero just chosen, the party's hero where there is one (0x006CBFF2), else the hero list's first (0x006CBF35), not
    /// the one chosen before.
    #[test]
    fn set_mode_0x006d1a50_chooses_the_hero_before_the_refresh() {
        use crate::gui::panels::saves::{MODE_LOAD, MODE_NONE, MODE_SAVE};
        for mode in [MODE_SAVE, MODE_LOAD] {
            let mut v = open_save_load(MODE_NONE);
            let mut seen = Vec::new();
            v.set_mode(mode, Some(party("Aeducan")), |s| seen.push(s.hero.clone()));
            assert_eq!(seen, ["Aeducan"]);
            assert_eq!(v.hero, "Aeducan");

            let mut v = open_save_load(MODE_NONE);
            v.hero = "Mahariel".into();
            let mut seen = Vec::new();
            v.set_mode(mode, None, |s| seen.push(s.hero.clone()));
            assert_eq!(seen, ["Surana"]);
            assert_eq!(v.hero, "Surana");
            assert_eq!(v.heroes.len(), 2);
        }
    }

    /// Modes that do not refresh choose no hero either (0x006D1A86 taken past the call at 0x006D1A8A): the party's hero
    /// given is not taken, for mode 0 and for a mode that is none of the three.
    #[test]
    fn set_mode_0x006d1a50_chooses_no_hero_outside_the_save_and_load_modes() {
        use crate::gui::panels::saves::{MODE_LOAD, MODE_NONE};
        for mode in [MODE_NONE, 3, -1] {
            let mut v = open_save_load(MODE_LOAD);
            v.hero = "Mahariel".into();
            let mut runs = 0;
            v.set_mode(mode, Some(party("Aeducan")), |_| runs += 1);
            assert_eq!(runs, 0);
            assert_eq!(v.hero, "Mahariel");
        }
    }

    /// Mode 0 (`TEST EAX, EAX` at 0x006D1AA2) clears the saves (ClearSaves 0x006D1AA8: open slot -1, list empty), runs no
    /// hero choice or refresh, and keeps the hero and the hero list.
    #[test]
    fn set_mode_0x006d1a50_mode_0_clears_without_refreshing() {
        use crate::gui::panels::saves::{MODE_LOAD, MODE_NONE};
        let mut v = open_save_load(MODE_LOAD);
        assert_eq!(set_mode_counting(&mut v, MODE_NONE).0, 0);
        assert!(v.files.is_empty());
        assert_eq!(v.open_slot, SaveView::CLEARED_SLOT);
        assert_eq!(v.hero, "Surana");
        assert_eq!(v.heroes.len(), 2);
        assert!(v.import_item_issues);
    }

    /// A mode neither 0, 1 nor 2 (0x006D1AA4 taken) only stores itself: no refresh, no clear, the list, open slot and hero
    /// kept.
    #[test]
    fn set_mode_0x006d1a50_another_mode_only_stores_itself() {
        use crate::gui::panels::saves::MODE_SAVE;
        for mode in [3, -1, 100] {
            let mut v = open_save_load(MODE_SAVE);
            assert_eq!(set_mode_counting(&mut v, mode).0, 0);
            assert_eq!(v.mode, mode);
            assert_eq!(v.files.len(), 2);
            assert_eq!(v.open_slot, 3);
            assert_eq!(v.hero, "Surana");
        }
    }

    /// The mode is stored (0x006D1A65) before the refresh runs (0x006D1A91): RefreshSaves sees the new mode, not the old.
    #[test]
    fn set_mode_0x006d1a50_the_refresh_sees_the_new_mode() {
        use crate::gui::panels::saves::{MODE_LOAD, MODE_SAVE};
        let mut v = open_save_load(MODE_SAVE);
        assert_eq!(set_mode_counting(&mut v, MODE_LOAD), (1, Some(MODE_LOAD)));
        let mut v = open_save_load(MODE_LOAD);
        assert_eq!(set_mode_counting(&mut v, MODE_SAVE), (1, Some(MODE_SAVE)));
    }

    /// `GUISaveLoad::Close` 0x0072DFB0 calls `SaveLoadProxy::SetMode` with 0 (`PUSH 0x0` at 0x0072DFC0, stored at
    /// 0x006D1A65): the mode is 0 after, from the save mode and from the load mode.
    #[test]
    fn gui_save_load_close_0x0072dfb0_sets_the_mode_to_0() {
        use crate::gui::panels::saves::{MODE_LOAD, MODE_NONE, MODE_SAVE};
        assert_eq!(MODE_NONE, 0);
        for mode in [MODE_SAVE, MODE_LOAD] {
            let mut v = open_save_load(mode);
            v.gui_save_load_close();
            assert_eq!(v.mode, MODE_NONE);
        }
    }

    /// Mode 0 is SetMode's clear (0x006D1AA4 not taken, `ClearSaves` 0x006CF4E0, `DestroyAll` at 0x006CF534), not its
    /// refresh: the save list is empty after and none is made again.
    #[test]
    fn gui_save_load_close_0x0072dfb0_empties_the_save_list() {
        use crate::gui::panels::saves::{MODE_LOAD, MODE_NONE, MODE_SAVE, ModeEffect, mode_effect};
        assert_eq!(mode_effect(MODE_NONE), ModeEffect::Clear);
        for mode in [MODE_SAVE, MODE_LOAD] {
            let mut v = open_save_load(mode);
            v.gui_save_load_close();
            assert!(v.files.is_empty());
        }
    }

    /// ClearSaves sets OpenSlot (+0x6C) to -1 (`PUSH -0x1` at 0x006CF4EC), whatever free slot it named, and none where it
    /// named none (0).
    #[test]
    fn gui_save_load_close_0x0072dfb0_sets_the_open_slot_to_minus_1() {
        assert_eq!(SaveView::CLEARED_SLOT, -1);
        for open_slot in [3, 0, 500] {
            let mut v = open_save_load(crate::gui::panels::saves::MODE_SAVE);
            v.open_slot = open_slot;
            v.gui_save_load_close();
            assert_eq!(v.open_slot, SaveView::CLEARED_SLOT);
        }
    }

    /// SetMode(0) runs neither ChooseHero nor RefreshSaves (0x006D1A88-0x006D1A91 skipped) and ClearSaves writes the slot
    /// attributes and the list alone: the hero chosen, the hero list and ImportItemIssues stay as they were.
    #[test]
    fn gui_save_load_close_0x0072dfb0_keeps_the_hero_the_hero_list_and_import_item_issues() {
        let mut v = open_save_load(crate::gui::panels::saves::MODE_LOAD);
        v.gui_save_load_close();
        assert_eq!(v.hero, "Surana");
        assert_eq!(
            v.heroes.iter().map(|h| h.folder.as_str()).collect::<Vec<_>>(),
            ["Surana", "Tabris"]
        );
        assert!(v.import_item_issues);
    }

    /// A close of a screen already closed changes nothing more: SetMode(0) again leaves the mode 0, the list empty and the
    /// open slot -1.
    #[test]
    fn gui_save_load_close_0x0072dfb0_twice_is_as_once() {
        let mut v = open_save_load(crate::gui::panels::saves::MODE_SAVE);
        v.gui_save_load_close();
        v.gui_save_load_close();
        assert_eq!(v.mode, crate::gui::panels::saves::MODE_NONE);
        assert!(v.files.is_empty());
        assert_eq!(v.open_slot, SaveView::CLEARED_SLOT);
        assert_eq!(v.hero, "Surana");
    }

    /// `SaveLoadProxy::ClearSaves` 0x006CF4E0 on its own, as SetMode calls it once the mode is stored (0x006D1AA8): it
    /// does not write the mode (+0xAC), only the open slot and the list.
    #[test]
    fn clear_saves_0x006cf4e0_leaves_the_mode_to_its_caller() {
        let mut v = open_save_load(crate::gui::panels::saves::MODE_LOAD);
        v.clear_saves();
        assert_eq!(v.mode, crate::gui::panels::saves::MODE_LOAD);
        assert!(v.files.is_empty());
        assert_eq!(v.open_slot, SaveView::CLEARED_SLOT);
        assert_eq!(v.hero, "Surana");
        assert_eq!(v.heroes.len(), 2);
    }

    /// The mode message's handler 0x006D1C40 on `v` with no party, counting the refresh's runs and the mode that sees.
    fn mode_message_counting(v: &mut SaveView, mode: i32) -> (bool, u32, Option<i32>) {
        let mut runs = 0;
        let mut seen = None;
        let handled = v.handle_message_set_save_load_mode_message(mode, None, |s| {
            runs += 1;
            seen = Some(s.mode);
        });
        (handled, runs, seen)
    }

    /// The message's mode (+4, 0x006D1C44) is what SetMode stores (0x006D1C48, 0x006D1A65), whatever its value.
    #[test]
    fn handle_message_set_save_load_mode_message_0x006d1c40_stores_the_messages_mode() {
        use crate::gui::panels::saves::{MODE_LOAD, MODE_NONE, MODE_SAVE};
        for from in [MODE_NONE, MODE_SAVE, MODE_LOAD] {
            for mode in [MODE_NONE, MODE_SAVE, MODE_LOAD, 3, -1] {
                let mut v = open_save_load(from);
                mode_message_counting(&mut v, mode);
                assert_eq!(v.mode, mode);
            }
        }
    }

    /// The save and load modes choose the hero (the party's, 0x006D1A8A) and then list the saves once (0x006D1A91), the
    /// refresh seeing the new mode and the hero just chosen.
    #[test]
    fn handle_message_set_save_load_mode_message_0x006d1c40_save_and_load_choose_the_hero_and_refresh() {
        use crate::gui::panels::saves::{MODE_LOAD, MODE_NONE, MODE_SAVE};
        for mode in [MODE_SAVE, MODE_LOAD] {
            let mut v = open_save_load(MODE_NONE);
            assert_eq!(mode_message_counting(&mut v, mode), (true, 1, Some(mode)));
            assert_eq!(v.hero, "Surana", "no party: the hero list's first");

            let mut v = open_save_load(MODE_NONE);
            let mut seen = Vec::new();
            v.handle_message_set_save_load_mode_message(mode, Some(party("Aeducan")), |s| {
                seen.push((s.mode, s.hero.clone()))
            });
            assert_eq!(seen, [(mode, "Aeducan".to_owned())]);
            assert_eq!(v.hero, "Aeducan");
        }
    }

    /// Mode 0 clears the saves (ClearSaves 0x006D1AA8): open slot -1, list empty, no refresh, the hero and hero list kept.
    #[test]
    fn handle_message_set_save_load_mode_message_0x006d1c40_mode_0_clears_the_saves() {
        use crate::gui::panels::saves::{MODE_LOAD, MODE_NONE};
        let mut v = open_save_load(MODE_LOAD);
        v.hero = "Mahariel".into();
        let mut runs = 0;
        v.handle_message_set_save_load_mode_message(MODE_NONE, Some(party("Aeducan")), |_| runs += 1);
        assert_eq!(runs, 0);
        assert!(v.files.is_empty());
        assert_eq!(v.open_slot, SaveView::CLEARED_SLOT);
        assert_eq!(v.hero, "Mahariel");
        assert_eq!(v.heroes.len(), 2);
    }

    /// Another mode is only stored: no hero chosen, no refresh, no clear.
    #[test]
    fn handle_message_set_save_load_mode_message_0x006d1c40_another_mode_changes_nothing_else() {
        use crate::gui::panels::saves::MODE_SAVE;
        for mode in [3, -1, 100] {
            let mut v = open_save_load(MODE_SAVE);
            v.hero = "Mahariel".into();
            let mut runs = 0;
            v.handle_message_set_save_load_mode_message(mode, Some(party("Aeducan")), |_| runs += 1);
            assert_eq!(runs, 0);
            assert_eq!(v.mode, mode);
            assert_eq!(v.files.len(), 2);
            assert_eq!(v.open_slot, 3);
            assert_eq!(v.hero, "Mahariel");
        }
    }

    /// The handler answers true (`MOV AL, 0x1` at 0x006D1C4D) whatever the mode, refreshed, cleared or only stored.
    #[test]
    fn handle_message_set_save_load_mode_message_0x006d1c40_is_always_handled() {
        use crate::gui::panels::saves::{MODE_LOAD, MODE_NONE, MODE_SAVE};
        for mode in [MODE_NONE, MODE_SAVE, MODE_LOAD, 3, -1] {
            let mut v = open_save_load(MODE_LOAD);
            assert!(mode_message_counting(&mut v, mode).0);
        }
    }

    /// A save of `kind` at `slot` as the gather answers it.
    fn listed_save(slot: i32, kind: i32) -> crate::gui::views::SaveEntry {
        crate::gui::views::SaveEntry {
            name: format!("{kind}/{slot}"),
            slot,
            kind,
            ..Default::default()
        }
    }

    /// A view in `mode` with the hero `folder` chosen (none where empty) and an old list and open slot.
    fn refreshing(mode: i32, folder: &str) -> SaveView {
        SaveView {
            mode,
            hero: folder.into(),
            files: vec![listed_save(7, 0), listed_save(8, 0)],
            open_slot: 9,
            ..Default::default()
        }
    }

    /// "New Save" as the caller makes it (slot -1, 0x006D12F2).
    fn new_save(folder: &str) -> crate::gui::views::SaveEntry {
        crate::gui::views::SaveEntry {
            name: "New Save".into(),
            slot: -1,
            hero: folder.into(),
            ..Default::default()
        }
    }

    fn names(v: &SaveView) -> Vec<&str> {
        v.files.iter().map(|e| e.name.as_str()).collect()
    }

    /// `RefreshSaves` 0x006D1160 calls `ClearSaves` (0x006D1191) first: nothing listed before survives, only what the gather
    /// answers is listed.
    #[test]
    fn refresh_saves_0x006d1160_drops_the_old_list_first() {
        let mut v = refreshing(crate::gui::panels::saves::MODE_LOAD, "Surana");
        v.refresh_saves(|_, _| vec![listed_save(1, 1)], new_save);
        assert_eq!(names(&v), ["1/1"]);
        let mut v = refreshing(crate::gui::panels::saves::MODE_LOAD, "Surana");
        v.refresh_saves(|_, _| Vec::new(), new_save);
        assert!(v.files.is_empty());
    }

    /// 0x006D11A5: with no current hero (CurrentHero +0xBC empty) the refresh ends after the clear: nothing gathered, the
    /// list empty and OpenSlot -1, and the save mode gets no New Save entry.
    #[test]
    fn refresh_saves_0x006d1160_with_no_hero_leaves_the_list_cleared() {
        for mode in [
            crate::gui::panels::saves::MODE_SAVE,
            crate::gui::panels::saves::MODE_LOAD,
        ] {
            let mut v = refreshing(mode, "");
            let mut gathered = false;
            v.refresh_saves(
                |_, _| {
                    gathered = true;
                    vec![listed_save(1, 0)]
                },
                new_save,
            );
            assert!(!gathered, "mode {mode}");
            assert!(v.files.is_empty(), "mode {mode}");
            assert_eq!(v.open_slot, SaveView::CLEARED_SLOT, "mode {mode}");
        }
    }

    /// 0x006D11B4: a hero chosen sets OpenSlot to 1; with its folder (CurrentHeroDir +0xE4) empty nothing is gathered
    /// (0x006D1200) and OpenSlot stays 1.
    #[test]
    fn refresh_saves_0x006d1160_with_no_folder_keeps_open_slot_1() {
        let mut v = refreshing(crate::gui::panels::saves::MODE_LOAD, "");
        v.hero_name = Some("Lyna".into());
        let mut gathered = false;
        v.refresh_saves(
            |_, _| {
                gathered = true;
                vec![listed_save(1, 0)]
            },
            new_save,
        );
        assert!(!gathered);
        assert!(v.files.is_empty());
        assert_eq!(v.open_slot, SaveView::REFRESHED_SLOT);
    }

    /// 0x006D1217 and 0x006D122A: the hero's folder is gathered and OpenSlot takes kind 0's free manual slot, in the load
    /// mode as in the save mode: the lowest from 1 no listed manual save has (`GatherSaves` 0x006D0FB9), a gap first, and
    /// the saves of the kinds 1 to 3 take none of them.
    #[test]
    fn refresh_saves_0x006d1160_open_slot_is_the_free_manual_slot_in_every_mode() {
        for mode in [
            crate::gui::panels::saves::MODE_SAVE,
            crate::gui::panels::saves::MODE_LOAD,
        ] {
            let mut v = refreshing(mode, "Surana");
            let mut folder = String::new();
            v.refresh_saves(
                |hero, _| {
                    folder = hero.to_owned();
                    vec![
                        listed_save(4, 0),
                        listed_save(1, 0),
                        listed_save(2, 0),
                        listed_save(3, 1),
                        listed_save(3, 2),
                        listed_save(3, 3),
                    ]
                },
                new_save,
            );
            assert_eq!(folder, "Surana");
            assert_eq!(v.open_slot, 3, "mode {mode}");

            let mut v = refreshing(mode, "Surana");
            v.refresh_saves(|_, _| vec![listed_save(1, 1), listed_save(1, 2)], new_save);
            assert_eq!(v.open_slot, 1, "mode {mode}");
        }
    }

    /// 0x006D120F: the 0 stored before kind 0's gather stays where every slot short of `MANUAL_SLOT_END` (0x1F5,
    /// 0x006D0AB3) is taken, and OpenSlot takes it; with slot 500 alone free, that.
    #[test]
    fn refresh_saves_0x006d1160_open_slot_is_0_with_every_manual_slot_taken() {
        let end = crate::gui::panels::saves::MANUAL_SLOT_END as i32;
        let mut v = refreshing(crate::gui::panels::saves::MODE_SAVE, "Surana");
        v.refresh_saves(|_, _| (1..end - 1).map(|n| listed_save(n, 0)).collect(), new_save);
        assert_eq!(v.open_slot, end - 1);
        let mut v = refreshing(crate::gui::panels::saves::MODE_SAVE, "Surana");
        v.refresh_saves(|_, _| (1..end).map(|n| listed_save(n, 0)).collect(), new_save);
        assert_eq!(v.open_slot, 0);
    }

    /// 0x006D123A: the save mode gathers the manual saves alone (kind 0), any other mode the kinds 1 to 3 too.
    #[test]
    fn refresh_saves_0x006d1160_gathers_every_kind_but_in_the_save_mode() {
        for (mode, every_kind) in [
            (crate::gui::panels::saves::MODE_SAVE, false),
            (crate::gui::panels::saves::MODE_LOAD, true),
            (crate::gui::panels::saves::MODE_NONE, true),
        ] {
            let mut v = refreshing(mode, "Surana");
            let mut asked = None;
            v.refresh_saves(
                |_, all| {
                    asked = Some(all);
                    Vec::new()
                },
                new_save,
            );
            assert_eq!(asked, Some(every_kind), "mode {mode}");
        }
    }

    /// 0x006D12B1 and 0x006D13FE: the save mode puts New Save (slot -1, kind 0) first, before the gathered saves, and with
    /// an empty folder too; the load mode adds none. New Save's -1 takes no manual slot: OpenSlot is the gathered saves'.
    #[test]
    fn refresh_saves_0x006d1160_new_save_goes_first_in_the_save_mode_alone() {
        let mut v = refreshing(crate::gui::panels::saves::MODE_SAVE, "Surana");
        v.refresh_saves(|_, _| vec![listed_save(2, 0), listed_save(1, 0)], new_save);
        assert_eq!(names(&v), ["New Save", "0/2", "0/1"]);
        assert_eq!((v.files[0].slot, v.files[0].kind), (-1, 0));
        assert_eq!(v.files[0].hero, "Surana");
        assert_eq!(v.open_slot, 3);

        let mut v = refreshing(crate::gui::panels::saves::MODE_SAVE, "");
        v.hero_name = Some("Lyna".into());
        v.refresh_saves(|_, _| vec![listed_save(2, 0)], new_save);
        assert_eq!(names(&v), ["New Save"]);
        assert_eq!(v.open_slot, SaveView::REFRESHED_SLOT);

        let mut v = refreshing(crate::gui::panels::saves::MODE_LOAD, "Surana");
        v.refresh_saves(|_, _| vec![listed_save(2, 0)], new_save);
        assert_eq!(names(&v), ["0/2"]);
    }

    /// The callers choose the hero before the refresh (`ChooseHeroAndRefreshSaves` 0x006D15D0): the folder gathered is the
    /// one just chosen, and the hero list itself is left as it is.
    #[test]
    fn refresh_saves_0x006d1160_after_choose_hero_gathers_the_chosen_folder() {
        let mut v = refreshing(crate::gui::panels::saves::MODE_LOAD, "Cousland");
        v.heroes = ["Tabris", "Surana"]
            .map(|f| HeroEntry {
                name: f.into(),
                ..new_hero(f)
            })
            .into();
        let mut folder = String::new();
        v.choose_hero_and_refresh_saves(None, |s| {
            s.refresh_saves(
                |hero, _| {
                    folder = hero.to_owned();
                    Vec::new()
                },
                new_save,
            )
        });
        assert_eq!(folder, "Tabris");
        assert_eq!(v.heroes.len(), 2);
    }

    /// `ChooseHeroAndRefreshSaves` 0x006D15D0 calls `ChooseHero` (0x006D15D3) and `RefreshSaves` (0x006D15DB), never
    /// `RefreshHeroes` 0x006CFB60: the hero list is not made again nor changed, and its first hero as it stands is chosen.
    #[test]
    fn choose_hero_and_refresh_saves_0x006d15d0_keeps_the_hero_list_as_it_is() {
        let mut v = open_save_load(crate::gui::panels::saves::MODE_LOAD);
        v.hero = "Cousland".into();
        v.heroes = vec![new_hero("Tabris"), new_hero("Surana")];
        v.choose_hero_and_refresh_saves(None, |_| {});
        assert_eq!(v.hero, "Tabris");
        let folders: Vec<&str> = v.heroes.iter().map(|h| h.folder.as_str()).collect();
        assert_eq!(folders, ["Tabris", "Surana"]);
        assert_eq!(v.mode, crate::gui::panels::saves::MODE_LOAD, "the mode is not touched");
        // The function itself clears nothing: the saves and the open slot change only by what RefreshSaves does.
        assert_eq!((v.files.len(), v.open_slot), (2, 3));
    }

    /// 0x006D15D0's first call is `ChooseHero` (0x006D15D3): the list's first hero is chosen, the party's hero over it where
    /// there is one, and an empty list with no party hero keeps the one chosen before.
    #[test]
    fn choose_hero_and_refresh_saves_0x006d15d0_chooses_the_hero_as_choose_hero_does() {
        let mut v = open_save_load(crate::gui::panels::saves::MODE_LOAD);
        v.hero = "Tabris".into();
        v.choose_hero_and_refresh_saves(None, |_| {});
        assert_eq!(v.hero, "Surana", "the list's first");
        v.choose_hero_and_refresh_saves(Some(party("Aeducan")), |_| {});
        assert_eq!(v.hero, "Aeducan", "the party's hero over the list's first");
        v.heroes.clear();
        v.choose_hero_and_refresh_saves(None, |_| {});
        assert_eq!(v.hero, "Aeducan", "an empty list keeps the choice");
    }

    /// No branch lies between the two calls (0x006D15D3 to 0x006D15DB): `RefreshSaves` runs exactly once each time, also
    /// where the choice did not change the hero or had nothing to choose from.
    #[test]
    fn choose_hero_and_refresh_saves_0x006d15d0_refreshes_the_saves_once_whatever_was_chosen() {
        let mut runs = 0;
        let mut v = open_save_load(crate::gui::panels::saves::MODE_SAVE);
        v.choose_hero_and_refresh_saves(None, |_| runs += 1);
        assert_eq!(runs, 1, "the hero chosen is the one already current");
        v.choose_hero_and_refresh_saves(Some(party("Tabris")), |_| runs += 1);
        assert_eq!(runs, 2);
        v.heroes.clear();
        v.choose_hero_and_refresh_saves(None, |_| runs += 1);
        assert_eq!(runs, 3, "an empty list and no party hero");
    }

    /// `RefreshSaves` (the jump at 0x006D15DB) comes after `ChooseHero` (0x006D15D3) on the same proxy: the hero it lists
    /// the saves of is the one just chosen, not the one before, and what it writes stays on the view.
    #[test]
    fn choose_hero_and_refresh_saves_0x006d15d0_refreshes_after_the_choice_on_the_same_proxy() {
        let mut v = open_save_load(crate::gui::panels::saves::MODE_LOAD);
        v.hero = "Cousland".into();
        let mut seen = Vec::new();
        v.choose_hero_and_refresh_saves(None, |s| {
            seen.push(s.hero.clone());
            s.files.clear();
        });
        v.choose_hero_and_refresh_saves(Some(party("Mahariel")), |s| seen.push(s.hero.clone()));
        assert_eq!(seen, ["Surana", "Mahariel"]);
        assert!(v.files.is_empty(), "the refresh acts on the view itself");
    }

    /// `ChooseHero` 0x006CBF10 out of play: the list's first hero becomes the current one (0x006CBF35), its Name into
    /// CurrentHero (0x006CBF74) and its folder into CurrentHeroDir (0x006CBFCA).
    #[test]
    fn choose_hero_0x006cbf10_takes_the_lists_first_out_of_play() {
        let mut v = SaveView {
            hero: "Tabris".into(),
            heroes: vec![
                listed("Lyna: the Dalish", "Lyna_ the Dalish"),
                listed("Tabris", "Tabris"),
            ],
            ..Default::default()
        };
        v.choose_hero(None);
        assert_eq!(v.hero, "Lyna_ the Dalish", "CurrentHeroDir");
        assert_eq!(v.current_hero(), "Lyna: the Dalish", "CurrentHero");
    }

    /// `ChooseHero` 0x006CBF10 with an empty list and no game: both CurrentHero and CurrentHeroDir stay as chosen before
    /// (0x006CBF27 and 0x006CBF35 jump to 0x006CBFCC, 0x006CBFD9 leaves), unlike `ResetForPregame`, which empties them.
    #[test]
    fn choose_hero_0x006cbf10_an_empty_list_keeps_the_hero_chosen_before() {
        let mut v = open_save_load(crate::gui::panels::saves::MODE_LOAD);
        v.heroes.clear();
        v.choose_hero(None);
        assert_eq!(v.hero, "Surana");
        assert_eq!(v.current_hero(), "Surana");
        // A name the party's hero gave CurrentHero stays too.
        v.choose_hero(Some(party_named("Lyna_ the Dalish", "Lyna: the Dalish")));
        v.choose_hero(None);
        assert_eq!(v.hero, "Lyna_ the Dalish");
        assert_eq!(v.current_hero(), "Lyna: the Dalish");
        v.reset_for_pregame();
        assert_eq!(v.hero, "");
        assert_eq!(v.current_hero(), "");
    }

    /// In play (0x006CBFD9, 0x006CBFF2) CurrentHero is the hero object's own name (0x006CC016), not the folder and not the
    /// Name a listed hero of that folder has.
    #[test]
    fn choose_hero_0x006cbf10_current_hero_is_the_party_heros_own_name() {
        let mut v = SaveView {
            heroes: vec![listed("Surana", "Surana")],
            ..Default::default()
        };
        v.choose_hero(Some(party_named("Lyna_ the Dalish", "Lyna: the Dalish")));
        assert_eq!(v.hero, "Lyna_ the Dalish");
        assert_eq!(
            v.current_hero(),
            "Lyna: the Dalish",
            "unlisted: its own name, not the folder"
        );
        v.heroes.push(listed("Old name", "Lyna_ the Dalish"));
        v.choose_hero(Some(party_named("Lyna_ the Dalish", "Lyna: the Dalish")));
        assert_eq!(
            v.current_hero(),
            "Lyna: the Dalish",
            "listed: its own name, not the list's"
        );
    }

    /// In play the party's hero is written after the list's first (0x006CBF74 and 0x006CBFCA, then 0x006CC016 and
    /// 0x006CC036), so it is the one left, with heroes listed or none.
    #[test]
    fn choose_hero_0x006cbf10_the_party_hero_wins_over_the_lists_first() {
        for heroes in [
            vec![listed("Surana: mage", "Surana_ mage"), listed("Tabris", "Tabris")],
            vec![],
        ] {
            let mut v = SaveView {
                hero: "Mahariel".into(),
                heroes,
                ..Default::default()
            };
            v.choose_hero(Some(party_named("Aedan_ Cousland", "Aedan: Cousland")));
            assert_eq!(v.hero, "Aedan_ Cousland", "CurrentHeroDir");
            assert_eq!(v.current_hero(), "Aedan: Cousland", "CurrentHero");
        }
    }

    /// `SetMode` (0x006D1A8A) and `ChooseHeroAndRefreshSaves` (0x006D15D3) list the saves after the choice: the refresh
    /// sees the party's hero's folder and name in play, the list's first out of play.
    #[test]
    fn choose_hero_0x006cbf10_the_callers_refresh_sees_the_hero_chosen() {
        let mut v = SaveView {
            heroes: vec![listed("Surana: mage", "Surana_ mage")],
            ..Default::default()
        };
        let mut seen = Vec::new();
        let mut see = |s: &mut SaveView| seen.push((s.hero.clone(), s.current_hero().to_owned()));
        v.set_mode(
            crate::gui::panels::saves::MODE_LOAD,
            Some(party_named("Aedan_ Cousland", "Aedan: Cousland")),
            &mut see,
        );
        v.choose_hero_and_refresh_saves(None, &mut see);
        assert_eq!(
            seen,
            [
                ("Aedan_ Cousland".to_owned(), "Aedan: Cousland".to_owned()),
                ("Surana_ mage".to_owned(), "Surana: mage".to_owned()),
            ]
        );
    }

    /// The list's first, taken again out of play (0x006CBF74), puts its Name over a name the party's hero gave CurrentHero.
    #[test]
    fn choose_hero_0x006cbf10_out_of_play_the_lists_name_replaces_the_party_heros() {
        let mut v = SaveView {
            heroes: vec![listed("Surana", "Surana")],
            ..Default::default()
        };
        v.choose_hero(Some(party_named("Tabris_", "Tabris!")));
        assert_eq!(v.current_hero(), "Tabris!");
        v.choose_hero(None);
        assert_eq!(v.hero, "Surana");
        assert_eq!(v.current_hero(), "Surana");
    }

    /// `ImportHeroFromSave` (0x006D1850) writes the listed entry's Name into CurrentHero (0x006D18B4) over a name
    /// `ChooseHero`'s party step gave it.
    #[test]
    fn choose_hero_0x006cbf10_then_an_import_takes_the_listed_name() {
        let mut v = SaveView {
            heroes: vec![
                listed("Surana", "Surana"),
                listed("Lyna: the Dalish", "Lyna_ the Dalish"),
            ],
            ..Default::default()
        };
        v.choose_hero(Some(party_named("Tabris_", "Tabris!")));
        assert!(!v.import_hero_from_save(1, 0, false, |_| {}, |_| None));
        assert_eq!(v.hero, "Lyna_ the Dalish");
        assert_eq!(v.current_hero(), "Lyna: the Dalish");
    }

    /// ChooseHero only reads the hero list (no `RefreshHeroes`, no write to +0x150's entries): in and out of play the list
    /// is the same after, in the same order.
    #[test]
    fn choose_hero_0x006cbf10_leaves_the_hero_list() {
        let mut v = SaveView {
            heroes: vec![listed("Tabris", "Tabris"), listed("Surana", "Surana")],
            ..Default::default()
        };
        v.choose_hero(None);
        v.choose_hero(Some(party_named("Aeducan", "Aeducan")));
        let list: Vec<(&str, &str)> = v.heroes.iter().map(|h| (h.name.as_str(), h.folder.as_str())).collect();
        assert_eq!(list, [("Tabris", "Tabris"), ("Surana", "Surana")]);
    }

    /// A listed hero of `name` (HeroInfo +0x70) kept in `folder` (+0x98).
    fn listed(name: &str, folder: &str) -> HeroEntry {
        HeroEntry {
            name: name.into(),
            folder: folder.into(),
            ..Default::default()
        }
    }

    /// A save listed for loading from `load`.
    fn save_at(load: &str) -> SaveEntry {
        SaveEntry {
            load: load.into(),
            ..Default::default()
        }
    }

    /// `ImportHeroFromSave` (0x006D1850) clears ImportItemIssues (+0x170) first (0x006D1863, notice at 0x006D186D),
    /// whether the call then loads nothing, fails or imports.
    #[test]
    fn import_hero_from_save_0x006d1850_clears_import_item_issues_first() {
        let mut v = SaveView {
            heroes: vec![listed("Aeducan", "Aeducan")],
            ..Default::default()
        };
        v.set_flag_0x170(true);
        assert!(!v.import_hero_from_save(0, 0, false, |_| {}, |_| unreachable!("no saves listed")));
        assert!(!v.import_item_issues, "cleared with nothing loaded");

        v.files = vec![save_at("Aeducan/Slot_1")];
        v.set_flag_0x170(true);
        assert!(!v.import_hero_from_save(0, 0, false, |_| {}, |_| None));
        assert!(!v.import_item_issues, "cleared when the import fails");

        v.set_flag_0x170(true);
        assert!(v.import_hero_from_save(0, 0, false, |_| {}, |_| Some("Aeducan".into())));
        assert!(!v.import_item_issues, "cleared when the import succeeds");
    }

    /// `ImportHeroFromSave` (0x006D1850): the entry at the hero index becomes the current hero, CurrentHeroDir its folder
    /// (+0x98, 0x006D1903) and CurrentHero its Name (+0x70, 0x006D18B4), even when the load that follows fails.
    #[test]
    fn import_hero_from_save_0x006d1850_makes_the_chosen_hero_current() {
        let mut v = SaveView {
            hero: "Aeducan".into(),
            heroes: vec![
                listed("Aeducan", "Aeducan"),
                listed("Lyna: the Dalish", "Lyna_ the Dalish"),
            ],
            files: vec![save_at("Lyna_ the Dalish/Slot_1")],
            ..Default::default()
        };
        assert!(!v.import_hero_from_save(1, 0, false, |_| {}, |_| None));
        assert_eq!(v.hero, "Lyna_ the Dalish", "CurrentHeroDir");
        assert_eq!(v.current_hero(), "Lyna: the Dalish", "CurrentHero");
    }

    /// `ImportHeroFromSave` (0x006D1850): with the refresh argument set (0x006D1905), `RefreshSaves` (0x006D1160, the call at
    /// 0x006D190E) runs after the hero is chosen, so it lists the new hero's saves and the save index is read from that
    /// list; unset, the list is not made again.
    #[test]
    fn import_hero_from_save_0x006d1850_lists_the_chosen_heros_saves_when_asked() {
        let mut v = SaveView {
            hero: "Aeducan".into(),
            heroes: vec![listed("Aeducan", "Aeducan"), listed("Surana", "Surana")],
            files: vec![save_at("Aeducan/Slot_1")],
            ..Default::default()
        };
        let mut listed_for = None;
        let mut asked = None;
        assert!(v.import_hero_from_save(
            1,
            0,
            true,
            |v| {
                listed_for = Some(v.hero.clone());
                v.files = vec![save_at(&format!("{}/Slot_2", v.hero))];
            },
            |e| {
                asked = Some(e.load.clone());
                Some("Surana".into())
            },
        ));
        assert_eq!(
            listed_for.as_deref(),
            Some("Surana"),
            "the saves listed are the chosen hero's"
        );
        assert_eq!(
            asked.as_deref(),
            Some("Surana/Slot_2"),
            "the save is read from the list made again"
        );

        let mut asked = None;
        assert!(v.import_hero_from_save(
            0,
            0,
            false,
            |_| unreachable!("not asked to list again"),
            |e| {
                asked = Some(e.load.clone());
                Some("Aeducan".into())
            },
        ));
        assert_eq!(asked.as_deref(), Some("Surana/Slot_2"), "the list is left as it was");
    }

    /// `ImportHeroFromSave` (0x006D1850): an empty save list (0x006D1925, 0x006D192F) or a save index at or past its length
    /// (0x006D194E) answers false with nothing loaded; the chosen hero stays current.
    #[test]
    fn import_hero_from_save_0x006d1850_loads_nothing_past_the_saves() {
        let mut v = SaveView {
            heroes: vec![listed("Aeducan", "Aeducan"), listed("Surana", "Surana")],
            ..Default::default()
        };
        assert!(!v.import_hero_from_save(1, 0, false, |_| {}, |_| unreachable!("no saves listed")));
        assert_eq!(v.hero, "Surana");
        v.files = vec![save_at("Surana/Slot_1"), save_at("Surana/Slot_2")];
        assert!(!v.import_hero_from_save(1, 2, false, |_| {}, |_| unreachable!("the index is the length")));
        assert!(!v.import_hero_from_save(1, 7, false, |_| {}, |_| unreachable!("the index is past the length")));
        assert_eq!(v.hero, "Surana");
    }

    /// `ImportHeroFromSave` (0x006D1850): the save loaded is the one at the save index (`At` at 0x006D1983 and 0x006D1991);
    /// a failed load, parse or import (0x006D19C5, 0x006D19D0, 0x006D19EB) answers false and leaves CurrentHeroDir the
    /// chosen hero's folder.
    #[test]
    fn import_hero_from_save_0x006d1850_loads_the_save_at_the_index() {
        let mut v = SaveView {
            heroes: vec![listed("Surana", "Surana")],
            files: vec![save_at("Surana/Slot_1"), save_at("Surana/Slot_2")],
            ..Default::default()
        };
        let mut asked = None;
        let found = v.import_hero_from_save(
            0,
            1,
            false,
            |_| {},
            |e| {
                asked = Some(e.load.clone());
                None
            },
        );
        assert!(!found);
        assert_eq!(asked.as_deref(), Some("Surana/Slot_2"));
        assert_eq!(v.hero, "Surana", "a failed import leaves the chosen hero's folder");
    }

    /// `ImportHeroFromSave` (0x006D1850): a done import makes the folder made for the imported hero (`CreateCharacterFolder`
    /// 0x00645FC0) CurrentHeroDir (0x006D1A2C) and answers true (0x006D1A2E). The save's folder name is emptied first
    /// (0x006D1A00), so the folder is an unused one (`MakeNewHeroFolderName` 0x00645A60, the call at 0x00645FFC): not the
    /// folder of the hero imported from, which has its saves.
    #[test]
    fn import_hero_from_save_0x006d1850_a_done_import_makes_its_folder_current() {
        use crate::gui::panels::saves::make_new_hero_folder_name;
        let mut v = SaveView {
            heroes: vec![listed("Surana", "Surana")],
            files: vec![save_at("Surana/Slot_1")],
            ..Default::default()
        };
        let made = v.import_hero_from_save(
            0,
            0,
            false,
            |_| {},
            |_| Some(make_new_hero_folder_name("Surana", |name| name == "Surana")),
        );
        assert!(made);
        assert_eq!(v.hero, "Surana1", "CurrentHeroDir is the new folder");
    }

    /// `ResetForPregame` (0x006D0720) with no hero listed: CurrentHero and CurrentHeroDir are both set empty (0x006D077C,
    /// 0x006D07BA) and the list's tests (0x006D07DB, 0x006D07E9) skip the rest: the hero chosen before is gone.
    #[test]
    fn reset_for_pregame_0x006d0720_an_empty_list_leaves_both_empty() {
        let mut v = SaveView {
            hero: "Cousland".into(),
            ..Default::default()
        };
        v.reset_for_pregame();
        assert_eq!(v.hero, "", "CurrentHeroDir");
        assert_eq!(v.current_hero(), "", "CurrentHero");
    }

    /// `ResetForPregame` (0x006D0720): CurrentHeroDir takes the first entry's folder (+0x98, 0x006D086F) and CurrentHero its
    /// Name (+0x70's string, 0x006D0824), which differ for a name a folder cannot hold.
    #[test]
    fn reset_for_pregame_0x006d0720_takes_the_first_heros_name_and_folder() {
        let mut v = SaveView {
            heroes: vec![
                listed("Lyna: the Dalish", "Lyna_ the Dalish"),
                listed("Surana", "Surana"),
            ],
            ..Default::default()
        };
        v.reset_for_pregame();
        assert_eq!(v.hero, "Lyna_ the Dalish");
        assert_eq!(v.current_hero(), "Lyna: the Dalish");
    }

    /// `ResetForPregame` (0x006D0720) reads only the list's first entry (`MOV EAX, [ESI + 0x4]` at 0x006D0808, then
    /// 0x006D0854): a hero chosen before that is listed further down is not kept.
    #[test]
    fn reset_for_pregame_0x006d0720_takes_the_first_not_the_one_chosen_before() {
        let mut v = SaveView {
            hero: "Tabris".into(),
            heroes: vec![listed("Aeducan", "Aeducan"), listed("Tabris", "Tabris")],
            ..Default::default()
        };
        v.reset_for_pregame();
        assert_eq!(v.hero, "Aeducan");
        assert_eq!(v.current_hero(), "Aeducan");
    }

    /// `ResetForPregame` (0x006D0720) runs `RefreshHeroes(0)` (0x006D074B) before it chooses: the choice is the first of the
    /// list as it then stands, not of the one before it was made again.
    #[test]
    fn reset_for_pregame_0x006d0720_chooses_from_the_list_made_again() {
        let mut v = SaveView {
            heroes: vec![listed("Aeducan", "Aeducan")],
            ..Default::default()
        };
        v.reset_for_pregame();
        v.heroes = vec![listed("Mahariel", "Mahariel_"), listed("Aeducan", "Aeducan")];
        v.reset_for_pregame();
        assert_eq!(v.hero, "Mahariel_");
        assert_eq!(v.current_hero(), "Mahariel");
    }

    /// `ChooseHero` 0x006CBF10 in play (0x006CBFD9, 0x006CBFF2): the party's hero is chosen over the list's first, whether
    /// or not the list holds it, and an empty list does not stop it.
    #[test]
    fn choose_hero_0x006cbf10_the_party_hero_is_chosen_in_play() {
        let mut v = open_save_load(crate::gui::panels::saves::MODE_SAVE);
        v.choose_hero(Some(party("Tabris")));
        assert_eq!(v.hero, "Tabris");
        v.choose_hero(Some(party("Aeducan")));
        assert_eq!(v.hero, "Aeducan");
        v.heroes.clear();
        v.choose_hero(Some(party("Mahariel")));
        assert_eq!(v.hero, "Mahariel");
    }

    /// Level and ClassID are int attributes built from a zeroed local (0x006CCFA7, 0x006CD028): both read 0.
    #[test]
    fn hero_info_0x006ccf30_starts_level_and_class_id_at_zero() {
        let entry = new_hero("Surana");
        assert_eq!(entry.field(&["Level"]).as_deref(), Some("0"));
        assert_eq!(entry.field(&["ClassID"]).as_deref(), Some("0"));
    }

    /// Name, LastPlayed, TimePlayed, Screenshot and LastLocation are ECString attributes built from empty wstrings
    /// (0x006CCFC5, 0x006CD0BF, 0x006CD0E7, 0x006CD10F, 0x006CD137).
    #[test]
    fn hero_info_0x006ccf30_starts_its_strings_empty() {
        let entry = new_hero("Surana");
        for name in ["Name", "LastPlayed", "TimePlayed", "Screenshot", "LastLocation"] {
            assert_eq!(entry.field(&[name]).as_deref(), Some(""), "{name}");
        }
    }

    /// Class, Race, Gender and Background are TlkString attributes built from default LocStrings (0x006CD002, 0x006CD047,
    /// 0x006CD06F, 0x006CD097): empty.
    #[test]
    fn hero_info_0x006ccf30_starts_its_tlk_strings_empty() {
        let entry = new_hero("Surana");
        for name in ["Class", "Race", "Gender", "Background"] {
            assert_eq!(entry.field(&[name]).as_deref(), Some(""), "{name}");
        }
    }

    /// Exactly the 11 names are registered (0x006CD187 to 0x006CD555); any other, or one in another case, finds nothing.
    #[test]
    fn hero_info_0x006ccf30_answers_exactly_its_eleven_names() {
        let entry = new_hero("Surana");
        for name in HERO_INFO_NAMES {
            assert!(entry.field(&[name]).is_some(), "{name}");
        }
        for name in ["name", "LEVEL", "Location", "Area", "Slot", "Story", ""] {
            assert_eq!(entry.field(&[name]), None, "{name}");
        }
        assert_eq!(entry.field(&[]), None);
        assert_eq!(entry.field(&["Name", "Name"]), None, "a member has no members");
    }

    /// Each name reads its own member: LastLocation +0x20C (0x006CD4DA) and Screenshot +0x1E4 (0x006CD539) are not swapped
    /// though stored the other way round; LastPlayed +0x194, TimePlayed +0x1BC; the ints read as decimal text.
    #[test]
    fn hero_info_0x006ccf30_maps_each_name_to_its_own_field() {
        let entry = HeroEntry {
            name: "n".into(),
            folder: "f".into(),
            race: "r".into(),
            gender: "g".into(),
            background: "b".into(),
            class: "c".into(),
            class_id: 3,
            level: 12,
            time_played: "tp".into(),
            last_played: "lp".into(),
            location: "loc".into(),
            screenshot: "shot".into(),
        };
        let expected = [
            ("Level", "12"),
            ("Name", "n"),
            ("Class", "c"),
            ("ClassID", "3"),
            ("Race", "r"),
            ("Gender", "g"),
            ("Background", "b"),
            ("LastPlayed", "lp"),
            ("TimePlayed", "tp"),
            ("LastLocation", "loc"),
            ("Screenshot", "shot"),
        ];
        for (name, value) in expected {
            assert_eq!(entry.field(&[name]).as_deref(), Some(value), "{name}");
        }
        let negative = HeroEntry {
            level: -1,
            ..new_hero("f")
        };
        assert_eq!(negative.field(&["Level"]).as_deref(), Some("-1"));
    }

    /// The folder (+0x98) is a plain wstring, not registered (0x006CCFE3): no name reads it, not even one like a folder's.
    #[test]
    fn hero_info_0x006ccf30_registers_no_name_for_the_folder() {
        let entry = new_hero("UniqueFolder");
        for name in HERO_INFO_NAMES
            .iter()
            .copied()
            .chain(["Folder", "Dir", "CurrentHeroDir"])
        {
            assert_ne!(entry.field(&[name]).as_deref(), Some("UniqueFolder"), "{name}");
        }
    }

    /// `SaveLoadProxy::SetFlag_0x170` (0x006CBA90) stores its argument in ImportItemIssues (+0x170, the write at 0x006CBAA2),
    /// true or false whatever the flag held, and the value stays until the next call.
    #[test]
    fn save_load_proxy_set_flag_0x170_0x006cba90_stores_the_value_given() {
        let mut v = SaveView::default();
        v.set_flag_0x170(true);
        assert!(v.import_item_issues);
        v.set_flag_0x170(true);
        assert!(v.import_item_issues, "setting it again keeps it set");
        v.set_flag_0x170(false);
        assert!(!v.import_item_issues, "false clears a set flag");
        v.set_flag_0x170(false);
        assert!(!v.import_item_issues);
    }

    /// A float attribute reads as the engine's `stringstream << float` writes it (String::FromFloat 0x00458520): six
    /// significant digits, no padding, whole numbers bare, an exponent only far from one.
    #[test]
    fn a_float_attribute_reads_as_the_engines_stream_writes_it() {
        assert_eq!(number(0.0), "0");
        assert_eq!(number(100.0), "100");
        assert_eq!(number(-2.5), "-2.5");
        assert_eq!(number(33.333332), "33.3333");
        assert_eq!(number(0.1), "0.1");
        assert_eq!(number(123456.0), "123456");
        assert_eq!(number(0.0001), "0.0001");
    }

    /// `Attribute<float>::GetTextInto` (0x005E60E0) writes String::FromFloat's text: plain from 1e-4 up to 1e6, and
    /// outside that an exponent of a sign and three digits (`__cftoe2_l` 0x008EEA64). The six-digit rounding decides
    /// the style.
    #[test]
    fn get_text_into_0x005e60e0_writes_an_exponent_only_outside_1e_4_to_1e6() {
        assert_eq!(number(0.0001), "0.0001");
        assert_eq!(number(123456.0), "123456");
        assert_eq!(number(1_000_000.0), "1e+006");
        assert_eq!(number(0.00001), "1e-005");
        assert_eq!(number(1_234_567.0), "1.23457e+006");
        assert_eq!(number(-2.5e-7), "-2.5e-007");
        assert_eq!(number(1.0e20), "1e+020");
        // 999999.6875 rounds to six digits as 1.00000e6, so it is written with the exponent.
        assert_eq!(number(999_999.7), "1e+006");
    }

    /// 0x005E60E0 stores the getter's value as a float (FSTP float at 0x005E60E7) before FromFloat formats it, so the
    /// text is the six-digit rounding of the f32, not of a wider value.
    #[test]
    fn get_text_into_0x005e60e0_formats_the_value_as_an_f32() {
        assert_eq!(number(0.1), "0.1");
        assert_eq!(number(0.3), "0.3");
        assert_eq!(number(1.0 / 3.0), "0.333333");
        assert_eq!(number(16_777_217.0), "1.67772e+007");
    }

    /// A non-finite float is written as the CRT writes it (0x009071FF): `1.#INF`, `1.#QNAN`, `1.#SNAN`, and `-1.#IND`
    /// for the sign-set default NaN alone.
    #[test]
    fn get_text_into_0x005e60e0_writes_the_crt_text_for_a_non_finite_value() {
        assert_eq!(number(f32::INFINITY), "1.#INF");
        assert_eq!(number(f32::NEG_INFINITY), "-1.#INF");
        assert_eq!(number(f32::from_bits(0xFFC0_0000)), "-1.#IND");
        assert_eq!(number(f32::from_bits(0x7FC0_0000)), "1.#QNAN");
        assert_eq!(number(f32::from_bits(0xFFC0_0001)), "-1.#QNAN");
        assert_eq!(number(f32::from_bits(0x7F80_0001)), "1.#SNAN");
    }

    /// `Attribute<float>::GetText` (0x005E6110) builds its string empty (0x005E6151) before FromFloat fills it, so the
    /// text is the number alone, and asking again gives the same text, never the old text with more appended.
    #[test]
    fn get_text_0x005e6110_returns_only_the_floats_text() {
        assert_eq!(number(100.0), "100");
        assert_eq!(number(100.0), "100");
        let first = number(-2.5);
        assert_eq!(first, "-2.5");
        assert_eq!(number(-2.5), first);
        assert_eq!(number(1.0), "1");
    }

    /// Zero is written "0", and negative zero keeps its sign: "-0".
    #[test]
    fn get_text_into_0x005e60e0_writes_zero_with_its_sign() {
        assert_eq!(number(0.0), "0");
        assert_eq!(number(-0.0), "-0");
    }

    /// `Attribute<float, CustomStorage>::GetTextInto` (0x0073B340) stores Get's (0x007359F0) value as a float (FSTP float
    /// at 0x0073B347) before `String::FromFloat` (0x00458520) formats it: the text is that of the f32.
    #[test]
    fn get_text_into_0x0073b340_formats_the_value_as_an_f32() {
        assert_eq!(number(2.0 / 3.0), "0.666667");
        assert_eq!(number(0.7), "0.7");
        assert_eq!(number(1.1), "1.1");
        assert_eq!(number(100_000_001.0), "1e+008");
    }

    /// 0x0073B340's text is FromFloat's (0x00458520): six significant digits, no trailing zeros or point, an exponent of
    /// a sign and three digits only where the rounded exponent is below -4 or from 6, and zero with its sign.
    #[test]
    fn get_text_into_0x0073b340_writes_six_digits_and_an_exponent_only_far_from_one() {
        assert_eq!(number(0.5), "0.5");
        assert_eq!(number(12.0), "12");
        assert_eq!(number(-7.25), "-7.25");
        assert_eq!(number(123_456.79), "123457");
        assert_eq!(number(99_999.95), "100000");
        assert_eq!(number(0.000_123_45), "0.00012345");
        assert_eq!(number(2_500_000.0), "2.5e+006");
        assert_eq!(number(1.5e-5), "1.5e-005");
        assert_eq!(number(-3.0e-10), "-3e-010");
        assert_eq!(number(0.0), "0");
        assert_eq!(number(-0.0), "-0");
    }

    /// 0x0073B340 on a non-finite value gives the CRT's text (0x009071FF): `1.#INF` with its sign, `1.#QNAN`, `1.#SNAN`
    /// with their signs, and `-1.#IND` for the sign-set default NaN alone.
    #[test]
    fn get_text_into_0x0073b340_writes_the_crt_text_for_a_non_finite_value() {
        assert_eq!(number(f32::INFINITY), "1.#INF");
        assert_eq!(number(f32::NEG_INFINITY), "-1.#INF");
        assert_eq!(number(f32::from_bits(0xFFC0_0000)), "-1.#IND");
        assert_eq!(number(f32::from_bits(0x7FC0_0001)), "1.#QNAN");
        assert_eq!(number(f32::from_bits(0xFF80_0001)), "-1.#SNAN");
    }

    /// `Attribute<float, CustomStorage>::GetText` (0x0073B370) builds its string empty (0x0073B3B1) before FromFloat
    /// fills it: the text is the number's alone, and asking again gives the same text, not the old with more after it.
    #[test]
    fn get_text_0x0073b370_returns_only_the_floats_text() {
        let first = number(4.5);
        assert_eq!(first, "4.5");
        assert_eq!(number(4.5), first);
        assert_eq!(number(-12.0), "-12");
        assert_eq!(number(-12.0), "-12");
        assert_eq!(number(0.25), "0.25");
    }

    /// 0x0073B370 stores Get's (0x007359F0) value as a float (FSTP float at 0x0073B3CD) before `String::FromFloat`
    /// (0x00458520) formats it: the text is that of the f32.
    #[test]
    fn get_text_0x0073b370_formats_the_value_as_an_f32() {
        assert_eq!(number(1.0 / 7.0), "0.142857");
        assert_eq!(number(0.9), "0.9");
        assert_eq!(number(2.2), "2.2");
        assert_eq!(number(33_554_433.0), "3.35544e+007");
    }

    /// 0x0073B370's text is FromFloat's: six significant digits, no trailing zeros or point, an exponent of a sign and
    /// three digits only where the rounded exponent is below -4 or from 6, and zero with its sign.
    #[test]
    fn get_text_0x0073b370_writes_six_digits_and_an_exponent_only_far_from_one() {
        assert_eq!(number(3.0), "3");
        assert_eq!(number(-0.75), "-0.75");
        assert_eq!(number(654_321.0), "654321");
        assert_eq!(number(0.0002), "0.0002");
        assert_eq!(number(7_000_000.0), "7e+006");
        assert_eq!(number(2.0e-6), "2e-006");
        assert_eq!(number(-4.5e12), "-4.5e+012");
        assert_eq!(number(0.0), "0");
        assert_eq!(number(-0.0), "-0");
    }

    /// 0x0073B370 on a non-finite value gives the CRT's text (0x009071FF): `1.#INF` with its sign, `1.#QNAN`, `1.#SNAN`
    /// with their signs, and `-1.#IND` for the sign-set default NaN alone.
    #[test]
    fn get_text_0x0073b370_writes_the_crt_text_for_a_non_finite_value() {
        assert_eq!(number(f32::INFINITY), "1.#INF");
        assert_eq!(number(f32::NEG_INFINITY), "-1.#INF");
        assert_eq!(number(f32::from_bits(0xFFC0_0000)), "-1.#IND");
        assert_eq!(number(f32::from_bits(0xFFC0_0002)), "-1.#QNAN");
        assert_eq!(number(f32::from_bits(0x7F80_0002)), "1.#SNAN");
    }

    /// `CCCreature::RefreshEffectList` 0x006B9470 lists only what `EffectsHolder::GetAbilityEffects` 0x00A64FA0 collects
    /// (0x006B94B3): no icon for an ability of 0, an instant, innate or death duration, a type of 4, 6 or 10, or an invalid
    /// effect.
    #[test]
    fn refresh_effect_list_0x006b9470_lists_only_the_collected_ability_effects() {
        let effect = |ability, duration_type, kind| EffectData {
            ability,
            duration_type,
            kind,
            ..Default::default()
        };
        let mut invalid = effect(7, 2, 1012);
        invalid.invalid = true;
        let list = [
            effect(200253, 4, 1012),
            // Twice the same ability: one icon.
            effect(200253, 4, 1013),
            effect(0, 2, 1012),
            effect(8, 1, 1012),
            effect(9, 2, 4),
            effect(10, 5, 1012),
            effect(11, 6, 7),
            invalid,
            effect(12, 2, 1058),
        ];
        let icons = effect_icons(&list, 0.0, |kind| kind == 1058);
        assert_eq!(
            icons,
            vec![
                EffectIcon {
                    ability: 200253,
                    hostile: false,
                    ..Default::default()
                },
                EffectIcon {
                    ability: 12,
                    hostile: true,
                    ..Default::default()
                }
            ]
        );
    }

    /// RefreshEffectList 0x006B9470 empties the list (DestroyAll at 0x006B94CF) before it fills it again: an ability whose
    /// effects are gone keeps no icon.
    #[test]
    fn refresh_effect_list_0x006b9470_rebuilds_the_list_from_the_effects_now_on() {
        let before = effect_icons(&[permanent_effect(5), permanent_effect(6)], 0.0, |_| false);
        assert_eq!(before.iter().map(|i| i.ability).collect::<Vec<_>>(), vec![5, 6]);
        let after = effect_icons(&[permanent_effect(6)], 0.0, |_| false);
        assert_eq!(after.iter().map(|i| i.ability).collect::<Vec<_>>(), vec![6]);
        assert!(effect_icons(&[], 0.0, |_| false).is_empty());
    }

    /// RefreshEffectList 0x006B9470 skips an effect whose ability is already seen (VectorContains at 0x006B9542): one icon
    /// per ability however many of its effects are on.
    #[test]
    fn refresh_effect_list_0x006b9470_gives_one_icon_per_ability() {
        let icons = effect_icons(
            &[permanent_effect(5), permanent_effect(5), timed_effect(5, 10.0, 10.0)],
            0.0,
            |_| false,
        );
        assert_eq!(icons.len(), 1);
        assert_eq!(icons[0].ability, 5);
    }

    /// RefreshEffectList 0x006B9470 walks the collected effects from index 0 up (0x006B9503-0x006B95ED) and appends
    /// (0x006B95E1): the icons keep the effects' order, an ability where its first effect stands.
    #[test]
    fn refresh_effect_list_0x006b9470_keeps_the_effects_order() {
        let icons = effect_icons(
            &[
                permanent_effect(9),
                permanent_effect(3),
                permanent_effect(9),
                permanent_effect(7),
            ],
            0.0,
            |_| false,
        );
        assert_eq!(icons.iter().map(|i| i.ability).collect::<Vec<_>>(), vec![9, 3, 7]);
    }

    /// RefreshEffectList 0x006B9470 fills an ability's icon from its first effect (SyncFromEffect at 0x006B95D5 on the
    /// effect at index i), not from a later one of the same ability: its time left and its hostility are the first's.
    #[test]
    fn refresh_effect_list_0x006b9470_fills_the_icon_from_the_abilitys_first_effect() {
        let mut first = timed_effect(5, 20.0, 110.0);
        first.kind = 1058;
        let mut later = permanent_effect(5);
        later.kind = 1012;
        let icons = effect_icons(&[first, later], 105.0, |kind| kind == 1058);
        assert_eq!(icons.len(), 1);
        assert!(icons[0].hostile);
        assert_eq!(icons[0].remaining_percent, 0.25);
        assert_eq!(icons[0].remaining_ms, 5000);
    }

    /// The seen abilities are those of collected effects alone (VectorContains runs on what GetAbilityEffects 0x00A64FA0
    /// gave): an ability's instant or invalid effect left out does not keep its lasting one from the list.
    #[test]
    fn refresh_effect_list_0x006b9470_lets_an_uncollected_effect_claim_no_ability() {
        let mut instant = permanent_effect(5);
        instant.duration_type = crate::game::effects::DURATION_INSTANT;
        let mut invalid = permanent_effect(6);
        invalid.invalid = true;
        let mut lasting = timed_effect(5, 20.0, 110.0);
        lasting.kind = 1058;
        let icons = effect_icons(&[instant, invalid, lasting, permanent_effect(6)], 105.0, |kind| {
            kind == 1058
        });
        assert_eq!(icons.iter().map(|i| i.ability).collect::<Vec<_>>(), vec![5, 6]);
        assert!(icons[0].hostile);
        assert_eq!(icons[0].remaining_ms, 5000);
    }

    /// A timed effect of `duration` seconds that ends at `ends` on the world's clock.
    fn timed_effect(ability: i32, duration: f32, ends: f64) -> EffectData {
        EffectData {
            ability,
            duration_type: crate::game::effects::DURATION_TEMPORARY,
            duration,
            ends: Some(ends),
            ..Default::default()
        }
    }

    /// A permanent effect (a sustained ability's): no duration and no end.
    fn permanent_effect(ability: i32) -> EffectData {
        EffectData {
            ability,
            duration_type: 3,
            ..Default::default()
        }
    }

    /// SyncFromEffect 0x006A4360 sets the entry's AbilityID to the effect's ability (effect+0x44, 0x006A4377).
    #[test]
    fn sync_from_effect_0x006a4360_gives_the_icon_the_effects_ability() {
        let icons = effect_icons(&[timed_effect(100, 20.0, 110.0), permanent_effect(704)], 105.0, |_| {
            false
        });
        assert_eq!(icons[0].ability, 100);
        assert_eq!(icons[1].ability, 704);
    }

    /// SyncFromEffect 0x006A4360: a duration of 0 reads RemainingPercent 0 (FLDZ at 0x006A4386), for a permanent effect and
    /// for a timed one of no length alike, never a division by 0.
    #[test]
    fn sync_from_effect_0x006a4360_reads_no_fraction_for_a_duration_of_0() {
        let icons = effect_icons(&[permanent_effect(704), timed_effect(100, 0.0, 105.0)], 105.0, |_| {
            false
        });
        assert_eq!(icons[0].remaining_percent, 0.0);
        assert_eq!(icons[1].remaining_percent, 0.0);
    }

    /// SyncFromEffect 0x006A4360: RemainingPercent is (duration - elapsed) / duration (0x006A438A-0x006A43A4).
    #[test]
    fn sync_from_effect_0x006a4360_reads_the_fraction_of_the_duration_left() {
        // 20 seconds long, 15 of them gone: a quarter left.
        let icons = effect_icons(&[timed_effect(100, 20.0, 110.0)], 105.0, |_| false);
        assert_eq!(icons[0].remaining_percent, 0.25);
        // Just applied: all of it left.
        let icons = effect_icons(&[timed_effect(100, 20.0, 110.0)], 90.0, |_| false);
        assert_eq!(icons[0].remaining_percent, 1.0);
    }

    /// SyncFromEffect 0x006A4360: RemainingTime is duration - elapsed in milliseconds (0x006A43B0-0x006A43C0). A permanent
    /// effect's elapsed time never grows (AgeEffect 0x007A0B10 adds it to duration type 2 alone), so its icon reads 0.
    #[test]
    fn sync_from_effect_0x006a4360_reads_the_milliseconds_left() {
        let icons = effect_icons(&[timed_effect(100, 20.0, 110.0), permanent_effect(704)], 105.0, |_| {
            false
        });
        assert_eq!(icons[0].remaining_ms, 5000);
        assert_eq!(icons[1].remaining_ms, 0);
    }

    /// An effect past its end reads nothing left, never a negative amount: AgeEffect 0x007A0B10 ends it once
    /// duration - elapsed <= 0, so SyncFromEffect 0x006A4360 never reads less than 0.
    #[test]
    fn sync_from_effect_0x006a4360_reads_nothing_left_past_the_end() {
        let icons = effect_icons(&[timed_effect(100, 20.0, 110.0)], 130.0, |_| false);
        assert_eq!((icons[0].remaining_percent, icons[0].remaining_ms), (0.0, 0));
        let icons = effect_icons(&[timed_effect(100, 20.0, 110.0)], 110.0, |_| false);
        assert_eq!((icons[0].remaining_percent, icons[0].remaining_ms), (0.0, 0));
    }

    /// SyncFromEffect 0x006A4360: IsConsideredHostile is `CGameEffect::ConsidersHostile` 0x00A653B0, the effects table's
    /// BConsiderHostile at the effect's type: the icon asks it of the effect's own type.
    #[test]
    fn sync_from_effect_0x006a4360_asks_hostility_of_the_effects_type() {
        let mut hostile = timed_effect(100, 20.0, 110.0);
        hostile.kind = 1058;
        let mut friendly = timed_effect(101, 20.0, 110.0);
        friendly.kind = 1012;
        let icons = effect_icons(&[hostile, friendly], 105.0, |kind| kind == 1058);
        assert!(icons[0].hostile);
        assert!(!icons[1].hostile);
    }

    /// The book's scenes follow the messages as the exe's handlers do (0x007170C0, 0x00717100, 0x00717120): the back scene
    /// outlives a HideBookBack while a book screen is up, the front is not shown during the world map's destination leg.
    #[test]
    fn book_scenes_follow_their_messages() {
        let mut b = BookBack::default();
        b.show_book_front(Some(2));
        assert!(!b.front_up);
        b.show_book_front(Some(1));
        assert!(b.front_up);
        b.hide_book_front();
        assert!(!b.front_up);
        b.book_shown();
        b.hide_book_back(true);
        assert!(b.back_up, "ShowBookBack still set: the back stays");
        b.hide_book_back(false);
        assert!(!b.back_up);
        // SetShowBookBack(false) (0x0060B1A0) closes neither scene: only the contents go.
        b.book_shown();
        b.show_contents = true;
        b.book_hidden();
        assert!(b.back_up && b.front_up && !b.show_contents);
    }

    /// `HideBookFrontMessage` 0x00717100 hides scene 0x3C (the scene manager's slot +0x38) whether or not it was up.
    #[test]
    fn hide_book_front_message_0x00717100_hides_the_front_scene() {
        for front_up in [false, true] {
            let mut b = BookBack {
                front_up,
                ..BookBack::default()
            };
            b.hide_book_front();
            assert!(!b.front_up, "front_up {front_up}");
        }
    }

    /// 0x00717100 hides only scene 0x3C: the back (0x3B), ShowContents and ShowBlack stay as they were.
    #[test]
    fn hide_book_front_message_0x00717100_leaves_the_back_and_its_attributes() {
        for (back_up, show_contents, show_black) in [(true, true, true), (false, false, false), (true, false, true)] {
            let mut b = BookBack {
                show_contents,
                show_black,
                front_up: true,
                back_up,
            };
            b.hide_book_front();
            assert_eq!(
                b,
                BookBack {
                    show_contents,
                    show_black,
                    front_up: false,
                    back_up
                }
            );
        }
    }

    /// `~GUIBookback` (0x00717150) only releases the scene: its two attributes ShowContents (+0xC0) and ShowBlack (+0xD0)
    /// and its GUIScene base go, with nothing done on the way. The scene's state has nothing to release and nothing that
    /// outlives it. Its scalar deleting destructor (0x00717510) and that destructor's adjustor thunks for its other bases
    /// (0x00717200, `this` - 0x8; 0x007171E0, `this` - 0x1C; 0x007171F0, `this` - 0x20) run that same destructor on the
    /// whole object, whichever base it is destroyed through.
    #[test]
    fn the_bookback_scene_goes_with_nothing_left_behind() {
        assert!(!std::mem::needs_drop::<BookBack>());
    }

    /// `GUIBookback::GetClassInfo` (0x00717210) returns the same single record (0x00C082EC) on every call, from any
    /// bookback. That record belongs to the bookback and to no other scene.
    #[test]
    fn every_bookback_is_of_the_one_bookback_class() {
        use std::any::{Any, TypeId};
        let shown = {
            let mut b = BookBack::default();
            b.book_shown();
            b
        };
        let fresh = BookBack::default();
        assert_eq!(shown.type_id(), fresh.type_id());
        assert_eq!(shown.type_id(), TypeId::of::<BookBack>());
        assert_ne!(TypeId::of::<BookBack>(), TypeId::of::<SaveView>());
        assert_ne!(TypeId::of::<BookBack>(), TypeId::of::<ConversationView>());
    }

    /// `GUIBookback::GetClassInfo` (0x00717210) names `GUIScene::GetClassInfo` (0x00619AF0) as its parent, so a bookback is
    /// a scene. It is shown and hidden as a scene (scene 0x3B): a book screen puts it up, and the movie's `HideBookBack`
    /// (0x00717120) takes it down once the book has gone.
    #[test]
    fn a_bookback_is_a_scene_shown_and_hidden_as_one() {
        let mut b = BookBack::default();
        assert!(!b.back_up);
        b.book_shown();
        assert!(b.back_up);
        b.hide_book_back(false);
        assert!(!b.back_up);
    }

    /// `GUIBookback::GUIBookback` (0x007178B0) makes ShowContents (+0xC0) and ShowBlack (+0xD0) from a zeroed byte
    /// (0x00717963, 0x00717977): a new bookback has both false.
    #[test]
    fn gui_bookback_0x007178b0_starts_with_both_attributes_false() {
        let b = BookBack::default();
        assert!(!b.show_contents, "ShowContents false");
        assert!(!b.show_black, "ShowBlack false");
    }

    /// `GUIBookback::GUIBookback` (0x007178B0) makes it a scene through `GUIScene` (0x00A55AC0), which starts it not
    /// shown: neither the back (0x3B) nor the front (0x3C) is up until a book screen shows them.
    #[test]
    fn gui_bookback_0x007178b0_starts_with_neither_scene_up() {
        let mut b = BookBack::default();
        assert!(!b.back_up, "scene 0x3B down");
        assert!(!b.front_up, "scene 0x3C down");
        b.book_shown();
        assert!(b.back_up && b.front_up, "a book screen shows both");
    }

    /// `HideBookBackMessage` (0x00717120): `GetShowBookBack` (slot 0x68, 0x00717130) false, so scene 0x3B is hidden (slot
    /// 0x38 with 0x3B, 0x00717147). A shown scene is closed (`CloseScene` 0x00606650 into `GUIBookback::Close` 0x00717090),
    /// which puts ShowContents to 0 too (0x007170BB); ShowBlack and the front stay.
    #[test]
    fn hide_book_back_message_0x00717120_hides_the_back_when_show_book_back_is_clear() {
        for (show_contents, show_black, front_up) in [(false, false, false), (true, true, true), (true, false, true)] {
            let mut b = BookBack {
                show_contents,
                show_black,
                front_up,
                back_up: true,
            };
            b.hide_book_back(false);
            assert_eq!(
                b,
                BookBack {
                    show_contents: false,
                    show_black,
                    front_up,
                    back_up: false
                }
            );
        }
    }

    /// The hide of a back that is not shown runs no close (`CloseScene` 0x00606650 tests +0xBC and +0xBD, 0x00606665 to
    /// 0x00606675): `GUIBookback::Close` (0x00717090) is not reached and ShowContents stays as it was.
    #[test]
    fn close_0x00717090_is_not_run_by_the_hide_of_a_back_already_down() {
        for show_contents in [false, true] {
            let down = BookBack {
                show_contents,
                show_black: true,
                front_up: true,
                back_up: false,
            };
            let mut b = down;
            b.hide_book_back(false);
            assert_eq!(b, down);
        }
    }

    /// `HideBookBackMessage` (0x00717120): `GetShowBookBack` true jumps past the hide (JNZ at 0x00717134): nothing changes,
    /// a shown back stays shown and a hidden one stays hidden.
    #[test]
    fn hide_book_back_message_0x00717120_leaves_everything_while_show_book_back_is_set() {
        for (show_contents, show_black, front_up, back_up) in [
            (false, false, false, true),
            (true, true, true, true),
            (false, true, false, false),
        ] {
            let before = BookBack {
                show_contents,
                show_black,
                front_up,
                back_up,
            };
            let mut b = before;
            b.hide_book_back(true);
            assert_eq!(b, before);
        }
    }

    /// `GUIBookback`'s scalar deleting destructor (0x00717510, through `~GUIBookback` 0x00717150) destroys only its own
    /// object's ShowContents (+0xC0) and ShowBlack (+0xD0): a clone's attributes stay as they were.
    #[test]
    fn destroying_a_bookback_leaves_its_clone_as_it_was() {
        let c = {
            let b = BookBack {
                show_contents: true,
                show_black: true,
                ..BookBack::default()
            };
            #[allow(clippy::clone_on_copy)]
            b.clone()
        };
        assert_eq!((c.show_contents, c.show_black), (true, true));
        let d = BookBack {
            show_contents: false,
            show_black: true,
            ..BookBack::default()
        };
        {
            #[allow(clippy::clone_on_copy)]
            let e = d.clone();
            assert_eq!((e.show_contents, e.show_black), (false, true));
        }
        assert_eq!((d.show_contents, d.show_black), (false, true));
    }

    /// GUIBookback's copy constructor (0x00717240) copies ShowContents (+0xC0, 0x00717276) into the copy, set or not.
    #[test]
    fn a_copied_book_backing_keeps_its_show_contents() {
        for set in [false, true] {
            let original = BookBack {
                show_contents: set,
                ..Default::default()
            };
            let copy = original;
            assert_eq!(copy.show_contents, set);
        }
    }

    /// GUIBookback's copy constructor (0x00717240) copies ShowBlack (+0xD0, 0x00717288) into the copy, set or not.
    #[test]
    fn a_copied_book_backing_keeps_its_show_black() {
        for set in [false, true] {
            let original = BookBack {
                show_black: set,
                ..Default::default()
            };
            let copy = original;
            assert_eq!(copy.show_black, set);
        }
    }

    /// The copy constructor (0x00717240) only reads its const source: the original keeps both attributes, and changing the
    /// copy afterwards leaves the original as it was.
    #[test]
    fn copying_a_book_backing_leaves_the_original_as_it_was() {
        let original = BookBack {
            show_contents: true,
            show_black: true,
            ..Default::default()
        };
        let mut copy = original;
        assert!(original.show_contents && original.show_black);
        copy.show_contents = false;
        copy.show_black = false;
        assert!(!copy.show_contents && !copy.show_black);
        assert!(original.show_contents && original.show_black);
    }

    /// `GUIBookback::Clone` (0x007174A0, copy constructor 0x00717240): the copy carries both attributes, ShowContents (+0xC0)
    /// and ShowBlack (+0xD0), as the original holds them.
    #[test]
    fn a_cloned_bookback_carries_both_attributes() {
        for (contents, black) in [(false, false), (true, false), (false, true), (true, true)] {
            let b = BookBack {
                show_contents: contents,
                show_black: black,
                ..BookBack::default()
            };
            #[allow(clippy::clone_on_copy)]
            let c = b.clone();
            assert_eq!((c.show_contents, c.show_black), (contents, black));
        }
    }

    /// `GUIBookback::Clone` (0x007174A0) makes a new object: setting either attribute on one leaves the other as it was.
    #[test]
    fn a_cloned_bookback_is_its_own_object() {
        let b = BookBack {
            show_contents: true,
            show_black: false,
            ..BookBack::default()
        };
        #[allow(clippy::clone_on_copy)]
        let mut c = b.clone();
        c.show_contents = false;
        c.show_black = true;
        assert_eq!((c.show_contents, c.show_black), (false, true));
        assert_eq!((b.show_contents, b.show_black), (true, false));
        let mut d = BookBack {
            show_contents: true,
            show_black: true,
            ..BookBack::default()
        };
        #[allow(clippy::clone_on_copy)]
        let e = d.clone();
        d.show_contents = false;
        d.show_black = false;
        assert!(!d.show_contents && !d.show_black);
        assert_eq!((e.show_contents, e.show_black), (true, true));
    }

    /// `GUIBookback::SetShowBlack` (0x00716A00) sets ShowBlack (+0xD0) to the value given, whatever it held: on and off,
    /// and the same value twice keeps it.
    #[test]
    fn set_show_black_0x00716a00_sets_the_value_given() {
        let mut b = BookBack::default();
        assert!(!b.show_black, "false from the constructor 0x007178B0");
        for value in [true, true, false, false, true] {
            b.show_black = value;
            assert_eq!(b.show_black, value);
        }
    }

    /// SetShowBlack (0x00716A00) touches +0xD0 alone: ShowContents and the two book scenes stay as they were.
    #[test]
    fn set_show_black_0x00716a00_changes_nothing_else() {
        for (contents, front, back) in [
            (false, false, false),
            (true, true, true),
            (true, false, true),
            (false, true, false),
        ] {
            let mut b = BookBack {
                show_contents: contents,
                show_black: false,
                front_up: front,
                back_up: back,
            };
            b.show_black = true;
            assert_eq!(
                b,
                BookBack {
                    show_contents: contents,
                    show_black: true,
                    front_up: front,
                    back_up: back,
                }
            );
            b.show_black = false;
            assert_eq!((b.show_contents, b.front_up, b.back_up), (contents, front, back));
        }
    }

    /// `GUIBookback::SetShowContents` (0x00716A20) sets ShowContents (+0xC0) to the value given, whatever it held: on and
    /// off, and the same value twice keeps it.
    #[test]
    fn set_show_contents_0x00716a20_sets_the_value_given() {
        let mut b = BookBack::default();
        assert!(!b.show_contents, "false from the constructor 0x007178B0");
        for value in [true, true, false, false, true] {
            b.show_contents = value;
            assert_eq!(b.show_contents, value);
        }
    }

    /// SetShowContents (0x00716A20) touches +0xC0 alone: ShowBlack and the two book scenes stay as they were.
    #[test]
    fn set_show_contents_0x00716a20_changes_nothing_else() {
        for (black, front, back) in [
            (false, false, false),
            (true, true, true),
            (true, false, true),
            (false, true, false),
        ] {
            let mut b = BookBack {
                show_contents: false,
                show_black: black,
                front_up: front,
                back_up: back,
            };
            b.show_contents = true;
            assert_eq!(
                b,
                BookBack {
                    show_contents: true,
                    show_black: black,
                    front_up: front,
                    back_up: back,
                }
            );
            b.show_contents = false;
            assert_eq!((b.show_black, b.front_up, b.back_up), (black, front, back));
        }
    }

    /// Its caller `SetShowBookBack(false)` (0x0060B1A0) calls it with false: the contents go, ShowBlack and the scenes stay.
    #[test]
    fn set_show_contents_0x00716a20_false_from_the_books_going() {
        let mut b = BookBack {
            show_contents: true,
            show_black: true,
            front_up: true,
            back_up: true,
        };
        b.book_hidden();
        assert_eq!(
            b,
            BookBack {
                show_contents: false,
                show_black: true,
                front_up: true,
                back_up: true,
            }
        );
        b.book_hidden();
        assert!(!b.show_contents, "false again stays false");
    }

    /// `HandleMessage_ShowBookFrontMessage` (0x007170C0) with no world map (GetWorldMap null, 0x007170CD) shows scene 0x3C.
    #[test]
    fn show_book_front_message_0x007170c0_shows_the_front_with_no_world_map() {
        let mut b = BookBack::default();
        b.show_book_front(None);
        assert!(b.front_up);
        b.show_book_front(None);
        assert!(b.front_up, "shown again stays shown");
    }

    /// A world map whose travel state is not 2 (0x007170D9 not taken) lets the front show: 0, 1 and any other.
    #[test]
    fn show_book_front_message_0x007170c0_shows_the_front_unless_travel_state_two() {
        for state in [0, 1, 3, 255] {
            let mut b = BookBack::default();
            b.show_book_front(Some(state));
            assert!(b.front_up, "travel state {state}");
        }
    }

    /// Travel state 2 (`TRAVEL_STATE_EVENT`, the jump to 0x007170EF) skips the scene call: the front stays as it was, up or
    /// down.
    #[test]
    fn show_book_front_message_0x007170c0_leaves_the_front_during_travel_state_two() {
        for front_up in [false, true] {
            let mut b = BookBack {
                front_up,
                ..Default::default()
            };
            b.show_book_front(Some(crate::gui::worldmap::TRAVEL_STATE_EVENT));
            assert_eq!(b.front_up, front_up);
        }
    }

    /// Only scene 0x3C is shown (0x007170EB): the back, ShowContents and ShowBlack stay as they were.
    #[test]
    fn show_book_front_message_0x007170c0_touches_the_front_alone() {
        for (contents, black, back) in [
            (false, false, false),
            (true, true, true),
            (true, false, true),
            (false, true, false),
        ] {
            let mut b = BookBack {
                show_contents: contents,
                show_black: black,
                front_up: false,
                back_up: back,
            };
            b.show_book_front(Some(0));
            assert_eq!(
                b,
                BookBack {
                    show_contents: contents,
                    show_black: black,
                    front_up: true,
                    back_up: back,
                }
            );
        }
    }

    /// 0x0060F3D0 gives a loaded Tooltips four calls in this order: a press of the left button to the view (event type 2,
    /// button 0, 0x0060F4F6), a move to the same point (0x0060F51E), a zero-time step (0x0060F532), then the invoke
    /// (0x0060F56E).
    #[test]
    fn handle_message_start_dragging_message_presses_moves_steps_then_invokes() {
        let calls = handle_message_start_dragging_message((1.0, 2.0));
        assert_eq!(calls[0], StartDraggingCall::Press(START_DRAGGING_BUTTON));
        assert_eq!(START_DRAGGING_BUTTON, 0);
        assert_eq!(calls[1], StartDraggingCall::Move);
        assert_eq!(calls[2], StartDraggingCall::Step(0.0));
        assert!(matches!(calls[3], StartDraggingCall::Invoke(_)));
        assert_eq!(calls.len(), 4);
    }

    /// 0x0060F3D0 invokes `Tooltips.StartDragging` with the message's +4 then +8 floats, each widened to a double
    /// (0x0060F53E-0x0060F554): the float's own value, not the decimal's nearest double.
    #[test]
    fn handle_message_start_dragging_message_invokes_with_the_two_floats_widened() {
        let calls = handle_message_start_dragging_message((12.5, -3.0));
        assert_eq!(calls[3], StartDraggingCall::Invoke([12.5, -3.0]));
        let calls = handle_message_start_dragging_message((0.1, 0.0));
        assert_eq!(calls[3], StartDraggingCall::Invoke([f64::from(0.1_f32), 0.0]));
        assert_ne!(calls[3], StartDraggingCall::Invoke([0.1, 0.0]));
    }

    /// The floats a message leaves in the drag (`drag_message`) are the ones the invoke is made with, in the message's order.
    #[test]
    fn handle_message_start_dragging_message_invokes_with_what_the_message_held() {
        let mut tree = crate::gui::tree::Tree::default();
        tree.drag_message("GUI.StartDragging 7 9.25");
        let calls = handle_message_start_dragging_message(tree.drag.at);
        assert_eq!(calls[3], StartDraggingCall::Invoke([7.0, 9.25]));
    }

    /// A drag ends by telling the movie it began over (0x0060F5E0), whether or not the pointer is over it still, and a drag
    /// that began with no movie up and ends with none tells no one.
    #[test]
    fn a_drag_ends_by_telling_the_movie_it_began_in() {
        let mut d = ExternalDrag::default();
        d.start((0.0, 0.0));
        assert!(d.active);
        d.settle(Some("inventory".into()));
        assert!(d.tell_tooltips);
        d.stop(false);
        assert!(!d.active);
        d.settle(None);
        assert_eq!(d.end.as_deref(), Some("inventory"));
        let mut empty = ExternalDrag::default();
        empty.start((0.0, 0.0));
        empty.settle(None);
        empty.stop(false);
        empty.settle(None);
        assert_eq!(empty.end, None);
    }

    /// `HandleMessage_StopMovieMessage` 0x00511A50 gives the message's name to `StopMovie` (0x00511A54-0x00511A58): the
    /// loaded movie of that name is the one stopped.
    #[test]
    fn handle_message_stop_movie_message_stops_the_movie_the_message_names() {
        let loaded = ["tooltips", "load_town", "quickbar"];
        assert_eq!(handle_message_stop_movie_message("load_town", &loaded).0, Some(1));
        assert_eq!(handle_message_stop_movie_message("quickbar", &loaded).0, Some(2));
        assert_eq!(handle_message_stop_movie_message("tooltips", &loaded).0, Some(0));
    }

    /// 0x00511A50 through `FindMovie` 0x00511730: the first movie in the manager's order whose name is equal is the one
    /// (0x0051178C), and the compare is exact (0x00511785): another case, a prefix or an added extension finds none.
    #[test]
    fn handle_message_stop_movie_message_finds_the_first_exact_name() {
        let loaded = ["load_town", "load_light", "load_town"];
        assert_eq!(handle_message_stop_movie_message("load_town", &loaded).0, Some(0));
        for near in ["Load_Town", "load", "load_town.gfx", "load_town ", ""] {
            assert_eq!(handle_message_stop_movie_message(near, &loaded).0, None, "{near:?}");
        }
    }

    /// 0x00511A50 with no loaded movie of the name: `StopMovie` 0x00511940 does nothing (the branch at 0x00511952), so no
    /// movie is stopped, with movies loaded or none.
    #[test]
    fn handle_message_stop_movie_message_stops_nothing_without_the_movie() {
        assert_eq!(
            handle_message_stop_movie_message("load_town", &["tooltips", "quickbar"]).0,
            None
        );
        assert_eq!(handle_message_stop_movie_message("load_town", &[]).0, None);
    }

    /// 0x00511A50 answers handled (AL 1 at 0x00511A5D) whether a movie was found or not.
    #[test]
    fn handle_message_stop_movie_message_is_always_handled() {
        assert!(handle_message_stop_movie_message("load_town", &["load_town"]).1);
        assert!(handle_message_stop_movie_message("load_town", &["tooltips"]).1);
        assert!(handle_message_stop_movie_message("", &[]).1);
    }

    /// The posted stop 0x00511A50 takes is the call `StopMovie` 0x00511940 ends in, `_root.FinishSceneFromGame` with no
    /// argument: an `InvokeCallbackMessage`'s call (one string argument, 0x0060EDC1) or another method is not a stop.
    #[test]
    fn handle_message_stop_movie_message_takes_only_posted_stops() {
        assert!(Invoke::new("load_town", "_root", "FinishSceneFromGame").is_stop_movie());
        assert!(!Invoke::new("load_town", "_root", "PlayOutro").is_stop_movie());
        assert!(!Invoke::new("load_town", "Map", "FinishSceneFromGame").is_stop_movie());
        let mut callback = Invoke::new("load_town", "_root", "FinishSceneFromGame");
        callback.argument = Some("1".into());
        assert!(!callback.is_stop_movie());
    }

    /// `HandleMessage_StopDraggingMessage` 0x0060F5E0 sets `GUI.Dragging` false (slot +0x54 of +0x194 called with 0,
    /// 0x0060F616), whatever the message's bool.
    #[test]
    fn handle_message_stop_dragging_message_clears_the_dragging_attribute() {
        for value in [false, true] {
            let mut d = ExternalDrag::default();
            d.start((0.0, 0.0));
            d.settle(Some("inventory".into()));
            d.stop(value);
            assert!(!d.active);
            assert!(d.ending);
            assert!(!d.beginning);
        }
    }

    /// 0x0060F5E0 tells the front movie (the manager's list not empty and its last not null, 0x0060F628-0x0060F63C) ahead of
    /// the one recorded when the drag began.
    #[test]
    fn handle_message_stop_dragging_message_tells_the_front_movie_first() {
        let mut d = ExternalDrag::default();
        d.start((0.0, 0.0));
        d.settle(Some("inventory".into()));
        d.stop(false);
        d.settle(Some("chargen".into()));
        assert_eq!(d.end.as_deref(), Some("chargen"));
    }

    /// 0x0060F5E0 with no movie in front tells the one recorded when the drag began (+0x234, 0x0060F63E).
    #[test]
    fn handle_message_stop_dragging_message_tells_the_recorded_movie_when_none_is_in_front() {
        let mut d = ExternalDrag::default();
        d.start((0.0, 0.0));
        d.settle(Some("inventory".into()));
        d.stop(true);
        d.settle(None);
        assert_eq!(d.end.as_deref(), Some("inventory"));
    }

    /// 0x0060F5E0 with neither a front movie nor a recorded one tells no one (0x0060F646 jumps past the call).
    #[test]
    fn handle_message_stop_dragging_message_tells_no_one_without_a_movie() {
        let mut d = ExternalDrag::default();
        d.start((0.0, 0.0));
        d.settle(None);
        d.stop(true);
        d.settle(None);
        assert_eq!(d.end, None);
    }

    /// 0x0060F5E0 hands the message's bool (its +4) to `StopExternalDrag` as the one argument (0x0060F648-0x0060F669).
    #[test]
    fn handle_message_stop_dragging_message_keeps_the_messages_bool() {
        let mut d = ExternalDrag::default();
        d.start((0.0, 0.0));
        d.stop(true);
        assert!(d.end_value);
        d.start((0.0, 0.0));
        d.stop(false);
        assert!(!d.end_value);
    }

    /// 0x0060F5E0 clears the record (+0x234, 0x0060F6B1): a second stop with no movie in front tells no one.
    #[test]
    fn handle_message_stop_dragging_message_clears_the_record() {
        let mut d = ExternalDrag::default();
        d.start((0.0, 0.0));
        d.settle(Some("inventory".into()));
        d.stop(false);
        d.settle(None);
        assert_eq!(d.from, None);
        d.end = None;
        d.stop(false);
        d.settle(None);
        assert_eq!(d.end, None);
    }

    use super::fill_of;

    /// A bar is the current over the total; a total of nothing is an empty bar; a current over the total is a full one.
    #[test]
    fn a_bar_is_the_current_over_the_total() {
        assert_eq!(fill_of(50.0, 200.0), 0.25);
        assert_eq!(fill_of(10.0, 0.0), 0.0);
        assert_eq!(fill_of(300.0, 200.0), 1.0);
    }

    use super::{
        COMMANDS_TABLE, CommandDisplayStrings, FAILED_RACE_NAME, command_strings, race_name,
        refresh_command_display_strings,
    };
    use std::collections::HashMap;

    /// `CCCreatureStats::SetRacialType` (0x00719EB0): the race's `Name` string id gives `RaceName` its text (empty where the
    /// talk table has none); a race with no row or cell gives the text "Failed race name lookup!".
    #[test]
    fn set_racial_type_0x00719eb0_names_the_race_or_says_the_lookup_failed() {
        /// Fixture: a string id the races table names.
        const STRREF: f64 = 238_343.0;
        /// Fixture: its text.
        const DWARF: &str = "Dwarf";
        let talk = |id: u32| (f64::from(id) == STRREF).then(|| DWARF.to_owned());
        assert_eq!(race_name(Some(STRREF), talk), DWARF);
        assert_eq!(race_name(Some(0.0), talk), "");
        assert_eq!(race_name(None, talk), FAILED_RACE_NAME);
    }

    type Cell = (Option<f64>, Option<&'static str>);

    /// A worksheet fixture: (table, row, column) to the cell's number or text.
    #[derive(Default)]
    struct Sheet(HashMap<(i32, i32, &'static str), Cell>);

    impl Sheet {
        fn number(mut self, table: i32, row: i32, column: &'static str, n: f64) -> Self {
            self.0.insert((table, row, column), (Some(n), None));
            self
        }
        fn text(mut self, table: i32, row: i32, column: &'static str, t: &'static str) -> Self {
            self.0.insert((table, row, column), (None, Some(t)));
            self
        }
        fn find(&self, table: i32, row: i32, column: &str) -> Option<Cell> {
            self.0
                .iter()
                .find(|((t, r, k), _)| (*t, *r, *k) == (table, row, column))
                .map(|(_, v)| *v)
        }
        fn strings(&self, c: &crate::game::commands::CommandData, item_icon: Option<&str>) -> (String, String) {
            command_strings(
                c,
                &|t, r, k| self.find(t, r, k).and_then(|v| v.0),
                &|t, r, k| self.find(t, r, k).and_then(|v| v.1.map(str::to_owned)),
                &|n| Some(format!("string {n}")),
                &mut |_| item_icon.map(str::to_owned),
            )
        }
    }

    fn command(kind: i32, ints: Vec<i32>, objects: Vec<u32>) -> crate::game::commands::CommandData {
        crate::game::commands::CommandData {
            kind,
            ints,
            objects,
            ..Default::default()
        }
    }

    /// `Command::GetDisplayName` 0x00744A80 and `GetIconName` 0x00743B20: blank unless the command's row of table 0x5E has
    /// DisplayInGUI (0x00744AD0, 0x00743B5A), whatever the type.
    #[test]
    fn a_command_with_no_display_in_gui_is_blank_get_display_name_0x00744a80() {
        let sheet = Sheet::default()
            .number(COMMANDS_TABLE, 4, "DisplayInGUI", 0.0)
            .number(COMMANDS_TABLE, 4, "StrRef", 7.0)
            .number(COMMANDS_TABLE, crate::game::commands::USE_ABILITY, "DisplayInGUI", 0.0)
            .number(1, 30, "NameStrRef", 9.0);
        assert_eq!(sheet.strings(&command(4, vec![], vec![]), None), Default::default());
        assert_eq!(
            sheet.strings(&command(crate::game::commands::USE_ABILITY, vec![30], vec![]), None),
            Default::default()
        );
    }

    /// An ability's use shows its abi_base name; the item's icon (0x00743990) replaces the ability's own when the command names
    /// an item (object 1); a row with no string shows "?(" Label ")" (0x00744B7C).
    #[test]
    fn an_abilitys_use_takes_the_items_icon_and_the_label_fall_back_get_icon_name_0x00743b20() {
        let sheet = Sheet::default()
            .number(COMMANDS_TABLE, crate::game::commands::USE_ABILITY, "DisplayInGUI", 1.0)
            .number(1, 30, "NameStrRef", 9.0)
            .text(1, 30, "Icon", "ability_icon")
            .number(1, 31, "NameStrRef", 0.0)
            .text(1, 31, "Label", "Lbl");
        let use_ability =
            |ability, objects: Vec<u32>| command(crate::game::commands::USE_ABILITY, vec![ability], objects);
        assert_eq!(
            sheet.strings(&use_ability(30, vec![0]), None),
            ("string 9".into(), "ability_icon".into())
        );
        assert_eq!(
            sheet.strings(&use_ability(30, vec![0, 77]), Some("item_icon")),
            ("string 9".into(), "item_icon".into())
        );
        assert_eq!(sheet.strings(&use_ability(31, vec![0]), None).0, "?(Lbl)");
    }

    /// `Command::GetIconName` 0x00743B20: with DisplayInGUI unset on the type's row of table 0x5E (the JZ at 0x00743B87),
    /// the icon is empty though the row and the ability have an Icon, for another command and for an ability's use, item
    /// or none; a type with no row is the same.
    #[test]
    fn get_icon_name_0x00743b20_is_empty_without_display_in_gui() {
        let sheet = Sheet::default()
            .number(COMMANDS_TABLE, 4, "DisplayInGUI", 0.0)
            .text(COMMANDS_TABLE, 4, "Icon", "row_icon")
            .text(COMMANDS_TABLE, 5, "Icon", "rowless_icon")
            .number(COMMANDS_TABLE, crate::game::commands::USE_ABILITY, "DisplayInGUI", 0.0)
            .text(1, 30, "Icon", "ability_icon");
        assert_eq!(sheet.strings(&command(4, vec![], vec![]), None).1, "");
        assert_eq!(sheet.strings(&command(5, vec![], vec![]), None).1, "");
        assert_eq!(
            sheet
                .strings(&command(crate::game::commands::USE_ABILITY, vec![30], vec![0]), None)
                .1,
            ""
        );
        assert_eq!(
            sheet
                .strings(
                    &command(crate::game::commands::USE_ABILITY, vec![30], vec![0, 77]),
                    Some("item_icon")
                )
                .1,
            ""
        );
    }

    /// 0x00743BAE to 0x00743BD7: an ability's use asks for the item its object 1 names (`GetObject(1)`, `GetItemById`) and,
    /// that item found, shows the item's icon (`CCItem::GetIconName` 0x00743990) in place of the ability's Icon.
    #[test]
    fn get_icon_name_0x00743b20_shows_the_item_named_by_object_1() {
        let sheet = Sheet::default()
            .number(COMMANDS_TABLE, crate::game::commands::USE_ABILITY, "DisplayInGUI", 1.0)
            .text(1, 30, "Icon", "ability_icon");
        let mut asked = Vec::new();
        let (_, icon) = command_strings(
            &command(crate::game::commands::USE_ABILITY, vec![30], vec![55, 77]),
            &|t, r, k| sheet.find(t, r, k).and_then(|v| v.0),
            &|t, r, k| sheet.find(t, r, k).and_then(|v| v.1.map(str::to_owned)),
            &|_| None,
            &mut |item| {
                asked.push(item);
                (item == 77).then(|| "item_icon".to_owned())
            },
        );
        assert_eq!(icon, "item_icon");
        assert_eq!(asked, vec![77]);
    }

    /// 0x00743BEB to 0x00743C19: an ability's use whose object 1 is no item found, or which has no object 1 (`GetObject`
    /// gives -1), shows the Icon of abi_base (table 1) at the row its int 0 names.
    #[test]
    fn get_icon_name_0x00743b20_falls_back_to_the_abilitys_icon() {
        let sheet = Sheet::default()
            .number(COMMANDS_TABLE, crate::game::commands::USE_ABILITY, "DisplayInGUI", 1.0)
            .text(COMMANDS_TABLE, crate::game::commands::USE_ABILITY, "Icon", "row_icon")
            .text(1, 30, "Icon", "ability_icon")
            .text(1, 31, "Icon", "other_icon");
        assert_eq!(
            sheet
                .strings(
                    &command(crate::game::commands::USE_ABILITY, vec![30, 31], vec![0, 77]),
                    None
                )
                .1,
            "ability_icon"
        );
        assert_eq!(
            sheet
                .strings(
                    &command(crate::game::commands::USE_ABILITY, vec![31], vec![0]),
                    Some("item_icon")
                )
                .1,
            "other_icon"
        );
        assert_eq!(
            sheet
                .strings(
                    &command(crate::game::commands::USE_ABILITY, vec![30], vec![]),
                    Some("item_icon")
                )
                .1,
            "ability_icon"
        );
    }

    /// 0x00743C03 to 0x00743C19: another type with DisplayInGUI shows its own row's Icon of table 0x5E, never an item's nor
    /// abi_base's.
    #[test]
    fn get_icon_name_0x00743b20_shows_another_commands_row_icon() {
        let sheet = Sheet::default()
            .number(COMMANDS_TABLE, 4, "DisplayInGUI", 1.0)
            .text(COMMANDS_TABLE, 4, "Icon", "row_icon")
            .text(1, 30, "Icon", "ability_icon");
        assert_eq!(
            sheet.strings(&command(4, vec![30], vec![0, 77]), Some("item_icon")).1,
            "row_icon"
        );
    }

    /// `Command::GetDisplayName` 0x00744A80: with DisplayInGUI unset on the type's row of table 0x5E (the JZ at 0x00744AED)
    /// the name is empty though the row or the ability has a string or a Label; a type with no row is the same.
    #[test]
    fn get_display_name_0x00744a80_is_empty_without_display_in_gui() {
        let sheet = Sheet::default()
            .number(COMMANDS_TABLE, 4, "DisplayInGUI", 0.0)
            .number(COMMANDS_TABLE, 4, "StrRef", 7.0)
            .text(COMMANDS_TABLE, 5, "Label", "Rowless")
            .number(COMMANDS_TABLE, crate::game::commands::USE_ABILITY, "DisplayInGUI", 0.0)
            .number(1, 30, "NameStrRef", 9.0)
            .text(1, 31, "Label", "Lbl");
        assert_eq!(sheet.strings(&command(4, vec![], vec![]), None).0, "");
        assert_eq!(sheet.strings(&command(5, vec![], vec![]), None).0, "");
        assert_eq!(
            sheet
                .strings(&command(crate::game::commands::USE_ABILITY, vec![30], vec![]), None)
                .0,
            ""
        );
        assert_eq!(
            sheet
                .strings(&command(crate::game::commands::USE_ABILITY, vec![31], vec![]), None)
                .0,
            ""
        );
    }

    /// 0x00744B0E to 0x00744B38: an ability's use is named by the talk table's text of NameStrRef on the abi_base (table 1)
    /// row its int 0 names, not by its commands.gda row's StrRef.
    #[test]
    fn get_display_name_0x00744a80_names_an_abilitys_use_by_its_name_str_ref() {
        let sheet = Sheet::default()
            .number(COMMANDS_TABLE, crate::game::commands::USE_ABILITY, "DisplayInGUI", 1.0)
            .number(COMMANDS_TABLE, crate::game::commands::USE_ABILITY, "StrRef", 7.0)
            .number(1, 30, "NameStrRef", 9.0)
            .number(1, 31, "NameStrRef", 11.0);
        assert_eq!(
            sheet
                .strings(&command(crate::game::commands::USE_ABILITY, vec![30, 31], vec![]), None)
                .0,
            "string 9"
        );
        assert_eq!(
            sheet
                .strings(&command(crate::game::commands::USE_ABILITY, vec![31], vec![]), None)
                .0,
            "string 11"
        );
    }

    /// 0x00744B42 to 0x00744BBC: an ability's use whose NameStrRef is 0 or missing (zeroed at 0x00744B03) is "?(", the
    /// ability row's Label, ")"; never the commands.gda row's StrRef or Label.
    #[test]
    fn get_display_name_0x00744a80_an_abilitys_use_without_a_string_shows_its_label() {
        let sheet = Sheet::default()
            .number(COMMANDS_TABLE, crate::game::commands::USE_ABILITY, "DisplayInGUI", 1.0)
            .number(COMMANDS_TABLE, crate::game::commands::USE_ABILITY, "StrRef", 7.0)
            .text(
                COMMANDS_TABLE,
                crate::game::commands::USE_ABILITY,
                "Label",
                "UseAbility",
            )
            .number(1, 30, "NameStrRef", 0.0)
            .text(1, 30, "Label", "Zero")
            .text(1, 31, "Label", "Missing");
        assert_eq!(
            sheet
                .strings(&command(crate::game::commands::USE_ABILITY, vec![30], vec![]), None)
                .0,
            "?(Zero)"
        );
        assert_eq!(
            sheet
                .strings(&command(crate::game::commands::USE_ABILITY, vec![31], vec![]), None)
                .0,
            "?(Missing)"
        );
    }

    /// 0x00744BFE to 0x00744C23 and 0x00744B38: another type with DisplayInGUI is named by the talk table's text of its own
    /// commands.gda row's StrRef, whatever its ints name.
    #[test]
    fn get_display_name_0x00744a80_names_another_command_by_its_rows_str_ref() {
        let sheet = Sheet::default()
            .number(COMMANDS_TABLE, 4, "DisplayInGUI", 1.0)
            .number(COMMANDS_TABLE, 4, "StrRef", 7.0)
            .number(1, 30, "NameStrRef", 9.0);
        assert_eq!(sheet.strings(&command(4, vec![30], vec![]), None).0, "string 7");
    }

    /// 0x00744C29 to 0x00744CC5: another type whose StrRef is 0 or missing (zeroed at 0x00744C14) is "?(", its row's Label,
    /// ")"; with no Label, "?()".
    #[test]
    fn get_display_name_0x00744a80_another_command_without_a_string_shows_its_label() {
        let sheet = Sheet::default()
            .number(COMMANDS_TABLE, 4, "DisplayInGUI", 1.0)
            .number(COMMANDS_TABLE, 4, "StrRef", 0.0)
            .text(COMMANDS_TABLE, 4, "Label", "Zero")
            .number(COMMANDS_TABLE, 5, "DisplayInGUI", 1.0)
            .text(COMMANDS_TABLE, 5, "Label", "Missing")
            .number(COMMANDS_TABLE, 6, "DisplayInGUI", 1.0);
        assert_eq!(sheet.strings(&command(4, vec![], vec![]), None).0, "?(Zero)");
        assert_eq!(sheet.strings(&command(5, vec![], vec![]), None).0, "?(Missing)");
        assert_eq!(sheet.strings(&command(6, vec![], vec![]), None).0, "?()");
    }

    /// A command's (name, icon) fixture: its type in each, as `GetDisplayName` and `GetIconName` would give.
    fn kind_strings(c: &crate::game::commands::CommandData) -> (String, String) {
        (format!("name {}", c.kind), format!("icon {}", c.kind))
    }

    fn queue(kinds: &[i32]) -> std::collections::VecDeque<crate::game::commands::CommandData> {
        kinds.iter().map(|&k| command(k, vec![], vec![])).collect()
    }

    /// RefreshCommandDisplayStrings 0x006AE550: the command under way gives CurrentAction its display name (0x006AE58A)
    /// and CurrentActionIcon its icon name (0x006AE5C0).
    #[test]
    fn refresh_command_display_strings_0x006ae550_shows_the_command_under_way() {
        let current = command(3, vec![], vec![]);
        let shown = refresh_command_display_strings(Some(&current), &queue(&[]), &mut kind_strings);
        assert_eq!(shown.action, ("name 3".into(), "icon 3".into()));
    }

    /// 0x006AE5CF: with no command under way, CurrentAction and its icon are blank.
    #[test]
    fn refresh_command_display_strings_0x006ae550_blanks_the_action_with_none_under_way() {
        let shown = refresh_command_display_strings(None, &queue(&[]), &mut kind_strings);
        assert_eq!(shown.action, (String::new(), String::new()));
    }

    /// 0x006AE632 to 0x006AE6B9: the front of the queue gives PendingAction and its icon; a later command is not shown.
    #[test]
    fn refresh_command_display_strings_0x006ae550_shows_the_queues_front_as_pending() {
        let current = command(3, vec![], vec![]);
        let shown = refresh_command_display_strings(Some(&current), &queue(&[5, 6]), &mut kind_strings);
        assert_eq!(shown.pending, ("name 5".into(), "icon 5".into()));
    }

    /// 0x006AE703: with an empty queue, PendingAction and its icon are blank.
    #[test]
    fn refresh_command_display_strings_0x006ae550_blanks_the_pending_with_an_empty_queue() {
        let current = command(3, vec![], vec![]);
        let shown = refresh_command_display_strings(Some(&current), &queue(&[]), &mut kind_strings);
        assert_eq!(shown.pending, (String::new(), String::new()));
    }

    /// The two halves are independent: a waiting command with none under way shows a blank action and the waiting one
    /// pending.
    #[test]
    fn refresh_command_display_strings_0x006ae550_writes_action_and_pending_independently() {
        let shown = refresh_command_display_strings(None, &queue(&[5]), &mut kind_strings);
        assert_eq!(
            shown,
            CommandDisplayStrings {
                action: (String::new(), String::new()),
                pending: ("name 5".into(), "icon 5".into()),
            }
        );
    }

    /// The strings come through `command_strings` (GetDisplayName 0x00744A80, GetIconName 0x00743B20): a pending command
    /// whose row lacks DisplayInGUI shows blank, as one under way with it shows its row.
    #[test]
    fn refresh_command_display_strings_0x006ae550_takes_each_commands_display_name_and_icon() {
        let sheet = Sheet::default()
            .number(COMMANDS_TABLE, 1, "DisplayInGUI", 1.0)
            .number(COMMANDS_TABLE, 1, "StrRef", 5.0)
            .text(COMMANDS_TABLE, 1, "Icon", "ic_attack")
            .number(COMMANDS_TABLE, 2, "DisplayInGUI", 0.0);
        let current = command(1, vec![], vec![]);
        let shown = refresh_command_display_strings(Some(&current), &queue(&[2]), &mut |c| sheet.strings(c, None));
        assert_eq!(shown.action, ("string 5".into(), "ic_attack".into()));
        assert_eq!(shown.pending, (String::new(), String::new()));
    }

    /// Another command shows its row's StrRef and Icon.
    #[test]
    fn another_command_shows_its_rows_name_and_icon_get_display_name_0x00744a80() {
        let sheet = Sheet::default()
            .number(COMMANDS_TABLE, 1, "DisplayInGUI", 1.0)
            .number(COMMANDS_TABLE, 1, "StrRef", 5.0)
            .text(COMMANDS_TABLE, 1, "Icon", "ic_attack");
        assert_eq!(
            sheet.strings(&command(1, vec![], vec![]), None),
            ("string 5".into(), "ic_attack".into())
        );
    }
}
