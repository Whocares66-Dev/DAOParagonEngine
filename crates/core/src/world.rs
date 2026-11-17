//! The world as the scripts see it (dev/plan.md, workstream 4): the game's objects by id, each
//! with its type, tag, template, place, active state, script and local variables. Paragon builds
//! it from what it loads (the module, its areas and what they place) and keeps it beside Bevy's
//! entities; the script functions read and change it.

use crate::math::Vec2;
use crate::math::Vec3;
pub mod area;
pub mod area_index;
pub mod codex;
pub mod creature;
pub mod destroy;
pub mod doors;
pub mod game;
pub mod interact;
pub mod level_files;
pub mod objects;
pub mod placement;
pub mod plots;
pub(crate) mod pool;
pub mod properties;
pub mod rooms;
pub mod transition;

use std::borrow::Borrow;
use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::Hash;

use crate::game::commands::{CommandData, Location};
use crate::game::effects::EffectData;
use crate::gui::GameMode;
use crate::gui::worldmap::NO_STRING;
use crate::random::Randoms;
use crate::scripting::events::{EventData, Queued};
use crate::scripting::value::OBJECT_INVALID;

/// script.ldf's `EVENT_TYPE_GAMEMODE_CHANGE`, raised to the module when the game mode changes.
/// An inventory owner's state key: its backpack's most slots (`SetMaxInventorySize`, 0x007CA4F0).
pub(crate) const MAX_SLOTS: &str = "max_inventory";
/// The state key of a creature's or the party's purse, in copper (`World::money`).
pub(crate) const MONEY: &str = "money";
/// The coppers in a gold coin: `Money::UpdateDenominations`' divisor of the total (0x007C9F6B, the reciprocal 0x68DB8BAD
/// shifted by 12; the IDIV's 0x2710 at 0x007C9F92).
pub const COPPERS_PER_GOLD: i32 = 10_000;
/// The coppers in a silver coin: `Money::UpdateDenominations`' divisor (0x007C9F99, the reciprocal 0x51EB851F shifted
/// by 5; the IDIV's 0x64 at 0x007C9FC6).
pub const COPPERS_PER_SILVER: i32 = 100;

/// The three coins a purse's total is shown as (the `Money` object's `Gold`, `Silver` and `Copper` attributes, +0x60,
/// +0x70 and +0x80, named by `Money::Money` 0x007CA240).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Denominations {
    pub gold: i32,
    pub silver: i32,
    pub copper: i32,
}

/// `Money::UpdateDenominations` (0x007C9F50): the total (+0x90) split into gold `total / 10000`, silver
/// `(total % 10000) / 100` and copper `total % 100`, each a signed division truncated toward zero (so a negative total
/// gives coins of its sign). The exe sets the three attributes after every write of the total (its callers `Money::Add`
/// 0x007C9FE0, `Money::Subtract` 0x007CA020 and `Money::Load` 0x007CA0C0, the only writers), so the coins are always
/// this of the total and are derived from it here.
pub fn update_denominations(total: i32) -> Denominations {
    Denominations {
        gold: total / COPPERS_PER_GOLD,
        silver: (total % COPPERS_PER_GOLD) / COPPERS_PER_SILVER,
        copper: total % COPPERS_PER_SILVER,
    }
}

/// The state key of a creature's active weapon set (`SwitchWeaponSet`'s; the combat data's equipment set).
pub(crate) const WEAPON_SET: &str = "weapon_set";

pub const GAMEMODE_CHANGE: i32 = 60;

/// script.ldf's `EVENT_TYPE_TRAINING_UNPAUSE` (0x42D), the event a training step waits for to let the player unpause.
pub const TRAINING_UNPAUSE: i32 = 1069;

/// An object's first-entry flag, in its `state`: 1 once it has been added to an area or restored from save data, after
/// which no SPAWN is sent ([`World::add_to_area`]; a creature's +0xC54, a placeable's +0x6D0, a trigger's +0x500).
pub const SPAWNED: &str = "spawned";

/// A creature's CharType, in its `state` (the byte +0x7D4; DAOLib dev/script_commands/players.md, IsHero, read
/// 2026-10-29 by lib-agent-2): 1 for a hero, which IsHero answers TRUE for and a destroy event spares. Its absence is
/// [`NO_CHAR_TYPE`]. Set from a template's `CharType` (0x006C0A41; of the shipped `.utc` only
/// aluviandarkstar's has one, 1), and to 1 on the hero `0x0069D910` builds from default_player (0x0069DA05), which the
/// world's own hero stands for. A save does not keep it (the creature writer 0x006B2470 has no CharType), so a loaded
/// hero has it from that make: `CCPlayer::CreateHero` 0x0069D910 calls `SetIsPlayerCharacter(true)` (0x0069E480, `mov
/// [ecx+0x7D4], al`, the call at 0x0069DA05) before it loads the template or the save's record, on both routes, the game
/// load (`LoadFromSavegame`, 0x0069DD16) and the party from chargen (`CreateHeroFromChargen`, 0x0069DFB8); the template's own
/// CharType is read with the current value as its default, so it keeps 1. The other party members keep the constructor's
/// [`NO_CHAR_TYPE`] unless their template has the field.
pub const CHAR_TYPE: &str = "char_type";

/// The CharType of a creature whose template has none: the constructor's. `CCCreature::InitMembers` (0x006B4070) first
/// writes 0xFF to the byte +0x7D4 (0x006B419A) and later 0 over it (0x006B453E), so a creature is made with 0, which its
/// template's read keeps as the default.
pub const NO_CHAR_TYPE: i32 = 0;

/// What the exe asks of a holder's effects as a whole ([`World::effects_requests`]): `SEffectsHolder::ApplyAllEffects` (0x007A17D0,
/// holder slot 0x14, the events off), `SEffectsHolder::RemoveAllEffects` (0x007A1710, slot 0x18, the effects kept) or
/// `CCObject::ResumeEffects` (0x006978F0), the apply and what follows it, or `EffectsHolder::RemoveSyncEffects` (0x007A0DC0,
/// `CCObject::SetActive` 0x00698CD0's deactivation, CALL at 0x00698E3A, from a caller without the effects' tables), or
/// the stop of a placeable's type 2 effects' visuals at a conversation's or a cutscene's enter
/// (`GameModes::ClearType2EffectVisualsInArea` 0x007F2FF0: its slot 0x94, `CCPlaceable::ShouldShowInteractiveEffect` 0x0074E940,
/// reads the placeable state table, then `StopEffectVisualsMatching` 0x007A07F0 with `TypeIs` 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HolderEffects {
    Apply,
    Remove,
    Resume,
    RemoveSync,
    StopType2Visuals,
}

/// An object's type, as `GetObjectType` answers it: script.ldf's `OBJECT_TYPE_*`, one bit each.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ObjectType {
    Module,
    Area,
    Store,
    Creature,
    Item,
    Trigger,
    Placeable,
    Waypoint,
    Sound,
    Party,
    /// A projectile a script fired (FireProjectile, FireHomingProjectile: effects.rs).
    Projectile,
    /// An area of effect (`CCAreaOfEffectObject`, `OBJECT_TYPE_AREAOFEFFECTOBJECT`): made by an EFFECT_TYPE_AOE's apply (aoe.rs).
    AreaOfEffect,
    /// A world map (`OBJECT_TYPE_MAP`) and one of its pins, which the scripts call locations (`OBJECT_TYPE_MAPPATCH`): worldmap.rs.
    Map,
    MapPatch,
}

impl ObjectType {
    /// Whether the exe gives its class a script variable table and a current-event slot: an area and the module by their own
    /// type bytes, any other object by a cast that answers itself for `CCObject` and what derives from it and nothing for the
    /// party, a world map and a pin (the script commands GetLocalCommand, SetLocalPlayer and GetCurrentEvent give those no
    /// table and no event).
    pub fn has_script_state(self) -> bool {
        !matches!(self, ObjectType::Party | ObjectType::Map | ObjectType::MapPatch)
    }

    /// Its `OBJECT_TYPE_*` value (script.ldf).
    pub fn bit(self) -> i32 {
        match self {
            ObjectType::Module => 4,
            ObjectType::Area => 8,
            ObjectType::Store => 16,
            ObjectType::Creature => 32,
            ObjectType::Item => 64,
            ObjectType::Trigger => 128,
            ObjectType::Placeable => 512,
            ObjectType::Waypoint => 4096,
            ObjectType::Sound => 16384,
            ObjectType::Party => 32768,
            ObjectType::Projectile => 256,
            ObjectType::AreaOfEffect => 2048,
            ObjectType::MapPatch => 65536,
            ObjectType::Map => 262144,
        }
    }

    /// Whether the exe's object is a `CCObject`, which `CClientExoApp::GetObjectById` (0x005D5BE0) answers through the
    /// object's slot +0x18 cast (0x005D5C11): everything but the module, an area, the party, a world map and a pin.
    /// `CCObject`'s vtable (0x00B0EE9C) and those of its classes hold `Stub::ReturnThis` (0x0079AF30) in the slot; the
    /// five others keep `CGameObject`'s `Stub::ReturnZero` (0x004137B0): `CCModule` 0x00B01E5C, `CCArea` 0x00B0DE04,
    /// `CCParty` 0x00B05E84, and `MapObject` 0x00B22E04 and `MapLocation` 0x00B24814, each built straight on
    /// `CGameObject` with the type bytes 0x13 and 0x11 (0x007C8A21, 0x007F7B14). The handlers that look an object up
    /// with it treat those as invalid.
    pub fn is_object(self) -> bool {
        !matches!(
            self,
            ObjectType::Module | ObjectType::Area | ObjectType::Party | ObjectType::Map | ObjectType::MapPatch
        )
    }
}

/// The plot manager's plots (`PlotManager` +0x8, a `std::list` of (key, four words) nodes: 0x0075CE00 walks it from the head
/// to write the save, every entry, in the order the list holds): kept in the order they were made, which a save's plot list
/// shows. A key found by hash beside the list; nothing is ever taken out but all of them (`create_party`).
#[derive(Clone, Debug, Default)]
struct PlotContainer {
    entries: Vec<(String, [u32; 4])>,
    index: HashMap<String, usize>,
}

impl PlotContainer {
    fn get(&self, key: &str) -> Option<[u32; 4]> {
        self.index.get(key).map(|&i| self.entries[i].1)
    }

    /// The words of `key`, the entry made at the end of the list where there is none.
    fn entry(&mut self, key: &str) -> &mut [u32; 4] {
        let i = *self.index.entry(key.to_owned()).or_insert_with(|| {
            self.entries.push((key.to_owned(), [0; 4]));
            self.entries.len() - 1
        });
        &mut self.entries[i].1
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.index.clear();
    }
}

/// An object's local variables by name, as `GetLocal*` and `SetLocal*` keep them: its template's
/// VarTable's, then what scripts set. A variable never set reads as its type's zero.
#[derive(Clone, Debug, Default)]
pub struct Locals {
    pub ints: Vars<i32>,
    pub floats: Vars<f32>,
    pub strings: Vars<String>,
    pub objects: Vars<u32>,
    pub events: HashMap<String, EventData>,
    pub effects: HashMap<String, EffectData>,
    /// Resources by name (`GetLocalResource`), held as their names.
    pub resources: Vars<String>,
    pub locations: HashMap<String, Location>,
    /// Players and item properties by name, as the handles the scripts gave (objects.rs). `GetSaveLabelForType` (0x007024A0)
    /// and `WriteValueField` (0x00702BC0) handle only int, float, string, object and resource, so these are not saved.
    pub players: HashMap<String, crate::scripting::value::Value>,
    pub commands: HashMap<String, CommandData>,
    pub item_properties: HashMap<String, crate::scripting::value::Value>,
}

/// The kinds of variable a save keeps (`ScriptVarTable`'s SVI1, SVF1, SVS1, SVO1 and SVR1 elements): `GetSaveLabelForType`
/// (0x007024A0) and `WriteValueField` (0x00702BC0) handle only these five; the writer and the readers (0x00705E90, 0x007053D0)
/// skip the rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LocalKind {
    Int,
    Float,
    Text,
    Object,
    Resource,
}

/// One type's variables of an object: a `ScriptVariableTable` bucket. Every write through it sets the variable's changed byte
/// (the record's +0x10), as the exe's table setters do, so no writer can leave an engine-set value out of a save;
/// `ScriptVariableTable::WriteToSave` (0x00705A70) writes only the changed ones. Only [`Vars::declare`], the template's
/// declaration of a variable, leaves the byte clear. Reads are the map's.
#[derive(Clone, Debug)]
pub struct Vars<T> {
    map: HashMap<String, T>,
    changed: HashSet<String>,
}

impl<T> Default for Vars<T> {
    fn default() -> Self {
        Vars {
            map: HashMap::new(),
            changed: std::collections::HashSet::new(),
        }
    }
}

impl<T> Vars<T> {
    pub fn get<Q: ?Sized + Hash + Eq>(&self, name: &Q) -> Option<&T>
    where
        String: Borrow<Q>,
    {
        self.map.get(name)
    }
    pub fn contains_key<Q: ?Sized + Hash + Eq>(&self, name: &Q) -> bool
    where
        String: Borrow<Q>,
    {
        self.map.contains_key(name)
    }
    pub fn iter(&self) -> impl Iterator<Item = (&String, &T)> {
        self.map.iter()
    }
    pub fn keys(&self) -> impl Iterator<Item = &String> {
        self.map.keys()
    }
    pub fn values(&self) -> impl Iterator<Item = &T> {
        self.map.values()
    }
    pub fn len(&self) -> usize {
        self.map.len()
    }
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
    /// Whether the variable's changed byte is set.
    pub fn is_changed<Q: ?Sized + Hash + Eq>(&self, name: &Q) -> bool
    where
        String: Borrow<Q>,
    {
        self.changed.contains(name)
    }
    /// Every variable becomes the template's declaration: the changed bytes are cleared.
    pub fn mark_all_declared(&mut self) {
        self.changed.clear();
    }
    /// A setter's store: the value is kept and the changed byte set.
    pub fn insert(&mut self, name: String, value: T) -> Option<T> {
        self.changed.insert(name.clone());
        self.map.insert(name, value)
    }
    /// The template's declaration of a variable: the value is kept and the changed byte left as it is.
    pub fn declare(&mut self, name: String, value: T) -> Option<T> {
        self.map.insert(name, value)
    }
    /// A table setter's store with create 1 (`ScriptBackend::ForScript_SetLocalInt` 0x00703DB0 and its siblings, as the
    /// VarTable reader 0x00704240 calls them): the value is kept, and the changed byte is set where `changed` is true
    /// (`MOV byte [EAX + 0x10], 1` at 0x00703DD3) and left as it is where it is false (the `JZ` at 0x00703DD1).
    pub fn set_local(&mut self, name: String, value: T, changed: bool) -> Option<T> {
        if changed {
            self.insert(name, value)
        } else {
            self.declare(name, value)
        }
    }
    /// A variable edited in place: the changed byte is set.
    pub fn get_mut(&mut self, name: &str) -> Option<&mut T> {
        let v = self.map.get_mut(name)?;
        self.changed.insert(name.to_owned());
        Some(v)
    }
    pub fn remove(&mut self, name: &str) -> Option<T> {
        self.changed.remove(name);
        self.map.remove(name)
    }
    pub fn clear(&mut self) {
        self.map.clear();
        self.changed.clear();
    }
}

impl<T> std::ops::Index<&str> for Vars<T> {
    type Output = T;
    fn index(&self, name: &str) -> &T {
        &self.map[name]
    }
}

impl<'a, T> IntoIterator for &'a Vars<T> {
    type Item = (&'a String, &'a T);
    type IntoIter = std::collections::hash_map::Iter<'a, String, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.map.iter()
    }
}

/// A variable's value as a save holds it: one of the five kinds [`LocalKind`] names.
#[derive(Clone, Debug, PartialEq)]
pub enum SavedVar {
    Int(i32),
    Float(f32),
    Text(String),
    Object(u32),
    Resource(String),
}

impl Locals {
    /// The variables as `ScriptVariableTable::WriteToSave` (0x00705A70) writes them, for every object (creature,
    /// placeable, item, area, module): only a record whose changed byte (+0x10) is set, and only the five types
    /// `GetSaveLabelForType` (0x007024A0) and `WriteValueField` (0x00702BC0) handle: int 1, float 2, string 3, object 4,
    /// resource 12. A player or item-property variable is not written. By name, the kinds of one name in that order.
    pub fn write_to_save(&self) -> Vec<(String, SavedVar)> {
        let mut out = Vec::new();
        for (name, v) in &self.ints {
            if self.ints.is_changed(name) {
                out.push((name.clone(), SavedVar::Int(*v)));
            }
        }
        for (name, v) in &self.floats {
            if self.floats.is_changed(name) {
                out.push((name.clone(), SavedVar::Float(*v)));
            }
        }
        for (name, v) in &self.strings {
            if self.strings.is_changed(name) {
                out.push((name.clone(), SavedVar::Text(v.clone())));
            }
        }
        for (name, v) in &self.objects {
            if self.objects.is_changed(name) {
                out.push((name.clone(), SavedVar::Object(*v)));
            }
        }
        for (name, v) in &self.resources {
            if self.resources.is_changed(name) {
                out.push((name.clone(), SavedVar::Resource(v.clone())));
            }
        }
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    /// A saved variable stored over what the object has (its template's, an area's): the loaders (0x00705E90,
    /// 0x007053D0) store each as a setter does, the changed byte set, so the next save writes it again.
    pub fn read_from_save(&mut self, name: &str, value: SavedVar) {
        let name = name.to_owned();
        match value {
            SavedVar::Int(i) => _ = self.ints.insert(name, i),
            SavedVar::Float(f) => _ = self.floats.insert(name, f),
            SavedVar::Text(t) => _ = self.strings.insert(name, t),
            SavedVar::Object(o) => _ = self.objects.insert(name, o),
            SavedVar::Resource(r) => _ = self.resources.insert(name, r),
        }
    }

    /// The variables held now are the declaration (a campaign's, a template's): no changed byte is set.
    pub fn mark_all_declared(&mut self) {
        self.ints.mark_all_declared();
        self.floats.mark_all_declared();
        self.strings.mark_all_declared();
        self.objects.mark_all_declared();
        self.resources.mark_all_declared();
    }

    /// Whether the variable's changed byte is set.
    pub fn is_changed(&self, kind: LocalKind, name: &str) -> bool {
        match kind {
            LocalKind::Int => self.ints.is_changed(name),
            LocalKind::Float => self.floats.is_changed(name),
            LocalKind::Text => self.strings.is_changed(name),
            LocalKind::Object => self.objects.is_changed(name),
            LocalKind::Resource => self.resources.is_changed(name),
        }
    }

    /// An int set as a script's `SetLocalInt` (create 1) does: stored and marked changed.
    pub fn set_int(&mut self, name: &str, value: i32) {
        self.ints.insert(name.to_owned(), value);
    }
}

/// A journal entry as a save keeps it (`QEST`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct JournalEntry {
    pub resref: String,
    pub parent: String,
    pub group: String,
    pub completed: bool,
    pub title: Option<u32>,
    pub text: Option<u32>,
    /// Changed since the player last looked (the journal screen marks it). A save keeps it for the active list's entries only
    /// (0x409C, `Journal::WriteToSave` 0x006ED991; [`Journal::write_to_save`]).
    pub updated: bool,
    /// The tag of the area the quest sends the player to (QEST's area tag), "" for none.
    pub area: String,
    /// The offer the entry keeps (`OfferId`, +0x180, `Journal::AddEntry` 0x006F1D7F): the save's `SavegameJournalOfferID` (16541),
    /// "" when the save has none (0x006F7626).
    pub offer_id: String,
}

/// A group of the journal's PlotGroups (`PlotGroup`, 0xE4 bytes, made by `Journal::AddPlotGroup` 0x006F1DF0): its resref, its
/// name, and the values a save's GROU list sets on it at the load (`Journal::ReadFromSave` 0x006F73B0 on): its Priority (+0xD4) and
/// whether it is open in the current list (+0xB4) and the completed one (+0xC4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlotGroup {
    pub resref: String,
    /// Its `Name` (the TlkString attribute at +0x80, bound by name in `PlotGroup::PlotGroup` 0x006EC420): the string id
    /// `AddPlotGroup` was last given for it, [`NO_STRING`] for none (the empty LocString a save's GROU list passes).
    pub name: u32,
    /// Its Priority (+0xD4): [`PLOT_GROUP_UNSET`] until a quest is first filed under it, which gives it the next id
    /// (`PlotGroup::AssignIdIfUnset` 0x006EB5C0, [`Journal::assign_id_if_unset`]), or until a save's GROU list sets it.
    pub priority: u16,
    pub open_in_current: bool,
    pub open_in_completed: bool,
}

/// A plot group's Priority before one is given: the constructor's (`PlotGroup::PlotGroup` 0x006EC420, `MOV dword ptr
/// [ESP+0x48],0xffff` at 0x006EC4D2 for +0xD4), and the value of `g_plotGroupLastId` (0x00C04410) the exe starts with and a load
/// resets it to (0x006F7326).
pub const PLOT_GROUP_UNSET: u16 = 0xFFFF;

/// The name of the group with no resref, the quests filed under no group: the string `PlotManager::LoadPlotResources` (0x0075DB80)
/// gives `AddPlotGroup("", ...)` after the last plot (`PUSH 0x557f7` at 0x0075E255, "Unsorted Quests" in the core's talk table).
pub const UNSORTED_QUESTS_NAME: u32 = 0x557F7;

/// `PlotGroup::PlotGroup` (0x006EC420): the group of that resref and name (+0x58 and +0x80, from its two arguments), open in both
/// lists (+0xB4 and +0xC4 made with 1, 0x006EC4A8 and 0x006EC4BD), the Priority unset (0x006EC4D2).
pub fn plot_group(resref: &str, name: u32) -> PlotGroup {
    PlotGroup {
        resref: resref.to_owned(),
        name,
        priority: PLOT_GROUP_UNSET,
        open_in_current: true,
        open_in_completed: true,
    }
}

/// The journal: the quests active and completed, and the one marked active (the map points to its destination).
#[derive(Clone, Debug)]
pub struct Journal {
    pub active: Vec<JournalEntry>,
    pub completed: Vec<JournalEntry>,
    /// The third entry list (+0x44), where `AddEntry` files a part whose quest isn't in PlotList yet; bound to no attribute, so
    /// no screen shows it (world/plots.rs `update_entry` moves its entries into `active`). Saved as field 0x408A.
    pub bare: Vec<JournalEntry>,
    /// The journal's `PlotGroups` (Journal+0xA0, bound by name at 0x006F668F; `Journal::IsInPlotGroups` 0x006EBAC0 compares a
    /// name case-insensitively with each group's ResRef; `Journal::AddPlotGroup` 0x006F1DF0 is the only writer). The save's GROU
    /// list (0x408D) adds to it on load (0x006F7290, [`Journal::read_plot_group_from_save`]), with no name; the plot manager's load
    /// (0x0075DB80), which a game load runs after (`CCParty::Load` at 0x006C817E, after `CCModule::Load` at 0x006C7B83), names
    /// those of its plots and adds the rest of the plots of entry type 14, then the group "" (the host's `fill_journal`).
    pub groups: Vec<PlotGroup>,
    /// The resref of the quest `SetActiveQuest` marked.
    pub marked: String,
    /// The conversations the journal remembers (the "story so far", Journal+0x13C), the newest first, each its lines as
    /// `[speaker's name strref (0 for the player's), line strref, reply]`. See `begin_conversation` and the two line adders.
    pub conversations: Vec<Vec<[u32; 3]>>,
    /// The codex's groups and entries (world/codex.rs).
    pub codex: codex::Codex,
    /// The last Priority given a plot group (`g_plotGroupLastId`, the global at 0x00C04410, read and written by
    /// `PlotGroup::AssignIdIfUnset` 0x006EB5C0 and `Journal::ReadFromSave` 0x006F7290 alone). The exe keeps it for the process, so
    /// a new game after a load goes on from the loaded one's; Paragon's journal is made anew with each game, so it starts from
    /// [`PLOT_GROUP_UNSET`] there. The ids stay in the order groups are first filed under either way, which is what the journal
    /// screen sorts by.
    pub plot_group_last_id: u16,
}

impl Default for Journal {
    fn default() -> Self {
        Self {
            active: Vec::new(),
            completed: Vec::new(),
            bare: Vec::new(),
            groups: Vec::new(),
            marked: String::new(),
            conversations: Vec::new(),
            codex: codex::Codex::default(),
            plot_group_last_id: PLOT_GROUP_UNSET,
        }
    }
}

/// How many conversations the journal keeps (Journal's constructor 0x006F6350 stores 0x19 at +0x1E8, 0x006F6577).
const JOURNAL_CONVERSATIONS: usize = 25;

/// A journal entry as `Journal::WriteToSave` (0x006ED770) writes it: the six fields every list writes (resref 0x407E, title
/// 0x407B, text 0x407C, parent 0x407D, area tag 0x4080, and the completed byte 0x408B and group 0x408C where the struct has them),
/// and the two only the active list (PlotList, +0x58) writes: Updated (0x409C, +0x170, at 0x006ED991) and the offer (0x409D,
/// +0x180, at 0x006ED905). The completed list's loop (0x006ED9FE to 0x006EDB26) and the third list's (0x006EDBB4 to 0x006EDCE0)
/// write neither: `None` there.
#[derive(Clone, Debug, PartialEq)]
pub struct JournalWritten<'a> {
    pub entry: &'a JournalEntry,
    pub updated: Option<bool>,
    pub offer_id: Option<&'a str>,
}

impl Journal {
    /// `Journal::WriteToSave` (0x006ED770): the three entry lists as the save writes them, each in its order: the active list
    /// (0x4079) with each entry's Updated and offer, the completed list (0x407A) and the third list (0x408A) without them.
    pub fn write_to_save(&self) -> [Vec<JournalWritten<'_>>; 3] {
        let active = self
            .active
            .iter()
            .map(|entry| JournalWritten {
                entry,
                updated: Some(entry.updated),
                offer_id: Some(entry.offer_id.as_str()),
            })
            .collect();
        fn bare_of(list: &[JournalEntry]) -> Vec<JournalWritten<'_>> {
            list.iter()
                .map(|entry| JournalWritten {
                    entry,
                    updated: None,
                    offer_id: None,
                })
                .collect()
        }
        [active, bare_of(&self.completed), bare_of(&self.bare)]
    }

    /// Whether a name is one of the groups (`Journal::IsInPlotGroups` 0x006EBAC0, ignoring case).
    pub fn has_group(&self, name: &str) -> bool {
        self.groups.iter().any(|g| g.resref.eq_ignore_ascii_case(name))
    }

    /// `Journal::AddPlotGroup` (0x006F1DF0): the group of that resref (`FindGroup` 0x006F13B0, ignoring case) given the name (its
    /// Name attribute's set, the call through slot 0x54 of +0x80 at 0x006F1EC1), or a new one of that resref and name, pushed once
    /// (the constructor's call at 0x006F1E4A).
    pub fn add_plot_group(&mut self, resref: &str, name: u32) -> &mut PlotGroup {
        let at = match self.groups.iter().position(|g| g.resref.eq_ignore_ascii_case(resref)) {
            Some(at) => {
                self.groups[at].name = name;
                at
            }
            None => {
                self.groups.push(plot_group(resref, name));
                self.groups.len() - 1
            }
        };
        &mut self.groups[at]
    }

    /// `PlotGroup::AssignIdIfUnset` (0x006EB5C0) on the group of that name (`FindGroup`, ignoring case), from the new-entry branch
    /// of `Journal::UpdateEntry` (the call at 0x006F5200): a group whose Priority is unset takes the next id, `g_plotGroupLastId`
    /// plus 1 as a u16 (0x006EB5D4-0x006EB5DF), so the first group filed under is 0 and later ones count up.
    pub fn assign_id_if_unset(&mut self, group: &str) {
        let Some(g) = self.groups.iter_mut().find(|g| g.resref.eq_ignore_ascii_case(group)) else {
            return;
        };
        if g.priority == PLOT_GROUP_UNSET {
            self.plot_group_last_id = self.plot_group_last_id.wrapping_add(1);
            g.priority = self.plot_group_last_id;
        }
    }

    /// One group of a save's GROU list (0x408D) as `Journal::ReadFromSave` (0x006F7290) reads it: added (`AddPlotGroup`
    /// 0x006F1DF0) with an empty name (a LocString made by its default constructor, 0x004D1BD0 at 0x006F7398: the save keeps no
    /// name), its Priority (0x4091) and open flags (0x408F, 0x4090) set, and `g_plotGroupLastId` raised to the Priority when
    /// the id is unset or below it (0x006F7461-0x006F748F: an unset id takes any value, an unset Priority never raises a set id,
    /// and `JBE` at 0x006F7486 keeps a set id not below the Priority).
    /// The caller resets the id first ([`Journal::default`], the load's `MOV word ptr [0x00c04410],0xffff` at 0x006F7326).
    pub fn read_plot_group_from_save(
        &mut self,
        resref: &str,
        priority: u16,
        open_in_current: bool,
        open_in_completed: bool,
    ) {
        let group = self.add_plot_group(resref, NO_STRING);
        group.priority = priority;
        group.open_in_current = open_in_current;
        group.open_in_completed = open_in_completed;
        let last = self.plot_group_last_id;
        if last == PLOT_GROUP_UNSET || (priority != PLOT_GROUP_UNSET && priority > last) {
            self.plot_group_last_id = priority;
        }
    }

    /// A save's conversation records (field 0x4084, the newest first) as `Journal::ReadFromSave` (0x006F7290) replays them: from the
    /// last to the first (0x006F7FCF on), a record with no lines skipped with none begun (0x006F803D), else
    /// `BeginConversationRecord` (0x006F4A40) and each line added, a reply (byte 0x4088) by `AddPlayerConversationLine` (0x006F26B0)
    /// and any other by `AddConversationLine` (0x006F25E0, the branch at 0x006F80B7). So a load keeps at most 25 and none empty.
    pub fn read_conversations_from_save(&mut self, records: &[Vec<[u32; 3]>]) {
        for record in records.iter().rev().filter(|r| !r.is_empty()) {
            self.begin_conversation();
            for &[speaker, text, reply] in record {
                if reply != 0 {
                    self.add_player_line(text);
                } else {
                    self.add_conversation_line(speaker, text);
                }
            }
        }
    }

    /// A conversation begins (`Journal::BeginConversationRecord` 0x006F4A40, from `GameModeDialog::BeginConversation`
    /// 0x0069156F): a new record at the front, the oldest let go past 25.
    pub fn begin_conversation(&mut self) {
        self.conversations.insert(0, Vec::new());
        self.conversations.truncate(JOURNAL_CONVERSATIONS);
    }

    /// A line shown (`Journal::AddConversationLine` 0x006F25E0, from `GameModeDialog::ShowLine` 0x0068E3D4): the speaker's
    /// name strref and the line's, added to the newest record. Nothing is added with no record.
    pub fn add_conversation_line(&mut self, speaker: u32, text: u32) {
        if let Some(record) = self.conversations.first_mut() {
            record.push([speaker, text, 0]);
        }
    }

    /// A reply taken (`Journal::AddPlayerConversationLine` 0x006F26B0, from `GameModeDialog::TakeReply` 0x0068DB86, when
    /// the reply has text): the player's line, speaker 0 and the reply flag set.
    pub fn add_player_line(&mut self, text: u32) {
        if let Some(record) = self.conversations.first_mut() {
            record.push([0, text, 1]);
        }
    }
}

/// The LOD class a `CCObject` is constructed with (+0x240, 0x00699AB2), and the two it is later given: a member of the party or the
/// non-party followers (0x00637760, 0x00634352), and a former one or one given an appearance (0x0063791A, 0x00631E80, 0x006C1551).
pub const LOD_CLASS_CONSTRUCTED: i32 = 2;
pub const LOD_CLASS_PARTY: i32 = 0;
pub const LOD_CLASS_LEFT: i32 = 1;

/// The bits of the four model levels in a holder's unavailable levels (`ForceModelLevel` 0x007CD160: `AND 0xF` on the shifted
/// complement).
pub const MODEL_LEVELS: u8 = 0xF;
/// Level 1's bit, which `AnimBase::UnavailableLevels` (0x00A5CB10) always sets in what it answers (`OR EAX, 2`), so the band's
/// choice (0x00A5D5D0) never takes level 1 from a row (band 1 is kept only where no level is free, 0x00A5D606) and `CCObject::GetUnavailableLevels` (0x00695240) answers it set.
pub const LEVEL_1_UNAVAILABLE: u8 = 2;
/// The model level `CCObject::GetModelLodLevel` (0x00695DE0) answers an object with no model (`OR EAX, 0xffffffff` at
/// 0x00695DE6), and the one `CCObject::CCObject` (0x006999A5) and `RestoreLodState` (0x006952EC) leave kept at +0x428.
pub const NO_MODEL_LEVEL: i32 = -1;

/// The unavailable levels `EC::Cutscene::Actor::ForceModelLevel` (0x007CD160) gives the actor's model: every level but its
/// CutsceneActorLod (+0x4E8), `~(1 << (lod & 0x1F)) & 0xF`. The shift takes the low five bits of any value, so a lod of -1 or
/// of 4 and up leaves no level free (0xF), and the band's choice then falls back to the band itself (0x00A5D5D0).
pub fn forced_unavailable_levels(lod: i32) -> u8 {
    // The shift count is CL's low five bits, as the x86 SHL masks it (0x007CD16E): `wrapping_shl` masks the same way.
    (!1u32.wrapping_shl(lod as u32) & u32::from(MODEL_LEVELS)) as u8
}

/// One of the game's objects.
#[derive(Clone, Debug)]
pub struct Object {
    pub id: u32,
    pub kind: ObjectType,
    pub tag: String,
    /// Its template's name (a `.utc`, `.utp`, ... without the extension).
    pub resref: String,
    /// The area it is in; the module's own id for an area, none for the module.
    pub area: u32,
    /// Where it is, in the game's axes (z up).
    pub position: Vec3,
    /// Its orientation vector, `CCObject` +0x130, in the game's axes: the one stored truth of where it faces, written raw by
    /// `CCObject::SetOrientation` (0x00694CE0), neither normalized nor flattened. The constructor's is (0, 1, 0) (0x006999E8).
    /// Movement, root motion and `SetFacingAngle` write it horizontal and unit ([`Object::set_facing`]); `SetLocation`,
    /// `CreateObject`, `JumpToLocation` and the party picker copy a location's or a marker's as it is, (0, 0, 0) for one
    /// never set; `SetOrientation`, `SetFacing` on an inactive object and the loaders leave it unit but possibly tilted
    /// (DAOLib dev/script_commands/posorient.md, "Who can leave a creature's +0x130 tilted or not unit"). The model takes its
    /// yaw alone ([`Object::facing`]); the melee ring and `GetAngleBetweenObjects` read it in 3-D.
    pub orientation: Vec3,
    /// The quaternion its placement was read with, `CCObject` +0x140 (x, y, z, w): field 5 of the struct it was loaded from
    /// (`CCObject::LoadPlacementFromStruct` 0x00697B50, which then gives +0x130 its Y axis), the constructor's identity
    /// (0x006997E3 to 0x006997F7) for one never loaded. A placeable's model is turned by it when it is made
    /// (`CCPlaceable::OnModelReady` 0x00751FB0, its `AnimBase::SetOrientation` at 0x00752015), so its pitch and roll are what the save writes ([`Object::saved_rotation`]).
    pub rotation: crate::math::Quat,
    pub active: bool,
    /// A deactivation pending: the exe's creature byte +0x421, set by a CommandMoveToLocation with
    /// bDeactivateAtEnd when it starts (0x00745770, lib-agent-2's reading) and cleared by
    /// SetActive. While set the object answers inactive (`is_active`); the move's end, however it
    /// ends, deactivates it (commands.rs). The exe's animated SetObjectActive(FALSE) sets it too
    /// (0x00661B1F); that animation is not played here, so nothing else sets it.
    pub deactivating: bool,
    /// The current command whose sub-actions are all done, and the step that finished them: its id and `World::step`
    /// then. The exe's command has no sub-action left (its record's +0x14 is 0) and stays current until the head of the
    /// object's next `StepCommands` (0x0073D320) ends it with `ClearCurrentCommand(1, 1, 1, 0)`, unless a clear (a
    /// handler's, an event's) takes it first (`World::complete`, `events::end_finished_command`). A mark for another
    /// id than the current command's is stale and means nothing.
    pub finished: Option<(u64, u64)>,
    /// The id of the Sheathing command under way whose first sub-action, the wait (36), is still running: its start
    /// (`Commands::SheathingStart` 0x007429F0) adds the wait with byte +4 0 (`PUSH 0` at 0x00742A5C), then the draw or
    /// sheathe (48) with byte +4 1 (`PUSH 0x1` at 0x00742A99), so the command gives way to a soft clear only while it waits
    /// (`ClearCurrentCommand` 0x0073C77F reads the front sub-action's byte). A mark for another id is stale.
    pub sheathing_wait: Option<u64>,
    /// Its place in the tag index's order (`World::by_tag`): the world's registration count when
    /// it was added or last given a tag, the newest first among equal tags.
    pub registered: u64,
    /// The order it joined its area in: the world's join count when it was added or last put in another area
    /// (`CCArea::AddToMobileObjectList` 0x00682420 pushes a creature on the area's +0x680 list where it is not, so the
    /// list is in this order). [`add_to_object_lists`] gives it.
    pub area_joined: u64,
    /// An area's area list, the campaign's group of areas it is built with (`World::by_tag`); empty
    /// for none known and for every other object.
    pub list: String,
    /// The script its events go to (`.ncs` without the extension); empty for none.
    pub script: String,
    pub locals: Locals,
    /// Its commands waiting, and the one under way.
    pub commands: VecDeque<CommandData>,
    pub current: Option<CommandData>,
    /// The saved sub-actions of `current`, put back by a load and not yet taken up by the host: the command resumes from
    /// them, it does not begin (`restore_commands`).
    pub resumed: Option<Vec<crate::game::commands::Subaction>>,
    /// The command it last finished (`GetPreviousCommand`).
    pub previous: Option<CommandData>,
    /// What `SetCommandResult` last set.
    pub command_result: i32,
    /// Its row of apr_base (a creature's appearance), 0 for none.
    pub appearance: i32,
    /// Its LOD class (`CCObject` +0x240, which `LodManager::UpdateObjectBand` 0x00618A90 files its distances under): 2 as
    /// constructed (0x00699AB2, [`LOD_CLASS_CONSTRUCTED`]), 0 once in the party or the non-party followers (`CCParty::Add`
    /// 0x00637760, `AddNonPartyFollower` 0x00634352), 1 once removed from either (`CCParty::Remove` 0x0063791A,
    /// `RemoveNonPartyFollower` 0x00631E80) or given an appearance (`CCCreature::SetAppearance` 0x006C1551).
    pub lod_class: i32,
    /// Its model holder's unavailable levels (`AnimBase` +0x15C, written by `AnimBase::SetUnavailableLevels` 0x00A5CAE0): the
    /// levels the band's choice passes over (0x00A5D5D0). 0 as made; [`forced_unavailable_levels`] at a cut's bind
    /// (`ForceModelLevel` 0x007CD160); 0 again where it leaves the party or the non-party followers (`CCParty::Remove`
    /// 0x00637913, `RemoveNonPartyFollower` 0x00631E79). Not saved: a load makes the holder anew.
    pub unavailable_levels: u8,
    /// The unavailable levels `CCObject::SaveLodState` (0x006952A0) kept at +0x424 for `RestoreLodState` (0x006952C0): what
    /// `GetUnavailableLevels` answered, level 1 set.
    pub saved_unavailable_levels: u8,
    /// The model level `CCObject::SaveLodState` (0x006952A0) kept at +0x428 for `RestoreLodState` (0x006952C0): what
    /// `GetModelLodLevel` (0x00695DE0) answered. [`NO_MODEL_LEVEL`] as constructed (0x006999A5) and once restored (0x006952EC).
    pub saved_model_level: i32,
    /// Whether its model is in the scene, and the fade between (the band pass's show and hide, `party::set_shown`): a
    /// creature's and a placeable's alike (`CCObject::SetVisible` 0x0069A950 is the one body, 0x00695A90 the fade).
    pub scene: crate::world::objects::scene::Scene,
    /// Its state by name (group, team, combat state, rank, ...: creature.rs), the template's
    /// where the host gives it.
    pub state: HashMap<&'static str, i32>,
    /// Where it roams about and how far.
    pub roam: Option<Location>,
    pub roam_radius: f32,
    /// How bloodied it is (`SetCreatureGoreLevel`), 0 to 1.
    pub gore: f32,
    /// The alpha scale its alpha effects make (`SEffectsHolder::SetFadeScale` 0x00699F60, +0x94): 1.0 until one applies. Neither
    /// `SEffectsHolder::SEffectsHolder` (0x0079F460) nor `CCObject::CCObject` (0x00699670) writes +0x94, so the exe starts it as
    /// the allocation leaves it (the field is the effects holder's +0x94, the object's +0x104); 1.0 is what an alpha effect's
    /// removal stores (`RemoveAlpha` 0x0079FA30, the product from 1.0) and what a door's state update stores while it blocks
    /// (`UpdateDoorCollision` 0x0074E850: its slot 0x5C call on +0x70 is `SetFadeScale`, vtable 0x00B1BF5C).
    pub fade_scale: f32,
    /// `CCObject` +0x23C, the object's shown-in-room flag (`SetShownInRoom` 0x0069B640, read by `GetShownInRoom` 0x006951C0 and
    /// `GETISVISIBLE`): the constructor's 0 (0x006998B3) until a creature's client update sets it from its room
    /// ([`crate::world::creature::refresh_shown_in_room`]), or a placeable's from its rooms' state ([`crate::world::objects::placeables::placeable_ai_update`]).
    pub shown_in_room: bool,
    /// `CCObject` +0x23D: whether the client update keeps +0x23C from the room (the constructor's 1; a cut's suspension clears it
    /// for the party and the release sets it again, `CCArea::SuspendForCutscene` 0x0067C980, `ResumeAfterCutscene` 0x0067CAD0).
    pub shown_automatic: bool,
    /// `CCObject` +0x42D, the highlighted byte (`CCObject::SetHighlighted` 0x00694E10, slot 0x1AC): set on the explore mode's
    /// cursor object and a creature's body bag with it ([`crate::input::pick::update_highlighted_object`]), which the
    /// interaction markers read (0x006A52D3, 0x0074CA80 to 0x0074CA91). Clear as made.
    pub highlighted: bool,
    /// A creature's sub-action progress (`CCCreature` +0xB64, made on first use by `GetOrCreateSubActionProgress` 0x006AB440; a
    /// zeroed record is the same as none): the bar the action-bar floaty shows ([`crate::game::cast::SubActionProgress`]).
    pub progress: crate::game::cast::SubActionProgress,
    /// How far from its edge a user stands to use it, metres: `CCObject` +0x3CC, `GetInteractionRadius` 0x006953D0 (the
    /// constructor's 0, `ReadFields` 0x0069AAD0 over the instance's or the template's `InteractRadius`, saved as
    /// `SavegameInteractionRadius` 16262). A placeable's approach adds it to the user's PersonalSpace
    /// ([`crate::ai::pathfinding::grid::WalkGrid::melee_ring_spot`]).
    pub interaction_radius: f32,
    /// The abilities it has, in the order given (abilities.rs: the exe's per-type vectors).
    pub abilities: crate::game::combat::abilities::Abilities,
    /// The event types its script is not sent (EnablevEvent).
    pub disabled_events: std::collections::HashSet<i32>,
    /// The event its script is handling now (`CCObject +0x2A8`, `currentScriptEvent`, which `GetCurrentEvent` 0x00658210 reads
    /// for the object running the script; an area's is +0x3C4, the module's +0x390): `DeliverEventScript` (0x006985F0) sets it
    /// before the script runs (0x00698669) and puts back what it was after (0x00698828), so a script run on another object
    /// reads that object's own, none outside a delivery. Set by [`crate::vm::events::run_event`].
    pub current_event: Option<crate::scripting::events::EventData>,
    /// The effects on it (their ids the game's, effects.rs).
    pub effects: crate::game::effects::EffectList,
    /// Its properties (properties.gda's rows) by (property, value type: total, base, current,
    /// modifier), as `SetCreatureProperty` sets them; 0 where never set, a total or a current
    /// never set derived from the others (combat.rs's `property`).
    pub properties: HashMap<(i32, i32), f32>,
    /// Its text fields by name: its name as `SetName` gave it, a placeable's key tag and popup
    /// text (objects.rs), the template's where the host gives them.
    pub strings: HashMap<&'static str, String>,
    /// The destroy-pending flag (+0x2BD), set by `DestroyObject` (0x00696A60) with its event 0xB in the queue ([`destroy`]).
    pub destroy_pending: bool,
    /// Its threat table, cooldowns, perception list, tactics and heartbeat (combat.rs, party.rs).
    pub creature: crate::game::combat::CreatureData,
    /// An item's own values (items.rs); none for any other object.
    pub item: Option<crate::game::items::ItemData>,
    /// A creature's equipped items by slot (`INVENTORY_SLOT_*`): its active weapon set's.
    pub equipped: std::collections::BTreeMap<i32, u32>,
    /// The weapons of its weapon sets not active, by (set, slot).
    pub weapon_sets: std::collections::BTreeMap<(i32, i32), u32>,
    /// What it holds and has not equipped: a creature's backpack, a placeable's or a store's
    /// contents, in the order they came. A member of the party pool has none of its own: its backpack is
    /// the party object's (`World::pack_of`); read and write it through `World::backpack` and
    /// `Functions::put_in`.
    pub inventory: Vec<u32>,
    /// The recipes a creature outside the party pool has taken (its own `Inventory`'s +0x38, `loot::add_item`); the
    /// party's are `World::recipes`. None for any other object.
    pub recipes: Vec<i32>,
    /// A projectile's own values (effects.rs); none for any other object.
    pub projectile: Option<crate::game::effects::projectiles::Projectile>,
    /// A store's own values (store.rs); none for any other object.
    pub store: Option<crate::game::store::StoreData>,
    /// An area of effect's own values (aoe.rs); none for any other object.
    pub aoe: Option<crate::game::combat::aoe::AoeData>,
}

/// What `CAppearance::SetGender` takes off the gender byte before its range test (`SUB DL, 1`, 0x00747B56).
const GENDER_BASE: u8 = 1;
/// The highest the byte less [`GENDER_BASE`] may be for the gender to be kept (`CMP DL, 2; JA`, 0x00747B59).
const GENDER_SPAN: u8 = 2;
/// The gender any other byte becomes (`MOV byte ptr [ECX + 0x50], 1`, 0x00747B64).
const GENDER_DEFAULT: i32 = 1;

/// `CAppearance::SetGender` (0x00747B50): the byte kept where it is 1 to 3, else 1.
pub fn set_gender(gender: i32) -> i32 {
    let byte = gender as u8;
    if byte.wrapping_sub(GENDER_BASE) <= GENDER_SPAN {
        i32::from(byte)
    } else {
        GENDER_DEFAULT
    }
}

impl Object {
    /// `CAppearance::SetGore` (0x00747C40): a creature's gore, within 0 and 1, a NaN stored as 1.0 (its compare is unordered,
    /// 0x0065D6AD). The script's `SetCreatureGoreLevel` and a cut's SetGore action and its reset go through it; anything but a
    /// creature has no appearance to take it.
    pub fn set_gore(&mut self, gore: f32) {
        if self.kind == ObjectType::Creature {
            self.gore = if gore.is_nan() { 1.0 } else { gore.clamp(0.0, 1.0) };
        }
    }

    /// `CCObject::GetUnavailableLevels` (0x00695240): its model's unavailable levels (the holder's slot 0x60,
    /// `CCObject::GetAnimation` 0x0069A000, answering the model, 0x00695250) as `AnimBase::UnavailableLevels` (0x00A5CB10)
    /// answers them, level 1 always set.
    ///
    /// Left: the 0 it answers an object with no model (0x0069525A). Its one caller is `SaveLodState` (0x006952A0), whose one
    /// caller is `Conversation::BindLookAt` (0x007F2460), and that cannot bind a placeable with no model ([`NO_MODEL`]): for
    /// the object its slot 0x24 (`AsPlaceable`) answers it reads through `CCObject::GetModelObject` (0x006958D0), null
    /// without a model, with no test (0x007F26A5..0x007F26AC). Any other kind without a model has no levels that anything
    /// reads, and `SetUnavailableLevels` (0x00695220) stores none for it.
    pub fn get_unavailable_levels(&self) -> u8 {
        self.unavailable_levels | LEVEL_1_UNAVAILABLE
    }

    /// `CCObject::SaveLodState` (0x006952A0), called by `Conversation::BindLookAt` (0x007F24C9): the unavailable levels as
    /// [`Object::get_unavailable_levels`] answers them (CALL 0x00695240 at 0x006952A3), kept at +0x424 (0x006952AB), and
    /// `model_level`, what its slot 0x64 answers (`GetModelLodLevel` 0x00695DE0 at 0x006952B6,
    /// [`World::get_model_lod_level`]), kept at +0x428 (0x006952B8).
    pub fn save_lod_state(&mut self, model_level: i32) {
        self.saved_unavailable_levels = self.get_unavailable_levels();
        self.saved_model_level = model_level;
    }

    /// The object's own part of `CCObject::RestoreLodState` (0x006952C0, whole in [`World::restore_lod_state`]): the kept
    /// levels set back (`SetUnavailableLevels` at 0x006952CA), +0x424 cleared to 0 (0x006952E2) and +0x428 to
    /// [`NO_MODEL_LEVEL`] (0x006952EC). Answers the model level that was kept (+0x428, read at 0x006952D1), which the
    /// function hands to slot 0x144.
    pub fn restore_lod_state(&mut self) -> i32 {
        let model_level = self.saved_model_level;
        self.unavailable_levels = self.saved_unavailable_levels;
        self.saved_unavailable_levels = 0;
        self.saved_model_level = NO_MODEL_LEVEL;
        model_level
    }

    /// `EC::Cutscene::Actor::ForceModelLevel` (0x007CD160) on the model `GetEntity` (0x007CF410) gives, here the bound creature's:
    /// every level but the actor's `lod` made unavailable (`SetUnavailableLevels`, 0x00A5CAE0). Its slot 0x44 call with the
    /// lod (the band's choice, 0x00A5D5D0, given the lod as a band) is the next band pass's choice in Paragon.
    pub fn force_model_level(&mut self, lod: i32) {
        self.unavailable_levels = forced_unavailable_levels(lod);
    }

    /// Its facing, the engine angle in degrees (-180 to 180, 0 along +y, counter-clockwise): the orientation's yaw alone,
    /// `Vector::ToAngle` (0x004EE570) atan2(-x, y), which ignores z and length, as the model's turn takes it (slot +0x80,
    /// 0x00A5CBE0) and `GetFacing` (0x00655090) reads it.
    pub fn facing(&self) -> f32 {
        self.orientation.to_angle()
    }

    /// Faced along the engine angle `facing` (degrees) on the ground: `CCObject::SetFacing(float)` (0x00699EB0) writes
    /// (-sin a, cos a, 0) (`Vector::FromAngle` 0x004EAE30), horizontal and unit, as the movement, the root motion and a
    /// placeable's turn do.
    pub fn set_facing(&mut self, facing: f32) {
        self.orientation = Vec3::from_angle(facing);
    }

    /// Placed as a loader places it (`CCObject::LoadPlacementFromStruct` 0x00697B50, `ReadFields` 0x0069AC75, `LoadFromStruct`
    /// 0x00698F84): the file's quaternion kept (+0x140) and its Y axis the orientation vector (`Quaternion::GetYAxis`
    /// 0x004CBD30 into `SetOrientation`).
    pub fn load_rotation(&mut self, q: crate::math::Quat) {
        self.rotation = q;
        self.orientation = q.y_axis();
    }

    /// The engine angle, in degrees, of a creature a save holds with the quaternion `q`: the loader takes the quaternion
    /// as it is, with no normalizing, and makes its Y axis the orientation vector (`CCObject::LoadFromStruct` 0x00698ED0:
    /// `Quaternion::GetYAxis` at 0x00698F7C into `SetOrientation` at 0x00698F84), and a creature's model is made level and
    /// turned to that vector's `ToAngle` (`CCCreature::OnModelLoaded` 0x006C04C0 at 0x006C0531).
    pub fn loaded_facing(q: crate::math::Quat) -> f32 {
        q.y_axis().to_angle()
    }

    /// The quaternion a save writes for it, field 5 (`CCObject::SaveToStruct` 0x00697EE0, 0x00697F34 to 0x00697FAD): its model's
    /// (`AnimBase::GetOrientation` 0x00A5CD00) where it has one, else `FromYawPitchRoll(ToAngle(+0x130), Elevation(+0x130), 0)`
    /// (0x00697F5E to 0x00697F81), so a trigger's or a waypoint's tilt is kept and its roll lost.
    ///
    /// A model takes only the yaw of +0x130, keeping its own pitch and roll (each `SetOrientation`'s slot +0x80, a creature's
    /// 0x006A0190 reaching `CCObject::OnOrientationChanged` 0x006955C0, `AnimBase::SetFacingFromDirection` 0x00A5CBE0 with its elevation flag
    /// off, the flag being the type byte +0x14 equal to 0x12, a visual effect's, at 0x006955D4; then the WorldOrientationY
    /// attribute, +0xA8's slot 0x54, is given `ToAngle(+0x130)`): a creature's model is made level and given the vector so (`CCCreature::OnModelLoaded` 0x006C04C0 at 0x006C0531,
    /// `BuildModel` 0x006BDC70 at 0x006BDD1F), so it writes the yaw alone and a tilted +0x130 loses its tilt; a placeable's model is made with +0x140
    /// (`OnModelReady` 0x00751FB0 at 0x00752015), so it writes the file's quaternion until it is turned, then that pitch and roll under the
    /// new yaw. The model is not kept here: a placeable whose vector is still its loaded quaternion's Y axis has not been
    /// turned since, which is what the save can see (a turn to the very same vector gives back the same quaternion to a
    /// rounding). Whether the holder answers an object (the `CALL EAX` of slot 0x60 at 0x00697F4A, `CCObject::GetAnimation` 0x0069A000, the pointer the model's load stores) is the model's being made: a placeable whose appearance has no model (an empty ModelName, a body bag) never has one, which the host marks with [`NO_MODEL`] and which is saved as any object without a model; one that has is saved after its area's load, in the explore mode, with its model (the orientation enters at 0x00752015, when `OnModelReady`'s callback says it loaded).
    pub fn saved_rotation(&self) -> crate::math::Quat {
        use crate::math::Quat;
        let v = self.orientation;
        let yaw = v.to_angle();
        match self.kind {
            ObjectType::Creature => Quat::from_yaw_pitch_roll(yaw, 0.0, 0.0),
            ObjectType::Placeable if self.state.contains_key(NO_MODEL) => {
                Quat::from_yaw_pitch_roll(yaw, v.elevation(), 0.0)
            }
            ObjectType::Placeable if self.rotation.y_axis() == v => self.rotation,
            ObjectType::Placeable => {
                let model = self.rotation;
                Quat::from_yaw_pitch_roll(yaw, model.pitch(), model.roll())
            }
            _ => Quat::from_yaw_pitch_roll(yaw, v.elevation(), 0.0),
        }
    }

    /// Its activity as a load gives it: one loaded inactive is out of the scene at once (`SetActive(0)` at load is
    /// `SetVisible(0)` in the loading mode, which does not fade).
    pub fn set_loaded_active(&mut self, active: bool) {
        self.active = active;
        if !active {
            // The list's entry goes with the next frame's fade pass (`tick_scene`), which sees the two differ.
            let listed = self.scene.listed();
            self.scene = crate::world::objects::scene::Scene::gone();
            self.scene.set_listed(listed);
        }
    }

    /// Whether a destroy event destroys it (+0x2BC): as `SetDestroyable` or the host (the
    /// template's IsDestroyable) set it, else TRUE, `CCObject`'s constructor's (0x00699AFD); never
    /// the module, an area, the party, a world map or a pin, which are not `CCObject`s.
    pub fn destroyable(&self) -> bool {
        self.kind.is_object() && self.state.get("destroyable").is_none_or(|&v| v != 0)
    }
}

/// What an engine structure's handle stands for.
#[derive(Clone, Debug)]
pub enum EngineData {
    Event(EventData),
    Location(Location),
    Command(CommandData),
    Effect(EffectData),
}

/// The state key of a placeable that has no model (its appearance's ModelName is empty), set by the host that draws it.
pub const NO_MODEL: &str = "no_model";

/// Every object, by id; the engine structures the scripts hold, by handle; the events waiting.
/// The real minutes a game hour lasts, the only count the world timer is ever given: the constructor's argument to
/// `SetMinutesPerHour` (`PUSH 0x5` at 0x00A35F5D in `EC::WorldTimer::WorldTimer` 0x00A35F30).
pub const MINUTES_PER_HOUR: u8 = 5;

/// The milliseconds a day has per minute of a game hour, 1,440,000 (`IMUL EAX,EAX,0x15f900` at 0x00A35E6A).
const DAY_MS_PER_HOUR_MINUTE: i32 = 0x15F900;

/// The seconds a day has per minute of a game hour, 1,440 (`IMUL EDX,EDX,0x5a0` at 0x00A35E70).
const DAY_SECONDS_PER_HOUR_MINUTE: i32 = 0x5A0;

/// The minutes an hour has when it is given none (`MOV dword ptr [ECX+0x48],0x1` at 0x00A35E5E).
const MINUTES_PER_HOUR_AT_LEAST: i32 = 1;

/// The world timer's hour and day lengths (`WorldTimer` +0x48, +0x4C and +0x50).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HourLength {
    /// The real minutes a game hour lasts (+0x48), never 0.
    pub minutes_per_hour: i32,
    /// A day in milliseconds (+0x4C).
    pub day_ms: i32,
    /// A day in seconds (+0x50).
    pub day_seconds: i32,
}

/// `EC::WorldTimer::SetMinutesPerHour` (0x00A35E50): a game hour of `minutes` real minutes, 0 counting as 1, and the day's
/// length from it: the minutes times 1,440,000 milliseconds and times 1,440 seconds.
pub const fn set_minutes_per_hour(minutes: u8) -> HourLength {
    let minutes_per_hour = if minutes == 0 {
        MINUTES_PER_HOUR_AT_LEAST
    } else {
        minutes as i32
    };
    HourLength {
        minutes_per_hour,
        day_ms: minutes_per_hour * DAY_MS_PER_HOUR_MINUTE,
        day_seconds: minutes_per_hour * DAY_SECONDS_PER_HOUR_MINUTE,
    }
}

/// The world timer's hour as its constructor sets it (`EC::WorldTimer::WorldTimer` 0x00A35F30, CALL 0x00A35F73), the only
/// time it is set.
pub const HOUR_LENGTH: HourLength = set_minutes_per_hour(MINUTES_PER_HOUR);

/// A day of the world timer in milliseconds: 5 x 1,440,000, set only by the constructor (`WorldTimer` +0x4C; DAOLib
/// dev/SAVES.md; the constructor 0x00A35F30, through `SetMinutesPerHour` 0x00A35E50). One game hour is 5 minutes.
pub const DAY_MS: i64 = HOUR_LENGTH.day_ms as i64;

/// A day of the world timer in seconds: the minutes an hour has (5, `SetMinutesPerHour` 0x00A35E50) times 1,440 (`WorldTimer`
/// +0x50, the float the two conversions below divide by).
pub const DAY_SECONDS: f32 = HOUR_LENGTH.day_seconds as f32;

/// The milliseconds of a second the timer's conversions multiply by (the double 1000.0 at 0x00AEBC00).
const SECOND_MS_F: f64 = 1000.0;

/// What `_ftol2_sse` (0x008E34F0, `CVTTSD2SI` at 0x008E3505) answers for a NaN: the integer indefinite, 0x80000000.
const FTOL_INDEFINITE: i32 = i32::MIN;

/// The milliseconds into a day that `seconds` come to (`EC::WorldTimer::SecondsToDayMilliseconds` 0x00A35CF0): none for a
/// negative count (0x00A35CFF); otherwise the count less whole days, taken off one at a time as a float while a day is not
/// above what is left (0x00A35D1A, 0x00A35D3D and the loop to 0x00A35D54), times 1,000 and truncated. A count of exactly one
/// day is reduced to 0 (the tests let an equal count into the loop). A NaN is not negative and takes no day off, so it
/// answers the truncation's indefinite (0x00A35D68). An infinite count, or one so large that a day's subtraction does not
/// change it, never leaves the loop, as in the exe.
pub fn seconds_to_day_milliseconds(seconds: f32) -> i32 {
    if seconds < 0.0 {
        return 0;
    }
    let mut rest = seconds;
    while DAY_SECONDS <= rest {
        rest -= DAY_SECONDS;
    }
    if rest.is_nan() {
        return FTOL_INDEFINITE;
    }
    (f64::from(rest) * SECOND_MS_F) as i32
}

/// The whole days in `seconds` (`EC::WorldTimer::SecondsToDays` 0x00A35D80): days taken off one at a time, the rest kept as a
/// float, while a day is not above what is left (0x00A35D95, 0x00A35DB4 and the loop to 0x00A35DCE), counted. An equal count
/// enters the loop, so exactly one day's seconds is one day, as in [`seconds_to_day_milliseconds`]; a count below a day, a
/// negative one or a NaN is none. An infinite count, or one so large that a day's subtraction does not change it, never
/// leaves the loop, as in the exe.
pub fn seconds_to_days(seconds: f32) -> i32 {
    let mut days = 0;
    let mut rest = seconds;
    while DAY_SECONDS <= rest {
        rest -= DAY_SECONDS;
        days += 1;
    }
    days
}

/// The highest year `DayNumber` counts (`CMP EAX,0x7d00 / JA` at 0x00A35C44).
const DAY_NUMBER_LAST_YEAR: u32 = 0x7D00;
/// The days a year has (`IMUL EAX,EAX,0x150` at 0x00A35C4B).
const DAYS_PER_YEAR: i32 = 0x150;
/// The days a year past the last counts as, 1340 years' (`MOV EAX,0x6dec0` at 0x00A35C53).
const DAYS_OF_A_YEAR_PAST_THE_LAST: i32 = 0x6DEC0;
/// The months a year has, less one (`CMP EDX,0xb / JA` at 0x00A35C5F).
const LAST_MONTH_INDEX: u32 = 0xB;
/// The month index's first scale, x8 (`LEA EDX,[ECX*0x8 + 0x0]` at 0x00A35C67), less the index once (`SUB EDX,ECX` at
/// 0x00A35C6E): 7 a month.
const MONTH_INDEX_SCALE: i32 = 8;
/// The month index's second scale, x4 (`LEA EAX,[EAX + EDX*0x4]` at 0x00A35C70), on the 7 a month.
const MONTH_INDEX_SCALE_AFTER: i32 = 4;
/// The days a month has, 28: the month index x8, less it once, x4 (0x00A35C67-0x00A35C70).
const DAYS_PER_MONTH: i32 = (MONTH_INDEX_SCALE - 1) * MONTH_INDEX_SCALE_AFTER;
/// The days less one a day may count (`CMP EDX,0x1b / JA` at 0x00A35C81).
const LAST_DAY_INDEX: u32 = 0x1B;
/// The days a month outside 1 to 12 counts as, month 6's (`ADD EAX,0x8c` at 0x00A35C75).
const DAYS_OF_A_MONTH_OUT_OF_RANGE: i32 = 0x8C;

/// `EC::WorldTimer::DayNumber` (0x00A35C40): the world timer's day of a calendar date, 12 months of 28 days and 336 a year.
/// A year above 32,000 counts as 1340, a month outside 1 to 12 as 6, and a day outside 1 to 28 adds nothing (the tests are
/// unsigned, so 0 is outside).
pub const fn day_number(year: u32, month: u32, day: u32) -> i32 {
    let mut days = if year > DAY_NUMBER_LAST_YEAR {
        DAYS_OF_A_YEAR_PAST_THE_LAST
    } else {
        year as i32 * DAYS_PER_YEAR
    };
    days += if month.wrapping_sub(1) > LAST_MONTH_INDEX {
        DAYS_OF_A_MONTH_OUT_OF_RANGE
    } else {
        (month as i32 - 1) * DAYS_PER_MONTH
    };
    if day.wrapping_sub(1) <= LAST_DAY_INDEX {
        days += day as i32 - 1;
    }
    days
}

/// The milliseconds of a minute (`IMUL 0xEA60` at 0x00A35C9F and 0x00A35CB6).
const MINUTE_MS: i32 = 60_000;

/// An hour above 23, counted as 23 hours of 60,000 ms each times the minutes an hour has (`IMUL 0x150EA0` at 0x00A35CA7).
const HOUR_OVER_MS: i32 = 0x15_0EA0;

/// A minute above 59, counted as 59 minutes (`ADD 0x360420` at 0x00A35CC0).
const MINUTE_OVER_MS: i32 = 0x36_0420;

/// The milliseconds of a second (`IMUL 0x3E8` at 0x00A35CCE).
const SECOND_MS: i32 = 1000;

/// A second above 59, counted as 56 s (`ADD 0xDAC0` at 0x00A35CE3).
const SECOND_OVER_MS: i32 = 56_000;

/// The last hour counted as given (`CMP EDX, 0x17` / `JA` at 0x00A35C94).
const LAST_HOUR: u32 = 0x17;

/// The last minute counted as given (`CMP ECX, 0x3B` / `JA` at 0x00A35CB1).
const LAST_MINUTE: u32 = 0x3B;

/// The last second counted as given (`CMP ECX, 0x3B` / `JA` at 0x00A35CC9).
const LAST_SECOND: u32 = 0x3B;

/// The milliseconds into a day of a time (`EC::WorldTimer::MillisecondsOfDay` 0x00A35C90): the hour counts the minutes an
/// hour has (5) x 60,000 ms and the minute 60,000 ms, as the exe has them; an hour above 23 counts as 23, a minute above 59 as
/// 59 and a second above 59 as 56 s; `ms` is added as it is. The sum is the exe's 32-bit one, wrapping.
pub const fn milliseconds_of_day(hour: u32, minute: u32, second: u32, ms: i32) -> i32 {
    let mut of_day = if hour <= LAST_HOUR {
        HOUR_LENGTH
            .minutes_per_hour
            .wrapping_mul(hour as i32)
            .wrapping_mul(MINUTE_MS)
    } else {
        HOUR_LENGTH.minutes_per_hour.wrapping_mul(HOUR_OVER_MS)
    };
    of_day = of_day.wrapping_add(if minute <= LAST_MINUTE {
        (minute as i32).wrapping_mul(MINUTE_MS)
    } else {
        MINUTE_OVER_MS
    });
    of_day = of_day.wrapping_add(if second <= LAST_SECOND {
        (second as i32).wrapping_mul(SECOND_MS)
    } else {
        SECOND_OVER_MS
    });
    of_day.wrapping_add(ms)
}

/// A calendar date and time as the world timer's total milliseconds: [`day_number`] days of [`DAY_MS`] and
/// [`milliseconds_of_day`] at the constructor's hour, the time `EC::WorldTimer::SetDateTime` (0x00A35E80) sets.
pub const fn date_time_ms(year: u32, month: u32, day: u32, hour: u32, minute: u32, second: u32, ms: i32) -> i64 {
    day_number(year, month, day) as i64 * DAY_MS + milliseconds_of_day(hour, minute, second, ms) as i64
}

/// The date the constructor (`EC::WorldTimer::WorldTimer` 0x00A35F30) passes `SetDateTime`: year 1340 (`PUSH 0x53c` at
/// 0x00A35F96), month 6 (`PUSH 0x6` at 0x00A35F91), day 1 (`PUSH 0x1` at 0x00A35F88).
const NEW_GAME_DATE: (u32, u32, u32) = (0x53C, 6, 1);
/// The time of day the constructor (`EC::WorldTimer::WorldTimer` 0x00A35F30) passes `SetDateTime`: 23:59:56 (`PUSH 0x17` at
/// 0x00A35F86, `PUSH 0x3b` at 0x00A35F84, `PUSH 0x38` at 0x00A35F82) and 0 ms (`PUSH 0x0` at 0x00A35F80).
const NEW_GAME_TIME: (u32, u32, u32, i32) = (0x17, 0x3B, 0x38, 0);

/// The timer a new game starts at: the constructor's date, which `WorldTime` reads as day 450,381 and 3,296,000 ms.
const NEW_GAME_TIMER_MS: f64 = date_time_ms(
    NEW_GAME_DATE.0,
    NEW_GAME_DATE.1,
    NEW_GAME_DATE.2,
    NEW_GAME_TIME.0,
    NEW_GAME_TIME.1,
    NEW_GAME_TIME.2,
    NEW_GAME_TIME.3,
) as f64;

/// The microseconds in a millisecond by which `SetWorldTime` (0x00A35A80) divides the timer's running total (`__alldiv` by
/// 1,000) before setting the offsets.
const TIMER_US_PER_MS: i64 = 1000;

/// The double at 0x00AEBC00 (1,000) that `WorldTimer::Advance` (0x00A35A10) multiplies the timer's total seconds by twice
/// (`FMUL` 0x00A35A3E, `FMULP` 0x00A35A40), seconds to milliseconds to microseconds.
const TIMER_THOUSAND: f64 = 1000.0;

/// `EC::WorldTimer::Advance` (0x00A35A10): the running total (+0x28) set from the timer's total seconds (`GetTotalSeconds`
/// 0x004CB250, the +0x18 that `Update` 0x00A358F0 has just added the frame to), in whole microseconds, truncated
/// (`__ftol2` 0x008E3526): the seconds times 1,000 and that times 1,000 again, the two products in the exe's order, each
/// rounded as a double is. The total seconds are `seconds`: the host's clock, which steps the frame as `Update` does
/// (capped and scaled, paragon's `frame::world_clock`) and stands while the timer is frozen ([`World::tick`]).
///
/// Left: the total before the advance kept at +0x30 (0x00A35A27), which only the timer's own frame delta reads, the host's
/// here; and the fixed step of 1,000,000 / +0x24 microseconds when the byte +0x20 is set (0x00A35A50), which the
/// constructor clears (0x00A35F6F) and nothing sets.
pub fn world_timer_advance(seconds: f64) -> i64 {
    (seconds * TIMER_THOUSAND * TIMER_THOUSAND) as i64
}

/// The milliseconds from `then` to `now` as `EC::WorldTimer::SubtractTimes` (0x00A35ED0) answers them to
/// `ObjectTimer::Update` (0x006FA1D0), as world-timer (day, ms of day) pairs. None where `now` is earlier
/// (`CompareTimes` 0x00A35BE0 answering -1: SubtractTimes returns -2 and writes nothing). Otherwise the day and the
/// milliseconds, a negative difference of milliseconds borrowing a day (the unsigned test against the day's length +0x2C).
/// The caller keeps only the milliseconds (`ObjectTimer` +8): whole days apart drop out.
pub fn subtract_times(now: (i32, i32), then: (i32, i32)) -> Option<(i32, i32)> {
    if now < then {
        return None;
    }
    let (mut days, mut ms) = (now.0 - then.0, now.1.wrapping_sub(then.1));
    if ms < 0 {
        days -= 1;
        ms += DAY_MS as i32;
    }
    Some((days, ms))
}

/// What one turn of the drain took from the queue's front ([`World::next_due_event`]; `AIMaster::ProcessEvent` 0x0064A8C0
/// hands each event to its target's handler, slot +0xC8).
#[derive(Debug)]
pub enum Due {
    /// An engine event its handler has taken already, with no script: a destroy (0xB, `CCObject::EventHandler`
    /// 0x00698A50), a creature's event 0x18.
    Handled,
    /// An area of effect's destroy (0xB), not yet delivered: `CCAreaOfEffectObject::EventHandler` (0x007E4A50), which may
    /// run the EXIT of each creature inside, so the caller delivers it with its script runner
    /// (`Functions::area_of_effect_destroy_event`).
    AreaOfEffectDestroy(u32),
    /// An event for the object's script, with the object it is delivered to.
    Script(u32, Box<Queued>),
}

/// An object's update timer (`ObjectTimer`, 12 bytes: the world-timer day and milliseconds of its last update, and the
/// milliseconds since the one before). `ObjectTimer::Update` (0x006FA1D0): the first update, the stamp unset (both words 0),
/// only stamps the world time and gives 0; every later one gives [`subtract_times`]' milliseconds from the stamp, 0 where the
/// world time is now earlier than it (SubtractTimes' -2 leaves the result 0), and stamps the time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ObjectTimer {
    stamp: Option<(i32, i32)>,
}

impl ObjectTimer {
    /// `ObjectTimer::Update` (0x006FA1D0) at the world time `now` (`WorldTimer::WorldTime` 0x00A35AF0): the milliseconds since
    /// the last update.
    pub fn update(&mut self, now: (i32, i32)) -> u32 {
        let Some(then) = self.stamp.replace(now) else { return 0 };
        subtract_times(now, then).map_or(0, |(_, ms)| ms as u32)
    }
}

/// The world timer as the client app makes it at its start (`EC::WorldTimer::WorldTimer` 0x00A35F30), given the machine's
/// `Clock::Microseconds` (`EngineServices::GetMicroseconds` 0x004BFF40, `QueryPerformanceCounter` scaled to microseconds, the time since Windows started)
/// at that moment:
/// - `ITimer`'s constructor keeps that clock reading (`ITimer` +4), and the timer's running total starts at it (+0x28
///   and +0x30, copied in the constructor);
/// - `SetDateTime` (CALL 0x00A35FA3) then sets the offsets as the new-game date less that total, in whole milliseconds
///   (`SetWorldTime` 0x00A35A80, the total over 1,000);
/// - the first `Advance` (0x00A35A10) puts the total at the seconds the timer has run since.
///
/// So the main menu's world time is the date less the machine's time since it started, plus the seconds run since. On a
/// machine up about a hundred hours that is 50 days (of two hours) before the date: vanilla showed day 450331 at the menu
/// (#428). A load from the menu then sets the save's time (`WorldTimer::Load` 0x00A36010), and an object timer last
/// stamped at the menu gives the whole gap on its next update.
pub fn world_timer(world: &mut World, clock_us: i64) {
    let ((year, month, day), (hour, minute, second, ms)) = (NEW_GAME_DATE, NEW_GAME_TIME);
    world.set_date_time(year, month, day, hour, minute, second, ms);
    world.timer_offset_ms -= (clock_us / TIMER_US_PER_MS) as f64;
}

#[cfg(test)]
mod date_tests {
    use super::*;

    /// Fixture: Ladder Slot_8's saved world time (SavegameWorldTimerDay 450379, SavegameWorldTimerTime 2047577).
    const SAVED: (i32, i32) = (450_379, 2_047_577);

    /// `WorldTimer::WorldTimer` (0x00A35F30) at the app's start: the menu's world time is the new-game date less the machine's
    /// clock at that moment. Vanilla's menu, read live (#428): offsets day 450331 and 4,850,477 ms with the total near 0, the
    /// date (450381, 3,296,000) less a clock of 358,445,523 ms, a machine up about 99.6 hours. A load from that menu sets the
    /// save's time, and the client timer stamped at the menu gives the gap the trace measured.
    #[test]
    fn world_timer_0x00a35f30_starts_the_menu_at_the_date_less_the_machines_clock() {
        /// Fixture: the machine's `Clock::Microseconds` when vanilla's timer was made, in microseconds.
        const CLOCK_US: i64 = 358_445_523_000;
        /// Fixture: the world time vanilla's menu read with the total near 0.
        const MENU_START: (i32, i32) = (450_331, 4_850_477);
        let mut world = World::default();
        world_timer(&mut world, CLOCK_US);
        assert_eq!(world.world_timer(), MENU_START);
        let mut client = ObjectTimer::default();
        client.update(world.world_timer());
        world.set_clocks(SAVED.0, SAVED.1, 0.0);
        let gap = client.update(world.world_timer());
        let expected = subtract_times(SAVED, MENU_START).map(|(_, ms)| ms as u32);
        assert_eq!(
            Some(gap),
            expected,
            "the menu load's gap is the save's time less the menu's, in milliseconds"
        );
    }

    /// `ObjectTimer::Update` (0x006FA1D0) across a load, as vanilla measured on Ladder Slot_8 (#428, Eluvian's call_trace):
    /// `ClientAIMaster`'s timer, last stamped at the main menu's clock before the save's time was set, gives the whole gap on its
    /// next update (4,480,647 ms there: the corpses decay at once). A timer last stamped later than the save's time (a load in
    /// the session that ran on from it) gives 0.
    #[test]
    fn object_timer_update_0x006fa1d0_gives_the_gap_across_a_load_or_0_when_the_save_is_earlier() {
        /// Fixture: the main menu's clock where the menu-load trace's timer was last stamped (its gap 4,480,647 ms).
        const MENU: (i32, i32) = (450_331, 4_766_930);
        /// Fixture: a session's clock run on past the save's time.
        const LATER: (i32, i32) = (450_379, 2_120_000);
        /// Fixture: the menu load's measured gap, ms.
        const MENU_GAP: u32 = 4_480_647;
        let mut menu = ObjectTimer::default();
        assert_eq!(menu.update(MENU), 0, "the first update only stamps");
        assert_eq!(menu.update(SAVED), MENU_GAP);
        let mut session = ObjectTimer::default();
        session.update(LATER);
        assert_eq!(session.update(SAVED), 0, "SubtractTimes answers -2 and the gap stays 0");
    }

    /// `ClientAIMaster::Update` (0x0064A2D0) hands every listed object's slot 0x160 its own timer's milliseconds since its last
    /// update (`ObjectTimer::Update` 0x006FA1D0, CALL at 0x0064A2D9) times 0.001 (FMUL at 0x0064A2F1): one value for the frame,
    /// none on the first update.
    #[test]
    fn client_update_0x0064a2d0_gives_its_timers_milliseconds_as_seconds() {
        let mut client = ObjectTimer::default();
        assert_eq!(crate::ai::ai_slice::secs_of_ms(client.update((10, 1_000)) as f32), 0.0);
        assert_eq!(crate::ai::ai_slice::secs_of_ms(client.update((10, 1_250)) as f32), 0.25);
        assert_eq!(crate::ai::ai_slice::secs_of_ms(client.update((10, 3_250)) as f32), 2.0);
    }

    /// `ObjectTimer::Update` (0x006FA1D0): a timer not yet set is only stamped (0x006FA211, +8 unwritten) and gives 0; the
    /// next update counts from that stamp.
    #[test]
    fn object_timer_update_0x006fa1d0_first_update_only_stamps() {
        let mut timer = ObjectTimer::default();
        assert_eq!(timer.update((10, 1_000)), 0);
        assert_eq!(timer.update((10, 1_300)), 300);
    }

    /// `ObjectTimer::Update` (0x006FA1D0): a set timer gives the milliseconds since its stamp (`SubtractTimes` at 0x006FA240,
    /// +8 at 0x006FA252) and is stamped again with now (0x006FA255..0x006FA258).
    #[test]
    fn object_timer_update_0x006fa1d0_gives_the_time_since_its_stamp_and_restamps() {
        let mut timer = ObjectTimer::default();
        timer.update((10, 1_000));
        assert_eq!(timer.update((10, 1_250)), 250);
        assert_eq!(timer.update((10, 1_250)), 0);
        assert_eq!(timer.update((10, 2_000)), 750);
    }

    /// `ObjectTimer::Update` (0x006FA1D0) keeps only `SubtractTimes`' milliseconds (outMs, 0x006FA252): whole days apart drop
    /// out, and a time past midnight borrows a day and gives all its milliseconds.
    #[test]
    fn object_timer_update_0x006fa1d0_drops_whole_days() {
        let mut timer = ObjectTimer::default();
        timer.update((10, 1_000));
        assert_eq!(timer.update((12, 1_500)), 500);
        assert_eq!(timer.update((13, 1_500)), 0);
        timer.update((13, DAY_MS as i32 - 100));
        assert_eq!(timer.update((14, 50)), 150);
    }

    /// `ObjectTimer::Update` (0x006FA1D0): a world time earlier than the stamp makes `SubtractTimes` answer -2 and write
    /// nothing, so +8 is the zeroed local (0x006FA1EF): 0. The timer is stamped with the earlier time all the same.
    #[test]
    fn object_timer_update_0x006fa1d0_gives_0_for_an_earlier_time_and_restamps() {
        let mut timer = ObjectTimer::default();
        timer.update((10, 5_000));
        assert_eq!(timer.update((10, 4_000)), 0);
        assert_eq!(timer.update((10, 4_100)), 100);
        timer.update((11, 0));
        assert_eq!(timer.update((10, 9_000)), 0, "an earlier day");
    }

    /// `SubtractTimes` (0x00A35ED0): a negative difference of milliseconds borrows a day; a later day with fewer milliseconds
    /// is still later; an earlier time answers none.
    #[test]
    fn subtract_times_0x00a35ed0_borrows_a_day() {
        /// Fixture: a stamp the day before the save, later in its day.
        const DAY_BEFORE: (i32, i32) = (450_378, 5_000_000);
        /// Fixture: the days between the save and [`TWO_DAYS_ON`].
        const DAYS_ON: i32 = 2;
        /// Fixture: a stamp two days after the save at the same time of day.
        const TWO_DAYS_ON: (i32, i32) = (450_381, 2_047_577);
        /// Fixture: a stamp the day before the save, earlier than it.
        const EARLIER: (i32, i32) = (450_378, 9);
        assert_eq!(
            subtract_times(SAVED, DAY_BEFORE),
            Some((0, SAVED.1 + DAY_MS as i32 - DAY_BEFORE.1))
        );
        assert_eq!(subtract_times(TWO_DAYS_ON, SAVED), Some((DAYS_ON, 0)));
        assert_eq!(subtract_times(EARLIER, SAVED), None);
    }

    /// The new game's date is the day and time the save format reads it as (DAOLib dev/SAVES.md).
    #[test]
    fn the_new_game_date_is_the_timers_start() {
        assert_eq!(date_time_ms(1340, 6, 1, 23, 59, 56, 0), 450_381 * DAY_MS + 3_296_000);
    }
}

/// The client app's two conversation globals (`CClientExoApp` +0x210 and +0x214). Outside any conversation they hold
/// whatever the last action or condition left (DAOLib dev/script_commands/dialog.md, DialogIsAmbient).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ConversationGlobals {
    /// +0x210: the action's or condition's ScriptParameter (GetConversationEntryParameter).
    pub parameter: i32,
    /// +0x214: an action's conversation's ambient flag (+0x35), a condition's line's ConversationLineAmbient (12207)
    /// (DialogIsAmbient).
    pub ambient: bool,
}

/// A creature a death effect took, whose death is not finished yet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dying {
    pub creature: u32,
    /// The death effect's creator, the killer EVENT_TYPE_DEATH carries.
    pub killer: u32,
    /// When the death is finished (the world's time): the end of its ExecuteEffect's step (sub-action 51, 0x007AAC10, whose
    /// first tick sets the timer and whose later ticks raise DEATH once it is out). None while that command is gone, ended
    /// before DEATH by a clear of static commands (`ClearCurrentCommand` 0x0073C730) or a deactivation: no DEATH comes until
    /// the creature's update queues the command again (0x006BE6FF) and its first tick starts the step afresh.
    pub due: Option<f64>,
}

/// The engine's event id 24 (`SavegameEventID`; `CMP EAX, 0x18` at 0x006A2630 in `CCCreature::EventHandler`, 0x006A25C0):
/// the creature handler's own, which places a creature.
pub const LOCATION_EVENT: i32 = 0x18;

/// The event types a save's queue keeps as plain records (`CAIEvent::ReadFromSave` 0x0079C0C0, its cases 6, 7, 0xB, 0xC, 0xD,
/// 0x10 and 0x1B at the switch 0x0079C0F0, read by `ReadBaseFromSave` 0x0079BF60): any other plain record is deleted on load.
pub const SAVED_PLAIN_EVENTS: [i32; 7] = [6, 7, 0xB, 0xC, 0xD, 0x10, 0x1B];

/// The event types a save's queue keeps with their data (`CAIEvent::ReadFromSave` 0x0079C0C0, its cases 10 and 0x18 at the
/// switch 0x0079C0F0, read by `ReadFromSaveWithData` 0x0079C000): any other record with data is deleted on load. The same
/// two are the ones written with their data (`CAIEvent::WriteToSave` 0x0079BF10, its switch to `WriteToSaveWithData`
/// 0x0079BED0).
pub const SAVED_DATA_EVENTS: [i32; 2] = [SCRIPT_EVENT, LOCATION_EVENT];

/// The engine's script event id: `SignalEvent` (0x00657E40) and `DelayEvent` queue a script's event as type 10 (passed to
/// `AddEventDeltaTime`), the type `CCObject::EventHandler` (0x00698A50) runs a script for (its compare with 0xA), and
/// `CAIEvent::GetSaveStructType` (0x0079BDF0, its one case) gives it alone the script template.
pub const SCRIPT_EVENT: i32 = 10;

/// The engine's event id for a script the event itself names: `SetIndividualImpactAOEEvent` (0x0065C580) queues its event
/// as type 0x1D (`PUSH 0x1d` at 0x0065C71C), which `CCObject::EventHandler` (0x00698A50, `CMP EAX, 0x1d` at 0x00698B2D)
/// keeps as the object's current event and runs the script of its string 0 for
/// ([`crate::vm::events::event_handler_runs_named_script`]). A save writes it as any plain event, without its data
/// (`CAIEvent::WriteToSave` 0x0079BF10), and a load deletes it ([`SAVED_PLAIN_EVENTS`]).
pub const NAMED_SCRIPT_EVENT: i32 = 0x1D;

/// One queued event as `AIMaster::WriteEventQueue` (0x0064A9D0) writes it, by `CAIEvent::WriteToSave` (0x0079BF10).
#[derive(Clone, Copy, Debug)]
pub struct WrittenEvent<'a> {
    /// Its template (`CAIEvent::GetSaveStructType` 0x0079BDF0): the script one (ESCR) for id 10 alone, the base one (EBAS)
    /// for every other.
    pub script_template: bool,
    /// Its due day and milliseconds of the world timer (the node's +4 and +8, `WriteBaseToSave` 0x0079BE40), as they are,
    /// one already due included.
    pub day: i32,
    pub time: i32,
    /// Its caller (+0xC) and the object it is delivered to (+0x10).
    pub caller: u32,
    pub target: u32,
    /// The engine's id (+0x14): 10 for a script's event, else the plain event's own.
    pub id: i32,
    /// The event with its data, for the ids written with it (`WriteToSaveWithData` 0x0079BED0: 10 and 24); none for the
    /// rest, which write the five base fields alone.
    pub data: Option<&'a Queued>,
}

/// One record of a save's AI event list (the list field 0x40F6 that `AIMaster::Load` 0x0064AAD0 reads), as
/// `CAIEvent::ReadFromSave` (0x0079C0C0) reads it: the five base fields (`ReadBaseFromSave` 0x0079BF60, fields 0x40F7 to
/// 0x40FB) and, where the record has one, its script event (field 0x410A, `ReadFromSaveWithData` 0x0079C000).
#[derive(Clone, Debug)]
pub struct ReadEvent {
    /// Its due day and milliseconds of the world timer, as written (0x40F7, 0x40F8).
    pub day: i32,
    pub time: i32,
    /// Its caller (0x40F9) and the object it is delivered to (0x40FA).
    pub caller: u32,
    pub target: u32,
    /// The engine's id (0x40FB), which alone decides how the record is read.
    pub id: i32,
    /// The script event's struct (0x410A), where the record has one.
    pub data: Option<ReadScriptEvent>,
}

/// A record's script event (`CScriptEvent::ReadFromSave` 0x0069CDC0): the event with its data, and its script where it
/// names one.
#[derive(Clone, Debug)]
pub struct ReadScriptEvent {
    pub event: crate::scripting::events::EventData,
    pub script: Option<String>,
}

/// The units of a tag the module's tag index holds (`CCModule::GetObjectsInAreaByTag` 0x00601860: `ECString::Left(tag, 0x40)` at
/// 0x00601893; `ForScript_GetObjectByTag` 0x005FF450 cuts the same).
pub const TAG_INDEX_UNITS: usize = 64;

#[derive(Debug)]
pub struct World {
    /// Kept in id order, so a pass over every object needs no sort ([`World::ids`], and a pass reads the map itself).
    pub(crate) objects: std::collections::BTreeMap<u32, Object>,
    /// The world database's id pools (`WorldDatabase`, DAOLib dev/SAVES.md): every object's id comes from them.
    ids: area_index::WorldIds,
    module: u32,
    /// The game's time in seconds, which the host moves on.
    pub now: f64,
    /// The world timer (`EC::WorldTimer`, DAOLib dev/SAVES.md "the world timer"): its total in milliseconds when `now`
    /// was 0, so that (day, ms) = the total divided by a day of [`DAY_MS`]. A load sets it (`SetTime`, 0xA35A80: the
    /// offsets, the running total, which is the host's `now`, left alone). A new game's is the constructor's date.
    pub timer_offset_ms: f64,
    /// The world timer's frozen reading, (day, milliseconds), while it is frozen (`WorldTimer::Freeze` 0x00A35DE0 saves
    /// `WorldTime` at +0x38/+0x3C and sets the flag; `SetWorldTime` 0x00A35A80 keeps it up to date while frozen).
    timer_frozen: Option<(i32, i32)>,
    /// What `now` was when the play time read 0: a load puts the play time to the seconds played the save kept.
    pub play_zero: f64,
    /// The player's area-map settings: `CCPlayer` +0x64 MapZoom (a float) and +0x74 LegendVisible (a bool), which the map's
    /// movie reads and sets (`Player.MapZoom`, `Player.LegendVisible`, Map.as) and a save keeps with the player (16295,
    /// 16296). A new party sets them to 1.0 and false (`CreateParty` 0x0069D200).
    pub map_zoom: f32,
    pub legend_visible: bool,
    /// What `now` was at the last perception update, for the stealth countdowns' milliseconds (perception.rs).
    pub perceive_clock: f64,
    /// The areas' creature trees as the frame's rebuild left them (perception.rs's `rebuild_creature_trees`), which the
    /// area's sphere query walks.
    pub(crate) creature_trees: crate::game::combat::perception::CreatureTrees,
    /// Each area's creatures as the same rebuild found them (`SceneCreatures`): a walker's sweep meets its area's.
    pub(crate) scene_creatures: crate::game::combat::perception::SceneCreatures,
    /// The frame's number, moved on by `tick`: the objects' steps (`CCObject::StepCommands` 0x0073D320, once an update)
    /// are told apart by it, so a command whose sub-actions are done ends at a later step than the one that finished
    /// them (`World::complete`, `Object::finished`).
    pub step: u64,
    /// The scripts' random streams (`Random`, `RandomFloat`; random.rs): process-wide in the exe, so the host hands them
    /// from each world to the next, seeded once at launch ([`Randoms::from_entropy`]).
    pub random: Randoms,
    /// The events waiting: the order queued, the object each is delivered to, the event, whether it is a delayed one
    /// (`World::queue_to`), and its caller (`CAIEvent` +0xC, the third argument of `AIMaster::AddEventDeltaTime` 0x0064ACE0:
    /// the object that queued it, which is not always the event's creator, and which a save writes as field 0x40F9).
    queue: Vec<(u32, Queued, bool, u32)>,
    /// The world held: a script's cutscene (game mode 5) is playing. Its enter (0x00692980) calls 0x005D5540(1) at
    /// 0x00692B17, which pauses the world timer (app+0xD4) and sets app+0x100, then unpauses the animation manager and
    /// the renderer again (0x00692B29, 0x00692B5B); its leave (0x00692450) calls 0x005D5540(0) at 0x006925F5,
    /// unconditionally, after the end script (DAOLib dev/CUTSCENES.md, "What 0x005D5540 does and what a cut holds" and
    /// "The leave"; FRAME_EFFECTS.md). While held: `now` and the world timer stand ([`Self::tick`]), the delayed events
    /// wait ([`Self::next_due_to`]) and no creature is updated ([`Self::update_held`]). A conversation (mode 4), a line's
    /// cut included, holds nothing (DAOLib dev/CUTSCENES.md, a line's cut in dialogue mode).
    held: bool,
    /// The game paused (`CClientExoApp::SetPaused` 0x005D6740, which calls SetWorldClocksStopped 0x005D5540 as the cut's
    /// enter does): no creature is updated, so no command begins ([`Self::update_held`]). The host sets it from its clock
    /// ([`Self::set_paused`]), and the frame drains no event (`events::frame_drains`).
    paused: bool,
    /// How far `now` is behind the host's clock: the seconds the world has been held so far ([`Self::tick`]).
    held_for: f64,
    // Handles are never freed yet: a script's stack, a saved action or a local may hold one, and
    // what holds them is not tracked. Bounded by what the scripts make; to be collected later.
    engines: HashMap<u64, EngineData>,
    next_engine: u64,
    /// The next command sequence number to give (`CommandPool::New` 0x007468C0; the handler's word +0x48).
    next_command: u16,
    hero: u32,
    party: u32,
    /// The cutscene a script loaded (LoadCutscene), for the host to play and end.
    pub cutscene: Option<String>,
    /// Its replacements: an actor's name and the object that plays it, in LoadCutscene's order
    /// (`cutscene::player::bind_object_id_to_actor_by_tag`).
    pub cutscene_replacements: Vec<(String, u32)>,
    /// A conversation request for the host to start: asked while the mode took it, or taken from the stack (the mode is
    /// still the one left until the host has accepted it, `Self::enter_conversation`, or refused it, `Self::refuse_conversation`).
    pub conversation: Option<crate::gui::ConversationRequest>,
    /// Cutscenes the scripts asked to load (LoadCutscene), for the host to read (`Self::ask_cutscene`).
    pub cutscenes_asked: Vec<(String, Vec<(String, u32)>)>,
    /// `conversation` came off the stack: accepting it switches the mode as the take does, refusing it goes on to the next.
    conversation_taken: bool,
    /// Conversations the scripts asked for (BeginConversation): initiator, target (whose
    /// conversation it is), and the conversation named ("" for the target's own). The host takes
    /// them.
    pub conversations: Vec<(u32, u32, String)>,
    /// The conversation lines spoken whose Visibility is 2, offered once in a game, by their text's
    /// string reference: the engine keeps them on the player (PlayLine's 0x007F1700 adds a line's
    /// text id to a list at +0x2F0 of the player object, IsLineAvailable's 0x007F0C80 refuses one
    /// in it). The host's conversations keep and read them (paragon's dialogue.rs). A vector as the engine's, each id once
    /// (`MarkLineSeenInGame` 0x007F1700 pushes one its `VectorIndexOf` does not find) and in the order spoken, which is
    /// the order a save writes them in (`CCParty::WriteToSave` 0x006343A0, the loop at 0x00634700).
    pub lines_spoken: Vec<u32>,
    /// The client app's conversation globals, which every conversation action and condition sets before its script and
    /// does not restore (the action 0x007EEDC0 at 0x007EEDF1 and 0x007EEE00; the condition 0x007F0420; DAOLib dev/PLOTS.md):
    /// what GetConversationEntryParameter (443, 0x0065DBD0) and DialogIsAmbient (344, 0x0065DC00) read.
    pub conversation_globals: ConversationGlobals,
    /// The hostiles dialogue mode deactivated (GameModeDialog +0x1B8), to be activated as it is left.
    dialog_deactivated: Vec<u32>,
    /// `ClientAIMaster`'s id list (app+0xC4): the objects set visible and not yet faded out, in the order each was put on it.
    visible_order: Vec<u32>,
    /// The objects a script placed or turned (SetPosition, SetLocation, SetFacing,
    /// SetOrientation, SetFacingPosition, SetFacingObject) since the host last took them, so it
    /// moves what shows them to the script's place and facing instead of reading its own back.
    pub placed: Vec<u32>,
    /// The objects a cut's suspension or release turned the shown-in-room flag on for ([`crate::world::creature::suspend_for_cutscene`]), since the
    /// host last took them: it wakes their update throttles (`CCCreature::SetShownInRoom` 0x006A0EA0 stores the wake-up value).
    pub shown_on: Vec<u32>,
    /// The creatures whose visible byte changed ([`crate::world::objects::scene::set_visible`], `CCCreature::SetVisible` 0x006AA890), in order,
    /// with what it changed to, since the host last took them: it stores their update throttles' wake-up value for a show and 0
    /// for a hide (+0xD00, [`crate::game::creature_throttle::UpdateThrottle`]).
    pub visible_changed: Vec<(u32, bool)>,
    /// The creatures whose location was set ([`crate::scripting::functions::Functions::set_location`]: `CCCreature::SetLocation` 0x006B6BC0, which the
    /// script's SetLocation, CreateObject and JumpToLocation go through) since the host last took them: it places their
    /// selection ring again (0x006B6DE3).
    pub located: Vec<u32>,
    /// Where each creature's map icon is drawn (`CCCreature` +0xD10), which `UpdateMapIconPosition` (0x006A9480,
    /// [`crate::interface::panels::map::update_map_icon_position`]) moves toward its real place each time the map's batch is
    /// built, and `CCCreature::SetLocation` (0x006B6BC0, the `MOVAPS` at 0x006B6E43) sets to its place, so a creature
    /// placed is drawn there at once. None is a creature the map has not drawn yet.
    pub map_icons: HashMap<u32, Option<(f32, f32)>>,
    /// Objects listening to another's events: (target, listener, event type).
    listeners: Vec<(u32, u32, i32)>,
    /// The plot flags set, by plot and flag.
    /// Each plot's stored flags (0 to 127, flag n bit n % 32 of word n / 32), by its GUID (or the
    /// name it was asked by, for a plot the host doesn't know), lowercase; the file's until set.
    plots: PlotContainer,
    /// How deep plot scripts are asking one another (plots.rs).
    pub(crate) plot_depth: u32,
    /// Groups set hostile to one another, either way round.
    hostile: HashMap<(i32, i32), bool>,
    /// The variables an object was made with, by id (the module's, from its campaign file; an area's, from its `.are`),
    /// before any script ran: a save leaves out the one still at its declared value (an original's keeps none of the
    /// declared ones that are untouched).
    pub declared_vars: HashMap<u32, Locals>,
    /// What the interface, the options and the game's meta functions keep (gui.rs): the
    /// game mode, the world map, map pins, level-up flags, achievements, ...
    pub interface: crate::gui::Interface,
    /// The creatures' melee rings and who holds their places (melee_ring.rs).
    pub melee: crate::game::combat::melee_ring::Rings,
    /// The area's script triggers and their outlines in x and y, as the host read them from its layout (the area's +0x1C0
    /// triggers, `CCTrigger::SetLocation` 0x0079B6B0; the containment 0x00799130): what a creature's regions are sought
    /// among (aoe.rs `regions_at`), each frame and inside `SetActive` (`RefreshTriggerMembership` 0x006B2F70).
    pub triggers: Vec<(u32, Vec<Vec2>)>,
    /// Each creature's path blocker (CCCreature::PathBlocker, 0x006A7E10): the placeable over the cell its last
    /// path search barred (answer 6), set by the host when RequestPath answers 6; COMMAND_COMPLETE with status -9
    /// (`PATH_ACTION_REQUIRED`) carries it as object 2 (0x00743DD0, DAOLib dev/COMBAT.md).
    pub path_blockers: HashMap<u32, u32>,
    /// The objects destroyed since the host last took them, so it removes what shows them.
    pub destroyed: Vec<u32>,
    /// The area transition a script asked for (`DoAreaTransition`): the area's tag and the
    /// waypoint's, for the host to carry out.
    pub area_transition: Option<(String, String)>,
    /// The object that asked for it (`ArrivalPoint+0x7C`, copied from the command's caller at 0x0065F6A7 before
    /// `ForScript_DoAreaTransition`): set with `area_transition` by `DoAreaTransition`, `OBJECT_INVALID` for one asked another
    /// way (the world map, a chargen choice).
    pub area_transition_caller: u32,
    /// The animations the scripts asked a creature to play over what it does (`PlayAdditiveAnimation`):
    /// the object, the anim_base row and bForce, for the host to play and clear.
    pub additive_animations: Vec<(u32, i32, bool)>,
    /// The effects put on or taken off an object since the host last looked (object, effect id, whether applied): the host shows the
    /// pose of the object's top-priority effect (sub-action 51, `0x007AAC10`) over `effects`, which stays the one list. Filled by
    /// `hold_effect` and `remove_effect`.
    pub effect_poses: Vec<(u32, i32, bool)>,
    /// The creatures whose death hook ran (`SEffectsHolder_OnDeath` 0x006B3620, [`crate::game::effects::death::on_death`]): a death
    /// with no SimulateDeath held, or a SimulateDeath (0x415) applied with no death effect on top and no simulated death held.
    /// Its look-at neutral and movement stopped are the host's.
    pub death_notices: Vec<u32>,
    /// The holders whose effects the exe applies again (`SEffectsHolder::ApplyAllEffects` 0x007A17D0 with its argument 0, holder
    /// slot 0x14) or removes with their handlers run and kept (`SEffectsHolder::RemoveAllEffects` 0x007A1710, slot 0x18), in the
    /// order asked: an object shown (`CCObject::SetVisible` 0x0069A950, [`crate::world::objects::scene::set_visible`]), one activated or whose
    /// conversation was left (`CCObject::ResumeEffects` 0x006978F0, [`crate::game::effects::resume_effects`]), a creature's equipped items' on its show, hide and
    /// removal from an area (`CCCreature::SetEquippedItemsEffectsActive` 0x006A00D0) and a cutscene actor's hide and show
    /// (`CCCreature::SetEffectsActive` 0x006A0F10), and a placeable's shimmer at a conversation's or a cutscene's enter
    /// (`ClearType2EffectVisualsInArea` 0x007F2FF0). Drained by [`crate::game::effects::apply_requested_effects`], which needs the install's
    /// tables (an effect's sync rules, its clip's length) that the world does not hold.
    pub effects_requests: Vec<(u32, HolderEffects)>,
    /// The rows `CCObject::ReplayEffectAnimation` (0x006964D0) plays on an object at once, the top effect's animation (or its
    /// transition to a looping one): the host plays each (`vfunction45(row, 1.0, -1.0)`, then `SetNextAnimation`). Filled by
    /// [`crate::game::effects::apply_requested_effects`] for a [`HolderEffects::Resume`].
    pub effect_animation_replays: Vec<(u32, i32)>,
    /// The creatures whose DEATH was raised and whose decay behaviour is not 2: their physics controller is destroyed
    /// (`CCCreature::DestroyPhysicsController`, in sub-action 51 after the event, 0x007AAC10), which the host takes as the
    /// removal of their collision body.
    pub physics_released: Vec<u32>,
    /// The plot actions control (objects.rs).
    pub plot_actions: crate::world::objects::plot_actions::PlotActions,
    /// The journal as a save keeps it (issue #20): no script command writes it yet, so it is what a load gave.
    pub journal: Journal,
    /// The Chanter's board ShowChantersGUI built, for the screen (chanters.rs); none until then and after it is cleared.
    pub chanter_board: Option<crate::game::chanters::ChanterBoard>,
    /// The recipes the party knows (its `Inventory`+0x38, saved as SavegameCraftingRecipeList 16227), in the order learnt
    /// (crafting.rs).
    pub recipes: Vec<i32>,
    /// Who the player controls and who follows outside the party (party.rs).
    pub party_state: crate::game::party::PartyData,
    /// The party's tracking as `0x00631F30` last stored it (party +0x414..0x430; perception.rs).
    pub survival: crate::game::combat::perception::Survival,
    /// survival.gda's rows, kept by the first refresh that had the tables (perception.rs).
    pub survival_tables: Option<crate::game::combat::perception::SurvivalTables>,
    /// The creatures the party's tracking holds that its leader does not perceive (the set at party +0x418, which
    /// `0x006B8540` clears and fills, and `0x00631F30` clears without Survival; perception.rs).
    pub tracked: Vec<u32>,
    /// The effect events being run at once (effects.rs): the applied effect's validity, the
    /// effects being removed, how deep.
    pub(crate) effect_events: crate::game::effects::Running,
    /// properties.gda's rows, read once (properties.rs).
    pub(crate) property_rows: Option<std::sync::Arc<crate::world::properties::Rows>>,
    /// Whether table 0x10E's party-wide rows are in `property_rows` (read once a hero is set up, properties.rs).
    pub(crate) party_rows_loaded: bool,
    /// The party-wide properties (ids 2000 and up, `s_partyProperties`): one shared set, by (property, value kind).
    pub(crate) party_properties: HashMap<(i32, i32), f32>,
    /// Creatures a death effect took, for the host to play their death (effects.rs). `expire_effects` finishes each
    /// `effects::DEATH_DELAY` after it was taken; a host playing the death animation moves the time with `play_death`.
    pub dying: Vec<Dying>,
    /// The dying creatures whose ExecuteEffect began again after it was cleared, for the host to play the step's first tick
    /// once more (sub-action 51's start, 0x007AACD3..0x007AB30B: the death's row through SkipToStateLoop) and give its time
    /// with `play_death`.
    pub death_restarts: Vec<u32>,
    /// The corpses' decay globals and the corpses waiting to fade (decay.rs).
    pub decay: crate::game::combat::decay::Decays,
    /// Objects whose update the engine skips while a conversation plays: its owner and the
    /// player's character, or a staged cutscene's actors (CCCreature::Update returns at once for
    /// them in GM_DIALOG, 0x006BE500, lib-agent-2's reading): no commands, no effect ageing, no
    /// regeneration. The host fills it as a conversation starts and empties it as it ends.
    pub frozen: std::collections::HashSet<u32>,
    /// The AIMaster's time slice: which creatures the world pass updates this frame and the time each is given
    /// ([`crate::ai::ai_slice::begin_frame`]).
    pub slice: crate::ai::ai_slice::SliceState,
    /// The objects the cutscene player running has bound (`CutscenePlayer::IsObjectBound` 0x007D05B0): in dialogue mode the
    /// dialogue's own player's while no conversation is open (`GameModeDialog` +0x208, asked at 0x0068CC56; empty while one
    /// is, whose participant list, `frozen`, answers alone), in a cutscene the cutscene's (`GameModeCutscene::HasActor`).
    /// The host fills it; read through [`World::is_participant`] and [`World::object_in_dialog_or_cutscene`].
    pub scene_bound: std::collections::HashSet<u32>,
    /// The conversation being deleted (`Conversation` +0x94, set by `~Conversation` 0x007F0F50 as it begins, so while its end
    /// action runs and the participants are released; `HasParticipant` 0x007F0930 answers false then). The host sets it
    /// around the end.
    pub conversation_ending: bool,
    /// The dialogue mode's box that walkers are kept out of, and the walkers it has held (`GameModeDialog` +0x2D0..+0x2E4 and
    /// +0x2F0; [`crate::conversation::cutscene::KeepOut`]). Set as a line is shown (`ShowLine` 0x0068E250), zeroed by the mode's leave.
    pub keep_out: crate::conversation::cutscene::KeepOut,
    /// The walkers the last leave answered (the loop over +0x2F4 in `Leave` 0x006910D0): the host sets each one's wait to run out
    /// ([`crate::ai::in_way::Blocked::release`], through [`World::take_released_walkers`]).
    released_walkers: Vec<u32>,
    /// The dialogue mode's leave made, a second take having accepted a conversation (`Self::second_take`): the enter that
    /// follows is the mode's next and does not leave again.
    dialog_left: bool,
    /// The dialogue mode being left (`GameModeDialog` +0x308: set as `Leave` 0x006910D0 begins, 0x006910FE, and cleared as it
    /// ends, 0x006913BA), so over the hostiles' reactivation, the conversation's deletion and the walkers' release:
    /// `GameModeDialog::IsParticipant` (0x0068CC30, [`World::is_participant`]) answers false for every object meanwhile.
    dialog_leaving: bool,
    /// The LodManager's pass runs at the next update, not at the end of its third of a second: the exe sets its timer
    /// (`_g_lodManager_bandPassTimer`, 0x00C33B44) to -1 in `CCObject::SetActive(1)` (0x00698DD5), `CCParty::Add`
    /// (0x00637786), `AddNonPartyFollower` (0x00634378) and `GameMode::Enter` (0x00694B99). The host's pass clears it.
    pub band_pass_due: bool,
    /// The party's members' area slots are to be let go (`CCParty::RemoveMembersAreaEntries` 0x006300B0): set at every enter of
    /// the dialogue mode (`GameModeDialog::Enter` 0x0068FE40) and of the cutscene mode (`GameModeCutscene::Enter` 0x00692980,
    /// the CALL at 0x00692BFA), a cut that follows a cut included. The host, which keeps the slots
    /// ([`crate::game::move_marker::AreaSlots`]), takes it ([`Self::take_area_entries_released`]).
    area_entries_released: bool,
    /// The module's shared character stage while it is switched to (`CCModule` +0x388 non-null and its byte +0x45C set, by
    /// 0x00707040, for character creation and the party picker): its area. `CCModule::CurrentArea` (0x005FE470) answers it first.
    pub stage_area: Option<u32>,
    /// Creatures whose movement controller is moving as its walker last answered (`MovementController::IsMoving`
    /// 0x00A630E0, [`crate::ai::movement::movement_controller::MovementController::is_moving`]: walking, running, stopping or
    /// turning in place, or gone idle with its movement tree not yet faded); the host keeps it as its walkers move
    /// (walk.rs). The snap's search is NearestFree for them. Kept here because the walker is a Bevy component that
    /// `Functions` cannot reach, and the creature's current command is not its state (follows, approaches, flee and jumps
    /// drive the walker too); written with `bypass_change_detection`, as `frozen` is kept by the host.
    pub moving: std::collections::HashSet<u32>,
    /// Creatures whose movement controller is off: its byte +0x75 (the creature's +0xAA5) clear. The constructor sets it
    /// (0x00A63322); `Conversation::BindLookAt` clears it (0x007F25BD, [`crate::conversation::participants::bind_effects`])
    /// and `Conversation::ReleaseLookAt` sets it again after its placing (0x007F2A9D, `Functions::release_look_at`). While
    /// it is clear `MovementController::IsMoving` (0x00A630E0) answers false whatever the state. Read through
    /// [`World::movement_enabled`].
    pub movement_off: std::collections::HashSet<u32>,
    /// Each moving creature's movement direction in x and y (the controller's +0x80, `creature+0xAB0`, which `SnapToGround`
    /// 0x006B1790 negates for NearestFree's direction); the host keeps it with [`World::moving`].
    pub move_direction: std::collections::HashMap<u32, Vec2>,
    /// What each command's end asks of the host for a creature (`Commands::EndShared` 0x00746900: the movement stop, the
    /// root motion's ease flags, the loaded projectiles to destroy); the host drains it.
    pub command_ends: Vec<crate::game::end_shared::CommandEnd>,
    /// Creatures whose root motion is reset (`RootMotion::Reset` 0x00A65CF0 at the safe branch of SETPOSITION, 0x00655671).
    pub root_motion_resets: Vec<u32>,
    /// Attackers whose deathblow ended (`Commands::DeathblowEnd` 0x00747360), waiting for their safe place
    /// (`Functions::deathblow_safe_places`).
    pub deathblow_ends: Vec<u32>,
    /// Creatures whose manual placement a command's end let go (`CCCreature::EndManualPlacement` 0x006BA870, slot +0x178, from
    /// `DeathblowEnd` 0x00747360 and `ExecuteEffectEnd` 0x00747250): each is snapped to the ground, a blow's attacker before its
    /// safe place is looked for (`Functions::deathblow_safe_places`).
    pub placement_snaps: Vec<u32>,
    /// Each creature's sync-align (creature +0x744, `SyncAlign`, made by the constructor 0x006B9ED0): the partner it is bound to and
    /// its record. A creature with none has none bound ([`World::sync_align`]).
    pub sync_aligns: std::collections::BTreeMap<u32, crate::animation::sync_align::SyncAlign>,
    /// What a sync-align's rate asked of the creature's animation base and root motion, for the host to carry out
    /// ([`crate::animation::sync_align::SyncRequest`]).
    pub sync_requests: Vec<crate::animation::sync_align::SyncRequest>,
    /// Creatures whose CREATURE_SPAWN_DEAD the engine reads next (`Functions::spawn_dead`): one placed (after its instance is
    /// read); the host runs them before the next dispatch, so before a placed creature's SPAWN. A creature a conversation or
    /// staged scene lets go has it read in its release (`Functions::release_look_at`).
    pub spawn_dead_pending: Vec<u32>,
    /// Creatures whose stuck projectiles go (`CProjectileManager::RemoveProjectilesStuckInTarget` 0x00679A00, which
    /// `CCCreature::SetAppearance` calls at 0x006C15AA when the appearance changes): the projectiles are the host's, which
    /// removes each one stuck in such a creature (`projectile_manager::stuck_in`) and takes the list, before it draws.
    pub unstuck: Vec<u32>,
    /// The projectiles a command's end lets go, as (shooter, projectile): made at a ProjectileLoad and not launched, popped
    /// by `Commands::ReleaseLookAtAndProjectiles` (0x00745D70, at 0x00745DB0) and handed to the projectile manager's slot 0,
    /// `CProjectileManager::RemoveProjectile` (0x00679B90), which destroys each one: no impact, no ammunition, no script
    /// event. The projectiles are the host's, which removes each one and takes the list, as with [`World::unstuck`].
    pub removed_projectiles: Vec<(u32, u32)>,
    /// Each change of a creature's combat state, in the order made, as (creature, the value stored, what the enter saw):
    /// `CCCreature::SetCombatState` (0x006AE0A0) runs `EnterCombat` (0x006ABA40) for a 1 and `LeaveCombat` (0x006ABBF0) for any
    /// other value at every change of the stored int (0x006AE0B7), a change between two values neither of them 1 included. The
    /// enter's command is queued by the call itself ([`crate::game::carry_out::enter_combat_commands`], which answers the third
    /// field); the enter's overlay and trees, and the leave whole, are the host's, which takes each creature's changes at its turn.
    pub combat_changes: Vec<(u32, i32, Option<crate::game::carry_out::Entered>)>,
    /// What each release made (`Functions::release_look_at`, run inside the call that lets the creature go) asks the creature's
    /// model to play, with its current row before the release where the caller knows it: for the host to play on the
    /// creature's entity, as `instant_visuals` and `death_notices` hand theirs over.
    pub release_shown: Vec<(u32, crate::conversation::ReleaseShown, Option<i32>)>,
    /// The creatures' updates called out of the pass's order (`CCCreature::Update` 0x006BE4B0 through the creature's slot
    /// 0x15C, as `Conversation::SendAmbientContinue` 0x007F26F0 calls it at 0x007F27B3), each with the time its `ObjectTimer`
    /// read at the call: the world pass runs them whole before its levels' walk ([`crate::world_update::take_owed`]).
    pub(crate) owed_updates: Vec<crate::frame::Owed>,
    /// The barks asked to end (`CAmbientDialogManager::Clear` 0x006FF8E0) by the world's side: `ClearAmbientDialogs`, an
    /// object's destruction, a creature taken out of its area, a cut's first bind of a conversation's participant. The barks
    /// are the host's (its ambient manager), which ends each one a request takes, in order, and takes the list.
    pub bark_clears: Vec<crate::conversation::BarkClear>,
    /// The buckets of the ambient manager's map of entries ([`crate::conversation::BarkBuckets`]), which set the order
    /// `CAmbientDialogManager::Clear` (0x006FF8E0) ends the entries in: grown by the host as it makes each bark, never shrunk.
    pub bark_buckets: crate::conversation::BarkBuckets,
    /// The objects destroyed whose visual effects the host removes (`VfxManager::RemoveEffectsOfObject` 0x0079EC20), each with
    /// the call's `stopGracefully`: true has each effect stopped, its cessation played (`~CCObject` 0x0069A140 at 0x0069A440);
    /// false has it destroyed at once, no cessation (`DestroyEffect` 0x0079DF10), which is a creature's (`~CCCreature`
    /// 0x006BAFE0 at 0x006BB37C, before its `~CCObject` finds none left). Taken by the host that draws them.
    pub vfx_removals: Vec<(u32, bool)>,

    /// How many tag registrations there have been (`Object::registered`).
    registrations: u64,
    /// How many objects have joined an area (`Object::area_joined`).
    area_joins: u64,
    /// The areas' creature pools (`CCArea` +0x1D0; pool.rs).
    pools: Vec<pool::AreaPool>,
    /// Whether an area's load has reached its step 5 (PRELOADEXIT delivered), where `CreatePoolCreatures` runs (0x006C9186).
    pub(crate) pools_due: bool,
    /// Each area's list by its resref and its tag, lowercase: the campaign's tree (the host's).
    area_lists: HashMap<String, String>,
    /// The campaign's areas in its tree's order, each by its tag with its list (the host's, from its .cif).
    pub list_order: crate::world::transition::ListOrder,
    /// The running campaign's .cif package list, as the .cif gives it (`IsPackageLoaded`).
    packages: Vec<String>,
    /// The area list the party is in: the list of the area last entered (`enter`); none where the
    /// lists are not known, and then `by_tag` searches every object.
    pub current_list: Option<String>,
    /// The add-in scripts the current area list runs once (list_scripts.rs: `CSAreaList` +0xCC/+0xDC).
    pub list_scripts: crate::scripting::list_scripts::ListScripts,
    /// The current area list's update cursor (`CSAreaList` +0xC4, 0x006FA700): the index of the area its next step updates.
    pub area_cursor: usize,
    /// The module's name, `CCModule::ForScript_GetName` 0x0051B370 (module +0x230): the start menu's LoadModule argument,
    /// "single player", which the host gives. The list scripts' runner tests it without case (0x006FBC3C, 0x004C0350).
    pub module_name: String,
    /// The engine's global inventory flags (0x00C371B4) as an add runs under them: 0x2 no INVENTORY_ADDED, 0x4 no
    /// "Items received" alert, 0x10 no capacity test, 0x400 events at once (DAOLib dev/ITEMS.md). Paragon reads 0x4
    /// alone from here (`Functions::add_item`); 0 outside an add.
    pub(crate) inventory_flags: u32,
    /// Creatures deactivated at the end of a move that arrived or failed (`commands.rs`), with the
    /// commands they held then: the commands their COMPLETE handler queues are dropped after it
    /// runs (events::dispatch), as the exe's deactivation, which follows the handler, clears them.
    /// The value: the command's type and status, as its COMPLETE carries them.
    pub(crate) deactivated_at_end: HashMap<u32, (i32, i32)>,
    /// The objects a command ended on since the host last looked (the shared end, 0x00746900, which resumes the look-at:
    /// `CCCreature::ResumeLookAt` 0x006A0040, DAOLib dev/ANIMATION.md); the look-at's side drains it.
    pub commands_ended: Vec<u32>,
    /// The creatures whose walk the end of a command dropped since the host last looked (`CCCreature::DropWalk` 0x006A2A20): a
    /// move (`Commands::MoveToLocationEnd` 0x00746D60, `MoveToPointsEnd` 0x00746DC0, `MoveToObjectEnd` 0x00746DD0, which the drive
    /// shares) that did not end in success, and every turn's end (`Commands::TurnEnd` 0x00746E10: the desired facing zeroed,
    /// state 0). The host drops the walk with no stop clip, as the exe's state 0 does, where other ends ask the shared end's stop.
    pub walk_drops: Vec<u32>,
    /// The creatures whose movement path was cleared since the host last looked (`MovementPath::Clear` 0x00A62F30, which
    /// `CCCreature::RemoveFromArea` 0x006B6E60 runs on a creature's `Movement` at 0x006B6E93): the host drops the walker's path
    /// and its search, as the exe's zeroed record is, the controller's state left to the path's end.
    pub path_clears: Vec<u32>,
    /// The creatures whose movement controller was stopped hard since the host last looked (`MovementController::HardStop`
    /// 0x00A63AF0, which `GameModeLoading::PlaceParty` 0x006C73C0 runs on each creature of the party pool at 0x006C74C9): the
    /// host sets the creature's controller idle at once, with no stop clip.
    pub hard_stops: Vec<u32>,
    /// The creatures whose movement path was set up since the host last looked (`CCCreature::SetupMovementPath` 0x006A2A40,
    /// which `CCCreature::SetLocation` 0x006B6BC0 calls at 0x006B6D22), with the model level it read (the model holder's
    /// slot 0x64, 0x006A2AB5; none for the holder's -1): the host gives it to the creature's movement controller
    /// ([`crate::ai::movement::movement_controller::MovementController::model_lod`]), where it has one (`Movement` non-null, 0x006A2A4C).
    pub movement_path_setups: Vec<(u32, Option<i32>)>,
    /// The uses that ended other than in success since the host last looked (`Commands::UseAbilityEnd` 0x00746BA0, past its
    /// status test at 0x00746BE6): the creature and the ability (the command's int 0). The host takes the ability's conjure
    /// visual off the creature (`RemoveMatchingEffects` by the ability and its `ConjureVFX`, 0x00746C29), which the world
    /// cannot name without the ability's row; a use that ends in success keeps it to the end of its own time.
    pub failed_uses: Vec<(u32, i32)>,
    /// The ends whose COMMAND_COMPLETE the exe runs at once, inside the end, before the creature's records are reset
    /// (`World::end_command`): each waits here for the event's delivery (`World::finish_end`).
    pub(crate) held_ends: Vec<(u32, crate::game::commands::CommandData)>,
    /// The same ends, for the idle countdown's restart (`EndShared` 0x00746900 -> `ResetTwitchCountdown` 0x006A59D0); the
    /// idle twitch drains it.
    pub twitch_resets: Vec<u32>,
    /// What scripts and effects asked of a creature's look-at since the host last looked (object, enabled): SetLookAtEnabled
    /// (805: case 0x325 of `ScriptCommand::SetObjectProperty` 0x0066BE50, into `CCCreature::SetLookAtEnabled` 0x0069EA50, which
    /// stores the byte +0x76C that `UpdateLookAt` 0x0069EAF0 tests, after a `ResetToNeutral` when it turns an enabled one off);
    /// drained by the look-at. A pause does not come here: `SetAnimationPaused` 0x0069F590 calls `LookAt::Disable`
    /// 0x006C9E60 and `LookAt::Enable` 0x006CAB00 ([`World::look_at_switches`]).
    pub look_at_asked: Vec<(u32, bool)>,
    /// The look-ats disabled (false) and enabled (true) since the host last looked, in the order of the calls, so that a
    /// pause and a resume of one frame leave the look-at as the later one does. Disabled (`LookAt::Disable` 0x006C9E60): an idle
    /// twitch queued a twitch for the creature (called at 0x006AB8D7 by `UpdateIdleTwitch`) or its animation was paused
    /// (`CCCreature::SetAnimationPaused` 0x0069F590, at 0x0069F5AC). Enabled (`LookAt::Enable` 0x006CAB00): its animation was
    /// resumed (0x0069F5B6), or it was revived (`CCCreature::SEffectsHolder_OnRevive` 0x006B3690, at 0x006B369D). The host does each to the creature's look-at ([`crate::animation::look_at::Aim::disable`],
    /// [`crate::animation::look_at::Aim::enable`]).
    pub look_at_switches: Vec<(u32, bool)>,
    /// The creatures a play call has just resumed the look-at of (`CCObject::Play`'s slot 0x114, `CCCreature::ClearByte_0x250`
    /// 0x006A53D0, then `ResumeLookAt` 0x006A0040), drained by the look-at.
    pub look_resumes: Vec<u32>,
    /// The ambient manager's writes of a creature's conversation look-at target (slot 1, `CCCreature::SetLookAtTarget(id, 1)`
    /// 0x0069EAA0) since the host last looked, in the order of the calls: the creature, and the object it is to look at or
    /// none for the -1 that clears it. A bark's line sets its speaker's and listener's
    /// ([`crate::conversation::play_line_look_ats`]) and its entry's end clears its owner's and its other party's
    /// ([`crate::conversation::end_entry_look_ats`]); drained by the look-at.
    pub talk_look_ats: Vec<(u32, Option<u32>)>,
    /// The creatures whose look-at's eye offset a conversation's end cleared and no longer keeps since the host last looked
    /// (`~Conversation` 0x007F0F50: `ClearEyeOffsetRotation` 0x006CA130 at 0x007F1071, the look-at's +0x16D zeroed at
    /// 0x007F1083; [`crate::conversation::conversation_end_look_ats`]), in the order of the calls; drained by the look-at.
    pub eye_offset_releases: Vec<u32>,
    /// The creatures a pooled creature's reset has played the idle row on (`ResetPooledCreature`'s slot 0xB0 call
    /// `Play(1, 1.0, -1.0, 1)`, 0x006ABA30): the host plays row 1 on each at the blend code -1.0 and drains the list.
    pub idle_plays: Vec<u32>,
    /// The creatures a jump to a location has played the pause on (`CSSubActionHandler::JumpToLocation` 0x007A4100's slot
    /// 0xB0 call `Play(1, 1.0, -2.0, 1)` at 0x007A41F5): the host plays row 1 on each at the blend code -2.0, a fade over a
    /// fifth of its length, and drains the list.
    pub pause_plays: Vec<u32>,
    /// What the removals of sync effects left the host's animation of their holders to do, in order
    /// (`SEffectsHolder_OnSyncEffectRemoved` 0x006B9330, [`crate::game::effects::animation::SyncEffectRemoved`]): drained by the
    /// effects' poses, dropped for a holder with no figure.
    pub sync_effects_removed: Vec<crate::game::effects::animation::SyncEffectRemoved>,
    /// The creatures made a statue (true) or a creature again (false) since the host last looked (`CCCreature::SetIsStatue`
    /// 0x0069F4A0): the host replays a new statue's next animation and freezes it, or thaws a creature again
    /// ([`crate::world::creature::set_is_statue`]).
    pub statues: Vec<(u32, bool)>,
    /// The animation requests queued on objects (`CCObject` +0x168 and +0x178), by object.
    pub animation_requests: std::collections::HashMap<u32, crate::animation::play::Requests>,
    /// Use-ability commands queued on a creature (the creature, the ability) whose modal check is still to run:
    /// `CCObject::QueueCommand` (0x0073CD10) ends a type-25 command's queueing with the stats' modal check
    /// 0x0071DEE0(0, ability, 0) (0x0073CEF3), which switches off the creature's modal abilities of the same
    /// `Condition_Group` (modal.rs). It runs scripts, so it is run where scripts are at hand: at once after a script's
    /// `AddCommand`, else at the next `events::dispatch`.
    pub(crate) queued_abilities: Vec<(u32, i32)>,
    /// Visual effects applied instant (`ApplyEffectVisualEffect` with EFFECT_DURATION_TYPE_INSTANT,
    /// an impact): never kept on their target, so handed here for the host to play once: the
    /// target and the effect. The host takes them.
    pub instant_visuals: Vec<(u32, crate::game::effects::EffectData)>,
    /// Visual effects the engine places on an object itself, with no effect behind them (`VfxManager::Get` 0x0079E820 then
    /// `VfxManager::Place` 0x0079EDC0 on the object): the object and the visual effects row, played once. The host takes them.
    pub vfx_places: Vec<(u32, i32)>,
    /// Sound sets `ForScript_SetSoundSet` (0x006BD0E0) has assigned and now loads (0x005BA220 at 0x006BD182): the creature and
    /// the set's name. The host's audio takes them, reads the project's `Disable2DAProbabilities` and raises the creature's
    /// flag (+0x969, 0x006BD1EB) at once, before any bark.
    pub sound_set_loads: Vec<(u32, String)>,
    /// Sound sets whose project a creature lets go (`SoundManager::UnloadProject` 0x005B8630): the set
    /// `ForScript_SetSoundSet` replaces (0x006BD14D) and a destroyed creature's (`~CCCreature`, 0x006BB3E4). Each with
    /// the number of `sound_set_loads` asked before it, which keeps the calls' order
    /// ([`crate::audio::sound_set::project_steps`]). The host's audio takes them with the loads.
    pub sound_set_unloads: Vec<(usize, String)>,
    /// Temporary camera shake effects applied (the holder and the effect: duration in its +0x2C, four floats of its script
    /// arguments, `ApplyCameraShake` 0x0079F300 through `CCObject::ApplyCameraShake` 0x00695FE0): the host starts the shake
    /// ([`crate::camera::CameraShake::apply_camera_shake`]).
    pub camera_shakes: Vec<(u32, crate::game::effects::EffectData)>,
    /// Creatures activated with an appear animation (`SetObjectActive` with nAnimation): the creature and the animation row,
    /// for the host to play at once (it also holds the creature with a Wait, queued by the command). The host takes them.
    pub appear_clips: Vec<(u32, i32)>,
    /// Visual effects kept on their target as they are applied (the target and the effect's id and row), for the host to
    /// start even one taken off before it is drawn: the engine makes the effect's object at the apply, and its removal
    /// sends it to its cessation (a conjure's effect of 0 s, an Instant ability's, plays its impact and cessation as the
    /// cast begins; issue #137). The host takes them.
    pub applied_visuals: Vec<(u32, i32, i32)>,
    /// What the host's effect pictures follow as it happens ([`Pictures`]).
    pub pictures: Pictures,
    /// The point in the controlled creature's area layout (`[area +0x658] + 0x550`) that the band pass measures from
    /// (`LodManager::UpdateOrigin` 0x006170B0) and `IsObjectNearCameraFocus` (0x007C4AE0) measures a floaty's range from: the
    /// explore camera's focus, a conversation camera's or a cutscene's LOD position, whichever wrote it last. None: no layout
    /// (the exe's null at 0x007C4B2D). The host writes it.
    pub layout_origin: Option<Vec3>,
    /// The model level of detail each object with a model is drawn at, as `CCObject::GetModelLodLevel` (0x00695DE0) answers it (the
    /// dword at model +0x150, which the band the object was handed chooses): the host writes it from its figures. An object not
    /// here has no model, and the exe's answer is -1.
    pub model_levels: HashMap<u32, i32>,
}

impl Default for World {
    /// A world with its module and nothing else.
    fn default() -> Self {
        let mut world = Self {
            objects: std::collections::BTreeMap::new(),
            // The first pool begins at 1 (`WorldDatabase::CreateIdPools` 0x004D59A0). The compiler's constants 0 and 1 are the
            // bytecode's alone: the VM's CONST of an object translates them (`RunScriptChunk` 0x00A301B0, case 4), so no id is
            // kept back for them; OBJECT_INVALID is -1, in no pool.
            ids: area_index::WorldIds::default(),
            module: OBJECT_INVALID,
            now: 0.0,
            timer_offset_ms: NEW_GAME_TIMER_MS,
            play_zero: 0.0,
            map_zoom: 0.0,
            legend_visible: false,
            perceive_clock: 0.0,
            creature_trees: Default::default(),
            scene_creatures: Default::default(),
            step: 0,
            random: Randoms::default(),
            queue: Vec::new(),
            held: false,
            timer_frozen: None,
            paused: false,
            held_for: 0.0,
            engines: HashMap::new(),
            next_engine: 1,
            // `CSCommandHandler::CSCommandHandler` (0x00746840) starts the word at 1 (0x0074689C), so the first command is 1.
            next_command: 1,
            hero: OBJECT_INVALID,
            party: OBJECT_INVALID,
            plots: PlotContainer::default(),
            plot_depth: 0,
            listeners: Vec::new(),
            conversations: Vec::new(),
            lines_spoken: Default::default(),
            conversation_globals: Default::default(),
            dialog_deactivated: Vec::new(),
            visible_order: Vec::new(),
            placed: Vec::new(),
            shown_on: Vec::new(),
            visible_changed: Vec::new(),
            effects_requests: Vec::new(),
            effect_animation_replays: Vec::new(),
            located: Vec::new(),
            map_icons: HashMap::new(),
            cutscene: None,
            cutscene_replacements: Vec::new(),
            conversation: None,
            cutscenes_asked: Vec::new(),
            conversation_taken: false,
            hostile: HashMap::new(),
            declared_vars: HashMap::new(),
            interface: Default::default(),
            melee: Default::default(),
            triggers: Vec::new(),
            path_blockers: HashMap::new(),
            destroyed: Vec::new(),
            area_transition: None,
            area_transition_caller: OBJECT_INVALID,
            additive_animations: Vec::new(),
            effect_poses: Vec::new(),
            death_notices: Vec::new(),
            physics_released: Vec::new(),
            plot_actions: Default::default(),
            journal: Default::default(),
            chanter_board: None,
            recipes: Vec::new(),
            party_state: Default::default(),
            survival: Default::default(),
            survival_tables: None,
            tracked: Vec::new(),
            effect_events: Default::default(),
            property_rows: None,
            party_rows_loaded: false,
            party_properties: HashMap::new(),
            dying: Vec::new(),
            death_restarts: Vec::new(),
            decay: crate::game::combat::decay::Decays::default(),
            frozen: Default::default(),
            slice: Default::default(),
            scene_bound: Default::default(),
            conversation_ending: false,
            keep_out: Default::default(),
            released_walkers: Vec::new(),
            dialog_left: false,
            dialog_leaving: false,
            band_pass_due: false,
            area_entries_released: false,
            stage_area: None,
            moving: Default::default(),
            movement_off: Default::default(),
            move_direction: Default::default(),
            command_ends: Vec::new(),
            root_motion_resets: Vec::new(),
            deathblow_ends: Vec::new(),
            placement_snaps: Vec::new(),
            sync_aligns: std::collections::BTreeMap::new(),
            sync_requests: Vec::new(),
            spawn_dead_pending: Vec::new(),
            unstuck: Vec::new(),
            removed_projectiles: Vec::new(),
            combat_changes: Vec::new(),
            release_shown: Vec::new(),
            owed_updates: Vec::new(),
            bark_clears: Vec::new(),
            bark_buckets: crate::conversation::BarkBuckets::default(),
            vfx_removals: Vec::new(),

            registrations: 0,
            area_joins: 0,
            pools: Vec::new(),
            pools_due: false,
            area_lists: HashMap::new(),
            list_order: Default::default(),
            packages: Vec::new(),
            current_list: None,
            list_scripts: Default::default(),
            area_cursor: 0,
            module_name: String::new(),
            inventory_flags: 0,
            deactivated_at_end: HashMap::new(),
            commands_ended: Vec::new(),
            walk_drops: Vec::new(),
            path_clears: Vec::new(),
            hard_stops: Vec::new(),
            movement_path_setups: Vec::new(),
            failed_uses: Vec::new(),
            held_ends: Vec::new(),
            twitch_resets: Vec::new(),
            look_at_asked: Vec::new(),
            look_at_switches: Vec::new(),
            look_resumes: Vec::new(),
            talk_look_ats: Vec::new(),
            eye_offset_releases: Vec::new(),
            idle_plays: Vec::new(),
            pause_plays: Vec::new(),
            sync_effects_removed: Vec::new(),
            statues: Vec::new(),
            animation_requests: std::collections::HashMap::new(),
            queued_abilities: Vec::new(),
            instant_visuals: Vec::new(),
            vfx_places: Vec::new(),
            sound_set_loads: Vec::new(),
            sound_set_unloads: Vec::new(),
            camera_shakes: Vec::new(),
            appear_clips: Vec::new(),
            applied_visuals: Vec::new(),
            pictures: Pictures::default(),
            layout_origin: None,
            model_levels: HashMap::new(),
        };
        world.module = world.add(ObjectType::Module, "", "", OBJECT_INVALID, Vec3::ZERO);
        // The hero (the player's creature, tag "player") and the party, which exist from the
        // start; the hero is placed where the player is.
        world.create_party();
        world.create_hero();
        // Stand-in for a load (a level or an area started directly, no chargen): the load restores
        // the saved selected character (0x00638560) and leader, here the hero's both. A new game's
        // join (`party::join_new_game`) does it again at chargen's end, as the exe's does. The talk table's
        // gender is a real load's to set (`party::restore_selected`, 0x00637EDD): the hero made here has no
        // gender yet, so it stays unset and the tables follow the hero's as it is given.
        let hero = world.hero;
        crate::game::party::membership::set_leader(&mut world, hero);
        crate::game::party::selection::set_selection(&mut world, hero, false);
        world
    }
}

impl World {
    /// `Random`'s next number below `below`, from the world's generator, which goes on from one script run to the next.
    pub fn random_below(&mut self, below: i32) -> i32 {
        self.random.below(below)
    }

    /// Adds an object and returns its id. Ids start at 2: the compiler's `OBJECT_SELF` and
    /// `OBJECT_INVALID` constants are 0 and 1 (NWN's).
    pub fn add(&mut self, kind: ObjectType, tag: &str, resref: &str, area: u32, position: Vec3) -> u32 {
        self.add_as(None, kind, tag, resref, area, position)
    }

    /// Adds an object under the id a save kept for it (issue #20), else the next free one (`WorldDatabase::AddObject` 0x004D6760,
    /// `AddObjectWithId` 0x004D6610: [`area_index::WorldIds::take`]): the pool's cursor moves up to a saved id, so what is made
    /// later never takes it.
    pub fn add_as(
        &mut self,
        wanted: Option<u32>,
        kind: ObjectType,
        tag: &str,
        resref: &str,
        area: u32,
        position: Vec3,
    ) -> u32 {
        let objects = &self.objects;
        let Some(id) = self.ids.take(wanted, |i| objects.contains_key(&i)) else {
            return OBJECT_INVALID;
        };
        self.registrations += 1;
        self.area_joins += 1;
        let list = if kind == ObjectType::Area {
            self.list_named(resref)
                .or_else(|| self.list_named(tag))
                .unwrap_or_default()
        } else {
            String::new()
        };
        self.objects.insert(
            id,
            Object {
                id,
                kind,
                tag: tag.to_owned(),
                resref: resref.to_owned(),
                area,
                position,
                orientation: Vec3::new(0.0, 1.0, 0.0),
                rotation: crate::math::Quat::IDENTITY,
                active: true,
                deactivating: false,
                finished: None,
                sheathing_wait: None,
                registered: self.registrations,
                area_joined: self.area_joins,
                list,
                script: String::new(),
                locals: Locals::default(),
                commands: VecDeque::new(),
                current: None,
                resumed: None,
                previous: None,
                command_result: 0,
                appearance: 0,
                lod_class: LOD_CLASS_CONSTRUCTED,
                unavailable_levels: 0,
                saved_unavailable_levels: 0,
                saved_model_level: NO_MODEL_LEVEL,
                scene: Default::default(),
                state: HashMap::new(),
                roam: None,
                roam_radius: 0.0,
                gore: 0.0,
                fade_scale: 1.0,
                shown_in_room: false,
                shown_automatic: true,
                highlighted: false,
                progress: Default::default(),
                interaction_radius: 0.0,
                abilities: Default::default(),
                effects: Default::default(),
                disabled_events: Default::default(),
                current_event: None,
                properties: HashMap::new(),
                strings: HashMap::new(),
                destroy_pending: false,
                creature: Default::default(),
                item: None,
                equipped: Default::default(),
                weapon_sets: Default::default(),
                inventory: Vec::new(),
                recipes: Vec::new(),
                projectile: None,
                store: (kind == ObjectType::Store).then(Default::default),
                aoe: (kind == ObjectType::AreaOfEffect).then(Default::default),
            },
        );
        if kind.is_object() {
            self.visible_order.push(id);
        }
        if kind == ObjectType::Placeable
            && let Some(p) = self.objects.get_mut(&id)
        {
            crate::world::objects::placeables::init_fields(&mut p.state);
        }
        // `AIMaster::SetAILevel(this, 0)` as each is made (`CCPlaceable::InitFields` at 0x0074EF7A, `CCTrigger::CCTrigger` at
        // 0x0079B20B, `CCAreaOfEffectObject::CCAreaOfEffectObject` at 0x007E6085): on list 0 from now, behind those listed
        // before it (`LevelList::AddUnique` 0x0064B2B0).
        if matches!(
            kind,
            ObjectType::Placeable | ObjectType::Trigger | ObjectType::AreaOfEffect
        ) {
            self.slice.move_level(id, -1, 0);
        }
        // A creature entering an area is placed (SetLocation 0x00696F90 runs UpdateAILevel), and is in its area's scene at once
        // (a controller made with it joins the scene's list then, not at the next frame's rebuild).
        if kind == ObjectType::Creature {
            self.scene_creatures.join(area, id);
            crate::ai::ai_level::update_ai_level(self, id);
        }
        id
    }

    /// A save's plain engine event read back (`EBAS`: ids 6, 7, 11, 12, 13, 16 and 27, read by 0x0079BF60 from its five
    /// fields), due `at`, for `target`, as `AIMaster::ProcessEvent` (0x0064A8C0) would deliver it to the target's
    /// `EventHandler` (slot 0xC8). `CCObject::EventHandler` (0x00698A50) acts on 11 alone, the destroy `DestroyObject` queues
    /// (0x00696A60), which comes back as it was: queued for the target ([`destroy`]). 6, 7, 12 and 13 reach no
    /// handler that does anything. 27 reaches the creature's (`CCCreature::EventHandler` 0x006A25C0, `CMP EAX, 0x1b` at
    /// 0x006A25CC, taken at 0x006A25D4), which calls the net layer's slot 0x40 with it (`CNetLayer::RemovePlayer`, which
    /// returns at once with no session; the call at 0x006A25D6) and runs no script, so it changes nothing a single-player
    /// game holds. 16 (0x10) is the item's: `CCItem::EventHandler` (0x00753B10, `param_1 == 0x10` at its head) uses one of
    /// its stack up, or destroys it below 2 ([`World::stack_uses_due`]); the creature's handler passes 16 on (0x006A2633 is
    /// taken) and `CCObject::EventHandler` ends without a case for it, so for any other target it comes to nothing. Those
    /// are put back as nothing.
    ///
    /// `CAIEvent::ReadFromSave` (0x0079C0C0) keeps a plain record only for the types [`SAVED_PLAIN_EVENTS`] lists (its switch at
    /// 0x0079C0F0, `ReadBaseFromSave` 0x0079BF60 called at 0x0079C0FA, five fields and no data); any other type answers false
    /// and `AIMaster::Load` (0x0064AAD0) deletes the event (slot 0 at 0x0064ABBF), so it is not queued and the next save
    /// does not write it. A kept id this world does not carry out (anything but 0xB and 0x10) is queued as it was read, so
    /// that the next save writes it again until it falls due. Answers whether it was kept.
    ///
    /// What those do when due, from the handlers' readings, with no data: `CCObject::EventHandler` (0x00698A50) returns at
    /// once for 1 and 0x1C (0x00698A63, 0x00698A8F), 8 and 0x13 (0x00698BBB) and 0xE (0x00698B8E), and for every id it has no
    /// case for (`!= 2` at 0x00698BA4), which covers 6, 7, 12 and 13; the area's (0x0067F180) and the module's
    /// (0x005FF850) do nothing with null data. The base handler's cases for 2, 3, 4, 5, 10 and 0x1D (slots 0xFC, 0xB0 and 0xB8, the
    /// effect calls and the scripts) and the creature's 0x18 are reached by a plain event; this world does not carry
    /// them out for a plain event, which nothing seen queues without data.
    ///
    /// `caller` is the event's caller (`CAIEvent` +0x14, the save's `caller`), which the next save writes again. Every id but
    /// the destroy (0xB) included, goes into the queue, as the list read
    /// back is ([`World::queue_restored`], which `GameModeLoading::UpdateGameLoad` calls at 0x006C820E), marked [`EventData::plain`]: it is never handed to a script, and is freed when due
    /// ([`World::stack_uses_due`]).
    pub fn restore_plain_event(&mut self, id: i32, caller: u32, target: u32, at: f64) -> bool {
        if !SAVED_PLAIN_EVENTS.contains(&id) {
            return false; // CAIEvent::ReadFromSave, the switch at 0x0079C0F0: deleted at 0x0064ABBF
        }
        {
            let mut event = crate::scripting::events::EventData::new(id);
            event.creator = caller;
            event.target = target;
            event.plain = Some(id);
            // As `AIMaster::Load` (0x0064AAD0) appends each event it reads (`AIEventList::PushBack`, the call at 0x0064ABD9).
            self.queue_restored(
                target,
                Queued {
                    at,
                    event,
                    script: None,
                },
            );
        }
        true
    }

    /// The plain events due by now, taken off the queue in its order (`AIMaster::ProcessEvent` 0x0064A8C0 delivers and frees
    /// each): the 0x10 ones are `CCItem::EventHandler`'s (0x00753B10): an item that is in
    /// the world loses one of its stack ([`crate::vm::functions::Functions::consume_one`], the stack set through the slot
    /// 0x1CC, 0x00752BA0), or, below 2, is taken from its holder and its destroy queued (slot 0x198 with 0, 0x00752C90). A target that is not
    /// there is dropped, as `AIMaster::ProcessEvent` drops an event no object answers (0x0064A9B5), and one that is not an
    /// item gets the base handler's nothing. The others do nothing here (see [`World::restore_plain_event`]). The event
    /// 0x1D ([`NAMED_SCRIPT_EVENT`]) is not one of them: it runs a script, so it stays for the drain.
    pub fn stack_uses_due(&mut self) {
        let now = self.now;
        let (due, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.queue).into_iter().partition(|(_, q, ..)| {
            q.event
                .plain
                .is_some_and(|id| id != LOCATION_EVENT && id != destroy::DESTROY_EVENT && id != NAMED_SCRIPT_EVENT)
                && q.at <= now
        });
        self.queue = kept;
        for (target, q, ..) in due {
            if q.event.kind == 0x10 && self.get(target).is_some_and(|o| o.kind == ObjectType::Item) {
                crate::scripting::functions::Functions::new(self).consume_one(target);
            }
        }
    }

    /// A save's engine event 24 read back (`SavegameEventID` 24, a script event's record, SCE1, read by 0x0079C000; DAOLib
    /// dev/SAVES.md), queued for `receiver` where the file had it (`AIMaster::Load` 0x0064AAD0 appends in file order), with
    /// its data's floats and objects. It stays in the world's one event queue, so a save writes it back in its place with
    /// its data (`CAIEvent::WriteToSave` 0x0079BF10: types 10 and 24 with their data). Nothing in the exe queues one (no
    /// caller of `AIMaster::AddEvent` 0x0064ACE0 or `AddEventDeltaTime` 0x0064A230 pushes 24), so a save is where it comes
    /// from. When it falls due, `CCCreature::EventHandler` (0x006A25C0) acts on it alone and runs no script (0x006A2633,
    /// event 0x18): see [`World::next_due_to`].
    pub fn restore_location_event(&mut self, receiver: u32, mut queued: Queued) {
        queued.event.plain = Some(LOCATION_EVENT);
        self.queue_restored(receiver, queued);
    }

    /// An engine event 24 falling due, as `CCCreature::EventHandler` (0x006A25C0, event 0x18 at 0x006A2633) handles it:
    /// floats 0, 1 and 2 of its data the place (0x006A263C..0x006A265B) and object 0 a creature (`GetCreatureById`
    /// 0x005D58C0); where that creature and the receiver's area (`CCObject::Area` 0x00695180) both exist (0x006A267F,
    /// 0x006A2683) the creature is placed there through its slot 0xF8 (`CCCreature::SetLocation` 0x006B6BC0 with
    /// (area, &place, 0), the call at 0x006A26AF), its facing kept; the data is then freed (0x006A26B3) and no script runs.
    /// One whose receiver is gone, or is not a creature, is dropped (`AIMaster::ProcessEvent` 0x0064A8C0 frees an event no
    /// object answers; any other object's handler passes 24 by).
    fn handle_location_event(&mut self, receiver: u32, event: &EventData) {
        let float = |i: usize| event.floats.get(i).copied().unwrap_or(0.0);
        let mover = event.objects.first().copied().unwrap_or(OBJECT_INVALID);
        let creature = |w: &World, id: u32| w.get(id).is_some_and(|o| o.kind == ObjectType::Creature);
        if !creature(self, receiver) || !creature(self, mover) {
            return;
        }
        let Some(area) = self.area(receiver) else { return };
        let place = Vec3::from_array(std::array::from_fn(float));
        crate::game::commands::functions::set_location(
            &mut crate::scripting::functions::Functions::new(self),
            mover,
            area,
            place,
            crate::game::commands::functions::SET_LOCATION_MODE_MOVE,
        );
    }

    /// A made object put as `CCObject`'s constructor leaves it (0x00699670): the visible byte (+0x1AC) clear (0x00699841), so
    /// out of the scene, and the registered byte (+0x431) clear (0x006999CE), so not on `ClientAIMaster`'s id list. Its first
    /// `SetVisible(1)` (0x0069A950) lists it (`AddObject` 0x00649BE0 at 0x0069A9A6), behind what was shown before it
    /// ([`Self::track_visible`]).
    pub(crate) fn make_unshown(&mut self, id: u32) {
        let Some(o) = self.objects.get_mut(&id) else { return };
        o.scene = crate::world::objects::scene::Scene::gone();
        self.visible_order.retain(|&v| v != id);
    }

    /// Keeps `ClientAIMaster`'s id list (app+0xC4) as the scene's state asks: an object shown, or hidden and not yet faded out,
    /// is on it, appended when it first is (`SetVisible` 0x0069A950 -> `AddObject` 0x00649BE0, once: the registered byte),
    /// and taken off when its fade ends at nothing (`UpdateFade` 0x00695A90 -> `UnregisterObject`).
    pub(crate) fn track_visible(&mut self, id: u32) {
        let Some(c) = self.objects.get_mut(&id) else { return };
        let Some(on) = c.scene.relist() else { return };
        if on {
            self.visible_order.push(id);
        } else {
            self.visible_order.retain(|&v| v != id);
        }
    }

    /// The objects on `ClientAIMaster`'s id list, in the order they were put on it.
    pub fn visible_order(&self) -> &[u32] {
        &self.visible_order
    }

    /// An object as `CClientExoApp::GetObjectById` (0x005D5BE0) finds it: none for an id naming no object (0x005D5C03,
    /// 0x005D5C0A) and for the module, an area, the party, a world map or a pin (`ObjectType::is_object`).
    pub fn object(&self, id: u32) -> Option<&Object> {
        self.get(id).filter(|o| o.kind.is_object())
    }

    /// An object's area as the script's GetArea (0x00655000) answers it: the object found by `GetObjectById`, and its own
    /// stored area dword (`MOV ESI, [EAX+0x254]` at 0x00655048, reached by the `JNZ` at 0x00655046 for command 0xDF), read directly and for an item too, with no call to the
    /// holder. OBJECT_INVALID for an id `GetObjectById` does not find (an area, the module, the party, a world map, a pin).
    pub fn area_of(&self, id: u32) -> u32 {
        self.object(id).map_or(OBJECT_INVALID, |o| o.area)
    }

    /// `CCObject::Area` (0x00695180): the area an object is in. Its slot 0xA0 (`CCObject::GetArea` 0x00695CD0, called at
    /// 0x00695188) finds the game object its area id (+0x254) names and asks that object's slot 8, which answers 0 for
    /// any object that is not an area (`Stub::ReturnZero` 0x004137B0); the area found answers its own slot 8 (0x00695195).
    /// None where the object is gone, its area id names nothing, or names an object that is not an area (`JZ` at
    /// 0x0069518C to `XOR EAX, EAX` at 0x00695197). The area's slot 8 gives the exe's inner area (+0xE8); Paragon's area
    /// is one object named by its id, so the id is the answer. GetArea's test of the game object array (0x00695CE5) has
    /// no case here: a `World` always holds its objects.
    pub fn area(&self, id: u32) -> Option<u32> {
        let area = self.get(id)?.area;
        self.get(area).filter(|a| a.kind == ObjectType::Area).map(|_| area)
    }

    /// [`World::object`], to change it.
    pub fn object_mut(&mut self, id: u32) -> Option<&mut Object> {
        self.get_mut(id).filter(|o| o.kind.is_object())
    }

    /// An object's tag set as `SetTag` (0x006693E0) sets it: taken out of the module's tag index
    /// and put back with the tag, so it is the latest of its tag (`register`).
    pub fn retag(&mut self, id: u32, tag: &str) {
        if let Some(o) = self.objects.get_mut(&id) {
            o.tag = tag.to_owned();
        }
        self.register(id);
    }

    /// An object given another id, as a load puts the hero and the party under the ids the save
    /// kept; the world's references to it follow. Meant for a world just made, before anything
    /// holds its old id.
    pub fn rekey(&mut self, old: u32, new: u32) {
        if old == new || new <= 1 || self.objects.contains_key(&new) {
            return;
        }
        let Some(mut o) = self.objects.remove(&old) else {
            return;
        };
        o.id = new;
        self.objects.insert(new, o);
        self.ids.reserve(new);
        self.slice.rekey(old, new);
        for slot in [&mut self.hero, &mut self.module, &mut self.party] {
            if *slot == old {
                *slot = new;
            }
        }
        let p = &mut self.party_state;
        for id in p
            .selection
            .iter_mut()
            .chain(p.non_party.iter_mut())
            .chain(p.joined.iter_mut())
        {
            if *id == old {
                *id = new;
            }
        }
        if p.leader == old {
            p.leader = new;
        }
    }

    /// Puts the first id pool's cursor to the save's, where the game numbered its last object (`IdPool::Load` 0x004D5CD0).
    pub fn number_from(&mut self, id: u32) {
        self.ids.load(0, id.saturating_sub(1));
    }

    /// The id pools' cursors as a save writes them (`WorldDatabase::WriteToSave` 0x004D5AD0), pools 0 to 2.
    pub fn id_cursors(&self) -> [u32; 3] {
        self.ids.cursors()
    }

    /// The save's id pool list (`WorldDatabase::WriteToSave` 0x004D5AD0): three entries, each a pool's number and its
    /// cursor, in the exe's order: pool 1, pool 0, pool 2.
    pub fn world_database_write_to_save(&self) -> [(u32, u32); 3] {
        self.ids.write_to_save()
    }

    /// A save's id pool put back (`WorldDatabase::ReadFromSave` 0x004D5D00).
    pub fn load_id_pool(&mut self, pool: u32, cursor: u32) {
        self.ids.load(pool, cursor);
    }

    /// Every plot's stored words by its key (its GUID, lowercase, or the name it was asked by), in the order the plots were
    /// made here and zero words included: what a save's plot manager keeps (`PlotManager::WriteToSave` 0x0075CE00 walks its list
    /// from the head and writes every entry; the exe's list is a hash map's, whose order nothing reads).
    pub fn plots_stored(&self) -> Vec<(String, [u32; 4])> {
        self.plots.entries.clone()
    }

    /// A plot's stored words as a save keeps them, by its GUID.
    pub fn restore_plot(&mut self, guid: &str, words: [u32; 4]) {
        self.set_plot_words(&guid.to_ascii_lowercase(), words);
    }

    /// How many events are waiting, and the events queued since: a load drops those its own
    /// restoring raised (the engine's restore sends none).
    pub fn queue_len(&self) -> usize {
        self.queue.len()
    }

    pub fn truncate_queue(&mut self, len: usize) {
        self.queue.truncate(len);
    }

    pub fn module(&self) -> u32 {
        self.module
    }

    pub fn hero(&self) -> u32 {
        self.hero
    }

    /// `CCObject::GetModelLodLevel` (0x00695DE0): the level its model is drawn at (the dword at model +0x150,
    /// [`World::model_levels`]), [`NO_MODEL_LEVEL`] for an object with no model (0x00695DE6).
    pub fn get_model_lod_level(&self, object: u32) -> i32 {
        self.model_levels.get(&object).copied().unwrap_or(NO_MODEL_LEVEL)
    }

    /// `CCObject::RestoreLodState` (0x006952C0), called by `Conversation::ReleaseLookAt` (0x007F2839): the object's kept levels
    /// set back and its keeping cleared ([`Object::restore_lod_state`]), and between the two the kept model level handed to
    /// slot 0x144 (CALL at 0x006952E0: `CCCreature::SetModelLodLevel` 0x0069F180 for a creature, which hands it to the model as
    /// a band, [`crate::rendering::lod_band::set_band`], as the band pass does). The model level comes back on the restored levels; an
    /// object with no model ([`World::model_levels`] without it) takes nothing (the null model at 0x00695E2B). A kept
    /// [`NO_MODEL_LEVEL`] is handed as no band: the model's choice reads it as band 0's row (`LodManager::LevelOrderRow`
    /// 0x00617024), as [`crate::rendering::model_node::lod_of_band`] reads no band.
    ///
    /// Left: slot 0x144 of an object that is not a creature (`CCObject::SetModelLodLevel` 0x00695E00, a bound placeable's),
    /// which sets its model's level with no AI level to choose. Paragon keeps no band for a placeable
    /// ([`crate::rendering::lod_band::set_band`] stores a creature's only, as in [`crate::world::objects::scene::active_changed`]) and draws its model at
    /// one level, so nothing would read it.
    pub fn restore_lod_state(&mut self, object: u32) {
        let Some(model_level) = self.get_mut(object).map(Object::restore_lod_state) else {
            return;
        };
        if self.model_levels.contains_key(&object) {
            let band = (model_level != NO_MODEL_LEVEL).then_some(model_level);
            crate::rendering::lod_band::set_band(self, object, band);
        }
    }

    /// Whether an object is a creature whose CharType is exactly 1 (`IsHero`, 0x00660A20: the byte +0x7D4 == 1; any
    /// other value, an object not a creature or none, false). The stored flag, not the controlled creature nor the
    /// party leader.
    pub fn is_hero(&self, o: u32) -> bool {
        self.get(o)
            .is_some_and(|o| o.kind == ObjectType::Creature && o.state.get(CHAR_TYPE) == Some(&1))
    }

    /// An object's place or facing set by a script: kept for the host (`placed`).
    pub(crate) fn place(&mut self, object: u32) {
        if self.objects.contains_key(&object) && !self.placed.contains(&object) {
            self.placed.push(object);
        }
        // CCObject::SetLocation (0x00696F90) runs UpdateAILevel.
        crate::ai::ai_level::update_ai_level(self, object);
        crate::world::objects::placeables::update_ai_level(self, object); // slot 0x154, 0x00697042
    }

    /// An object added to its area (the class's add-to-area, vtable +0xF8: a creature's 0x006B6BC0, a placeable's
    /// 0x00750B10, a trigger's 0x0079B6B0; DAOLib dev/LOAD_EVENTS.md "SPAWN at the first entry"): EVENT_TYPE_SPAWN (3)
    /// queued, its creator and target the object itself and no ints, when its first-entry flag ([`SPAWNED`]: +0xC54,
    /// +0x6D0, +0x500) is 0 and the event is not in its disabled set (0x00698490(3), +0x28C); the flag then set to 1 either
    /// way (0x006B6C87), before the object's SetLocation. Any other kind gets none.
    pub fn add_to_area(&mut self, object: u32) {
        let Some(o) = self.objects.get_mut(&object) else { return };
        if !matches!(
            o.kind,
            ObjectType::Creature | ObjectType::Placeable | ObjectType::Trigger
        ) {
            return;
        }
        let first = o.state.insert(SPAWNED, 1).unwrap_or(0) == 0;
        if first && !o.disabled_events.contains(&3) {
            let mut spawn = EventData::new(3);
            spawn.target = object;
            spawn.creator = object;
            let at = self.now;
            // AIMaster::AddEventDeltaTime(0, 0, self, self, 10, event): CALL 0x006B6C7F, 0x00750BB1, 0x0079B78D.
            self.queue_delayed(Queued {
                at,
                event: spawn,
                script: None,
            });
        }
    }

    /// An object restored from save data: its first-entry flag set (vtable +0x88 sets it to 1), so being added to its
    /// area sends no SPAWN (DAOLib dev/LOAD_EVENTS.md "Never resent").
    pub fn mark_spawned(&mut self, object: u32) {
        if let Some(o) = self.objects.get_mut(&object) {
            o.state.insert(SPAWNED, 1);
        }
    }

    pub fn party(&self) -> u32 {
        self.party
    }

    /// The object that holds a creature's backpack and purse: the party object for a member of the party
    /// pool (`CCParty`+0x20C, the one `Inventory` the creature's +0xBF0 is replaced with on joining the pool,
    /// 0x0063A020 to 0x006A8C10: DAOLib dev/script_commands/inventory.md), else the object itself (a
    /// creature outside the pool, a placeable, a store). The party's `inventory` is its backpack and plot
    /// items (a plot item's flag sends it to the `Inventory`'s +0x18 location; one list here, told apart by
    /// the flag), its state "money" the purse (+0x28, copper), its state `MAX_SLOTS` the backpack's +0x28.
    /// Equipment stays on each creature (+0xBE0).
    pub fn pack_of(&self, o: u32) -> u32 {
        if self.get(o).is_some_and(|c| c.kind == ObjectType::Creature)
            && crate::game::party::membership::in_pool(self, o)
        {
            self.party
        } else {
            o
        }
    }

    /// A creature's or the party's money in copper (the Inventory's purse, +0x28 -> +0x90): the party's for a pool
    /// member.
    pub fn money(&self, who: u32) -> i32 {
        self.get(self.pack_of(who))
            .and_then(|p| p.state.get(MONEY).copied())
            .unwrap_or(0)
    }

    /// The purse set as given (no clamp).
    pub fn set_money(&mut self, who: u32, coppers: i32) {
        let purse = self.pack_of(who);
        if let Some(p) = self.get_mut(purse) {
            p.state.insert(MONEY, coppers);
            // The attribute's change byte (+0x5C), set by every write, equal value or not.
            self.party_state.money_changed.insert(purse);
        }
    }

    /// The purse raised by `by` (lowered by a negative one): `Money::Add` (0x007C9FE0), a plain 32-bit sum with no clamp
    /// (`Money::Subtract` 0x007CA020 the same lowered). The denominations the interface shows are derived from the total
    /// ([`update_denominations`], 0x007C9F50).
    pub fn purse_add(&mut self, who: u32, by: i32) {
        self.set_money(who, self.money(who).wrapping_add(by));
    }

    /// The number the next join of a team takes: a team's list is in the order of its joins (`CCArea::AddObjectToTeam`
    /// 0x00687980 pushes at the back), which `GetTeam` answers; an object that never changed team keeps its place by id.
    pub fn next_team_seq(&self) -> i32 {
        self.ids()
            .into_iter()
            .filter_map(|id| self.get(id).and_then(|o| o.state.get("team_seq")).copied())
            .max()
            .map_or(1, |n| n + 1)
    }

    /// What an object's backpack holds, in order: the shared one for a pool member.
    pub fn backpack(&self, o: u32) -> &[u32] {
        self.get(self.pack_of(o)).map_or(&[], |p| &p.inventory)
    }

    /// A container's most slots as a load gives them (`ListItemLocation::LoadItemList` 0x007CA990 reads MaxItems, 16226, into the
    /// location's +0x28 before its list).
    pub fn set_max_slots(&mut self, o: u32, slots: i32) {
        if let Some(p) = self.get_mut(o) {
            p.state.insert(MAX_SLOTS, slots);
        }
    }

    /// The backpack's most slots (`GetMaxInventorySize`; the `ListItemLocation` constructor 0x007CAAE0
    /// gives 0x60 = 96, which a script's `SetMaxInventorySize` changes).
    pub fn max_slots(&self, o: u32) -> i32 {
        let Some(p) = self.get(self.pack_of(o)) else {
            return crate::game::items::loot::BACKPACK_MAX as i32;
        };
        // A store's template load sets its repository's limit to -1, unlimited (`Store::ReadFields` 0x007EBDD0, ITEMS.md).
        let default = if p.kind == ObjectType::Store {
            -1
        } else {
            crate::game::items::loot::BACKPACK_MAX as i32
        };
        p.state.get(MAX_SLOTS).copied().unwrap_or(default)
    }

    /// Whether an object's items are kept in an `Inventory` (a creature's, the party's: with the plot items' and the
    /// money's locations apart, and recipes) rather than a plain `ItemRepository` (a placeable's, a store's).
    pub fn is_inventory(&self, o: u32) -> bool {
        self.get(self.pack_of(o))
            .is_some_and(|p| matches!(p.kind, ObjectType::Creature | ObjectType::Party))
    }

    /// The entries of an object's backpack that count against the limit: an `Inventory` keeps plot items and copper in
    /// locations of their own (+0x18, +0x28), a repository has none.
    pub fn backpack_entries(&self, o: u32) -> usize {
        let inventory = self.is_inventory(o);
        self.backpack(o)
            .iter()
            .filter(|&&i| {
                !inventory
                    || self
                        .get(i)
                        .and_then(|o| o.item.as_ref())
                        .is_some_and(|i| !i.plot && i.base_item != crate::game::items::loot::COPPER)
            })
            .count()
    }

    /// Who an inventory's events (INVENTORY_ADDED, INVENTORY_REMOVED) go to. An object's own inventory:
    /// the object. The party's shared one (CCParty+0x20C, every pool member's +0xBF0): the party object
    /// first, then the main controlled creature, never the creature that took or gave (the backpack's
    /// owner id at +4 is the party's; its possessor callbacks 0x006313A0 / 0x00631470 raise the event to
    /// the party by 0x00763390, then to GetMainControlled 0x005D5CA0 by 0x00763100, unless the global
    /// flag 2 is set, as a pool join's move sets it; lib-agent-2's reading, 2026-10-19,
    /// lib-agent-2-pinv-events.md). So player_core's ADDED handler, the one that sends
    /// CAMPAIGN_ITEM_ACQUIRED, runs on whoever is controlled.
    pub fn inventory_recipients(&self, o: u32) -> Vec<u32> {
        let holder = self.pack_of(o);
        if holder != self.party {
            return vec![holder];
        }
        let mut to = vec![self.party];
        let controlled = crate::game::party::selection::controlled(self);
        if self.get(controlled).is_some() && controlled != self.party {
            to.push(controlled);
        }
        to
    }

    /// `CCObject::SetEventEnabled` (0x00698C00, EnablevEvent's body): the event type is put in the object's switched-off set
    /// (+0x28C, a set insert, 0x00600E40) when `enable` is false and taken out of it (0x006010C0) when true; no range check
    /// on the type, nothing for an object that is not there. The set starts empty, so every event passes until a script
    /// switches one off ([`Object::disabled_events`], read at each delivery by `CCObject::HandleEvent`'s gate 0x00698490).
    pub fn set_event_enabled(&mut self, object: u32, kind: i32, enable: bool) {
        if let Some(o) = self.get_mut(object) {
            if enable {
                o.disabled_events.remove(&kind);
            } else {
                o.disabled_events.insert(kind);
            }
        }
    }

    /// An object listens to another's events of a type (RegisterEventListener): appended, with no
    /// check for one already there, so registering twice hears twice (0x0069B270, DAOLib
    /// dev/script_commands/events.md). The exe keeps one record per type in the target (`FindEventEntry` 0x00697350, sorted
    /// by type) with the listeners' ids in order; one list of (target, listener, type) in registration order is the same
    /// delivery order.
    pub fn listen(&mut self, target: u32, listener: u32, kind: i32) {
        self.listeners.push((target, listener, kind));
    }

    /// Every registration of the listener for the type taken off (`CCObject::UnregisterEventListener` 0x006983A0: the type's
    /// record found by `FindEventEntry` 0x00697350 and every copy of the id removed from it; no record or no such listener
    /// does nothing, and an emptied record stays, which a flat list does not need).
    pub fn unlisten(&mut self, target: u32, listener: u32, kind: i32) {
        self.listeners.retain(|l| *l != (target, listener, kind));
    }

    /// Who listens to a target's events of a type.
    pub fn listeners_of(&self, target: u32, kind: i32) -> Vec<u32> {
        self.listeners
            .iter()
            .filter(|(t, _, k)| *t == target && *k == kind)
            .map(|(_, l, _)| *l)
            .collect()
    }

    /// Whether a plot's stored flag is set as kept here (plots by GUID, without case), without
    /// its file's state or its script: `Functions::plot_flag` is the engine's read.
    pub fn plot_flag(&self, plot: &str, flag: i32) -> bool {
        self.plots
            .get(&plot.to_ascii_lowercase())
            .is_some_and(|w| crate::world::plots::stored(&w, flag))
    }

    /// A plot's stored words by its key (plots.rs), `file`'s where none are kept yet.
    pub fn plot_words(&self, key: &str, file: [u32; 4]) -> [u32; 4] {
        self.plots.get(key).unwrap_or(file)
    }

    pub(crate) fn set_plot_words(&mut self, key: &str, words: [u32; 4]) {
        *self.plots.entry(key) = words;
    }

    /// Whether two groups are hostile (`GetGroupHostility`, 0x0064B9A0: DAOLib
    /// dev/script_commands/reaction.md): as scripts set them; a group never to itself. The exe's
    /// matrix starts empty and module_core's MODULE_LOAD makes GROUP_HOSTILE (1) hostile to the
    /// player's (0) and to GROUP_FRIENDLY (2); those two pairs are hostile here until a script
    /// says otherwise, so a world with no module loaded has them too.
    pub fn hostile(&self, a: i32, b: i32) -> bool {
        let key = (a.min(b), a.max(b));
        a != b
            && self
                .hostile
                .get(&key)
                .copied()
                .unwrap_or(key == (0, 1) || key == (1, 2))
    }

    /// The groups a script has set hostile to one another or not (`SetGroupHostility`), each the higher of its pair, in
    /// order, for a save to write: an original's keeps a row for a group with the lower groups it is hostile to (issue
    /// #186: the Wilds' darkspawn, group 18; #373: a file lists 0, 1, 2 and the higher member of each pair set). The table
    /// holds one row a group, in the order `AIMaster::FindOrCreateHostilityRow` (0x0064BF00) files a new one: a binary search
    /// of the groups as unsigned (JNC/JBE at 0x0064BFD6 and 0x0064BFDC), the row pushed after the last (0x0064C00A) or
    /// inserted before the first greater one (0x0064C041), so a negative group sorts after every other.
    pub fn groups_set(&self) -> Vec<i32> {
        let mut groups: Vec<i32> = self.hostile.keys().map(|(_, b)| *b).collect();
        groups.sort_unstable_by_key(|&g| g as u32);
        groups.dedup();
        groups
    }

    /// The groups' hostilities as the save keeps them (SavegameGroupList): the first nine and every group a script has set
    /// (`SetGroupHostility`), each with the groups it is hostile to. The matrix is over all groups, not the first nine: the
    /// Wilds' darkspawn (group 18) were not hostile to the party after a load (#186). The list is `GroupHostility::Save` 0x0064C260
    /// (a template of `HostilityRow::DefineSaveStruct` 0x0064BDA0, fields 0x4043 and 0x4044, under 0x4042). One row is the engine's `HostilityRow::Save`
    /// (0x0064B690: the group as 0x4043, the groups it lists as the list 0x4044), here in the model the writers lay over their
    /// format.
    pub fn saved_hostility_rows(&self) -> Vec<(i32, Vec<i32>)> {
        let mut ids: Vec<i32> = vec![0, 1, 2];
        ids.extend(self.groups_set());
        ids.sort_unstable_by_key(|&g| g as u32); // the table's order (`FindOrCreateHostilityRow` 0x0064BF00)
        ids.dedup();
        // A row holds the lower groups a group is hostile to, as an original's does (group 1: [0], 2: [1], 15: [0, 2, 9]):
        // `SetGroupHostility` (0x0064C060) files a pair in the row of the higher group, made at the first set of it whether hostile
        // or not (`FindOrCreateHostilityRow` 0x0064BF00), and the load reads only that row (`World::restore_hostility`). A new
        // matrix starts with group 0's row, empty (`AIMaster::InitHostilityTable` 0x0064BDE0).
        ids.iter()
            .map(|&a| (a, (0..a).filter(|b| self.hostile(a, *b)).collect()))
            .collect()
    }

    /// The module made under the save's campaign id: `CCModule::CCModule` (0x00604410), with a save game whose campaign struct
    /// is there (0x0060472D not taken), reads the struct's ObjectID (field 23, `GetRawDword`) and sets the module's id to it
    /// through the attribute's slot 0x54 (0x0060478C) before `AddObject` registers it (CALL 0x0060477E). The save's writer
    /// keeps the module's id there (`capture`), so a game saved and loaded keeps its module's id.
    pub fn restore_module_id(&mut self, campaign_id: u32) {
        let module = self.module();
        self.rekey(module, campaign_id); // 0x0060478C
    }

    /// Sets two groups hostile or not (`SetGroupHostility`); a group with itself is left be. The exe keeps a sorted row of the
    /// lower groups per group: `HostilityRow::FindGroupIndex` 0x0064B5B0 is a binary search of it and `RemoveHostileGroup`
    /// 0x0064BB10 (a not-hostile set, 0x0064C0DA) takes a group out; the map's insert of `false` and `true` is the same answer.
    pub fn set_hostile(&mut self, a: i32, b: i32, hostile: bool) {
        if a != b {
            self.hostile.insert((a.min(b), a.max(b)), hostile);
        }
    }

    /// The matrix a save keeps (`GroupHostility::Load` 0x0064C310, each row by `HostilityRow::Load` 0x0064BD20: the group raw
    /// from 0x4043, then every element of the list 0x4044 by `AddHostileGroup`): emptied (`AIMaster::ClearHostility` 0x0064BE80),
    /// then made of the saved rows alone, each a group (16451) and the groups listed hostile to it (16452, each by
    /// `HostilityRow::AddHostileGroup` 0x0064BC00). The engine asks the row of the higher group whether it lists the lower
    /// (`AIMaster::IsCreatureHostileToGroup` 0x0064B9E0, `HostilityRow::IsHostileTo` 0x0064B810), so a row's listing of a
    /// higher group is never consulted, and no pair the rows do not hold is hostile after the load, the new matrix's two
    /// pairs (`hostile`) included. Every saved row becomes a row of the table (a new `HostilityRow` pushed for each element,
    /// 0x0064C3AA), one holding no group too, so a game loaded and saved again keeps it: the group paired with itself, which
    /// `hostile` never answers, files the row (`groups_set`).
    pub fn restore_hostility(&mut self, rows: &[(i32, Vec<i32>)]) {
        self.hostile.clear();
        for key in [(0, 1), (1, 2)] {
            self.hostile.insert(key, false);
        }
        for (group, listed) in rows {
            self.hostile.insert((*group, *group), false); // 0x0064C3AA
            for &lower in listed.iter().filter(|&&l| l < *group) {
                self.hostile.insert((lower, *group), true);
            }
        }
    }

    /// Sets a plot's stored flag as kept here, without its file's state or its script:
    /// `Functions::set_plot_flag` is the engine's write.
    pub fn set_plot_flag(&mut self, plot: &str, flag: i32, set: bool) {
        let words = self.plots.entry(&plot.to_ascii_lowercase());
        if (0..crate::world::plots::FIRST_DEFINED).contains(&flag) {
            let bit = 1u32 << (flag % 32);
            let word = &mut words[(flag / 32) as usize];
            *word = if set { *word | bit } else { *word & !bit };
        }
    }

    /// Every object's id, in ascending order: the objects are kept in an ordered map, so every pass over them takes the
    /// same order each run.
    pub fn ids(&self) -> Vec<u32> {
        self.objects.keys().copied().collect()
    }

    /// Every object's id in the order the world's pass updates them (`World_Update` 0x0064B010): the creatures the AIMaster's
    /// time slice ran this frame first, in the order it ran them (level 4, the controlled creature, then 3, the party, then
    /// 2 to 0, each level round-robin from its cursor), then the rest by id: the order in which a host with no loop of its own
    /// (a test, `World::advance_step`) takes the parts of the creatures' updates. The game's host runs each creature's update
    /// whole at its turn instead (`crate::world_update`).
    pub fn update_order(&self) -> Vec<u32> {
        let ran = self.slice.order();
        let mut out: Vec<u32> = ran.iter().copied().filter(|id| self.objects.contains_key(id)).collect();
        let seen: HashSet<u32> = out.iter().copied().collect();
        out.extend(self.ids().into_iter().filter(|id| !seen.contains(id)));
        out
    }

    /// Whether the creature is frozen by a conversation: `CCCreature::Update` returns at its head for it
    /// (`GameModeDialog::IsParticipant`, 0x006BE500-0x006BE51C), before its `ObjectTimer` is read, so its clocks stand
    /// until the first update after, which is given all the time since. The one question every timer gate asks.
    pub fn is_frozen(&self, id: u32) -> bool {
        self.frozen.contains(&id)
    }

    /// The creature's movement controller's byte +0x75 (`MovementController::IsMoving` 0x00A630E0 tests it first, 0x00A630E0):
    /// set but between a bind and its release ([`World::movement_off`]).
    pub fn movement_enabled(&self, id: u32) -> bool {
        !self.movement_off.contains(&id)
    }

    /// The seconds the creature's client update (slot 0x160, `CCCreature::UpdateClient` 0x006BD4D0) runs with this frame:
    /// none for an object off `ClientAIMaster`'s list (out of the scene once its fade-out ended, `UpdateFade` 0x00695A90) or
    /// throttled (`ThrottleUpdate` 0x006A5200). Its movement, blocked timers, cooldowns, tilt, look-at and the shown corpse's
    /// decay run only then.
    /// `ClientAIMaster::Update` runs only where `GameModeController::Update` (0x00641F90) runs the world (the mode's slot +0x48),
    /// and while paused only its paused branch (`UpdateObjectsPaused` 0x0064A100, no slot 0x160).
    pub fn client_secs(&self, id: u32, frame_secs: f32) -> Option<f32> {
        if !self.interface.game_mode.runs_world() || self.held || self.paused {
            return None;
        }
        let listed = self.objects.get(&id).is_some_and(|o| o.scene.listed());
        self.slice.client_secs(id, listed, frame_secs)
    }

    pub fn get(&self, id: u32) -> Option<&Object> {
        self.objects.get(&id)
    }

    pub fn get_mut(&mut self, id: u32) -> Option<&mut Object> {
        self.objects.get_mut(&id)
    }

    /// Keeps an engine structure and returns its handle (never 0, the null handle).
    pub fn keep(&mut self, data: EngineData) -> u64 {
        let id = self.next_engine;
        self.next_engine += 1;
        self.engines.insert(id, data);
        id
    }

    /// A new command's own id, its sequence number (`Command::SetSequence` 0x00742080, the command's word +0):
    /// `CommandPool::New` (0x007468C0). The handler's word (+0x48) is the next number to give. A non-zero one is
    /// given and the word goes up by one, wrapping past 65535 to 0 (`ADD EAX, 0x1` and the word store at 0x007468D9).
    /// A word of 0 (`JBE` at 0x007468D4) is set to 1 and 1 is given (0x007468EA), so the word stays 1 and the next
    /// command gets 1 again. A command never gets 0, the null command's.
    pub(crate) fn next_command_id(&mut self) -> u64 {
        let sequence = self.next_command;
        if sequence != 0 {
            self.next_command = sequence.wrapping_add(1);
            u64::from(sequence)
        } else {
            self.next_command = 1;
            1
        }
    }

    pub fn engine(&self, id: u64) -> Option<&EngineData> {
        self.engines.get(&id)
    }

    /// A switch of the game mode, as the engine's mode controller makes it (0x00641D30, lib-agent-2's
    /// reading): the new mode set, then `EVENT_TYPE_GAMEMODE_CHANGE` (60) to the module, creator
    /// and object 0 the module, int 0 the new mode and int 1 the old; from every switch, a script's
    /// `SetGameMode` (unforced) and the engine's own for conversations and cutscenes (forced). A
    /// request for the mode already set and not forced is dropped: no switch, no event. The engine
    /// delivers the event at once; here it is queued due now, run in the same frame's dispatch.
    /// `module_core` sets each party member's combat state from it (`SetCombatStateParty`).
    /// The loading mode (GM_LOADING, 9) entered for a request of `kind` (2 a saved game's load, 7 an area transition, 8 a
    /// new game: `GameModeLoadingData`, DAOLib dev/LOAD_EVENTS.md "A request's kind"), which is also the state the mode
    /// runs in; forced, as the host's loads enter it.
    pub fn begin_loading(&mut self, kind: i32) {
        // Every kind a host load begins with runs no fade (`LoadKind::begins_fade`), so nothing is due here; the kind's case
        // begins the loading state.
        self.set_load_kind(kind);
        // The host's load is made at once, whatever the mode, and what waited on a cut goes with it; the engine's request for
        // 9 would wait for a cut's end on the stack like any other (`Self::switch_mode`), which no host load here does.
        self.interface.mode_requests.clear();
        self.conversation = None;
        self.conversation_taken = false;
        self.cutscenes_asked.clear();
        self.switch_game_mode(GameMode::Loading, true);
    }

    /// `GameModeLoading::SetLoadKind` (0x006C63F0): the kind kept (`GameModeLoadingData` +0, the store at 0x006C63F8), and of its
    /// case what the rules hold: whether it called `UseWorldMapAsScreen` (0x006C6060; the kinds 4, 5 and 7, CALLs 0x006C647A,
    /// 0x006C64AC and 0x006C64CF) or set a screen of its own (2, 3 and 8), kept as [`crate::gui::Interface::loading_world_map_asked`]
    /// for the host's load screen; the area load steps' kind (6) and the kinds no case takes leave it. Every case but 0, 1 and
    /// 6 begins the loading state (`GameModeLoadingState::Begin` 0x006C50B0, [`Self::game_mode_loading_state_begin`]); the
    /// screens (`SetScreen` 0x006C5FE0) are the host's, and so is each routine's first phase, which the kinds 2, 3, 4, 5
    /// and 8 set to 1 in the state (+0x64 `SetDword_0x64` 0x00537F80, +0x70 0x0089AFA0, +0x6C 0x0089AF90): the host runs
    /// the routines' phases.
    ///
    /// Answers whether the case ran `GameModeLoading::BeginFade` (0x006C60F0, the CALL at 0x006C64C4, [`crate::gui::mode_effects::LoadKind::begins_fade`]),
    /// whose camera work is [`crate::camera::Camera::begin_fade`], which the host calls: the explore controller
    /// (`CClientExoApp`+0x114, its +0x60) given the controlled creature (`CameraControllerBase::SetTarget` 0x007EE840 with
    /// `GetControlledCreatureId` 0x005D5CA0; nothing where it has that one already), its reset byte +0x25 set and its slot
    /// +0x14 called (`SyncZoomToScene` 0x0076FD70), then its slot +0x1C (`CameraControllerExplore::Update` 0x007714B0) and
    /// `CameraRig::Update` (0x006C4C60) each given one step of 65505 s (the float at 0x00B07ECC), so the camera lands
    /// behind the creature at once. The fade's rest is not here: the creature's room
    /// (`CCObject::UpdateRoom` 0x00695D70) is the host's every frame (movement/ground.rs), and so is the area's focus object
    /// (`CCArea::SetFocusObject` 0x0067F5C0 with the creature's room +0x41C, the CALL at 0x006C616D): the host takes the
    /// controlled creature's room as the scene's focus each frame (light.rs). The tail jump at 0x006C6188 through the GUI
    /// system's (`CClientExoApp`+0x158, `DragonAgeGUISystem`, vtable 0x00B03504) slot +0x130 lands on `Stub::NoOp`
    /// (0x005BDCF0): it does nothing.
    ///
    /// Left: `SetFocusObject`'s `SelectFrameBufferEffects` (0x0067E350), which eases to the room's own frame-effect list
    /// (`CRoom` +0x260) where it has entries: no room's own list is read yet (0x0067F5C0 has no port).
    pub fn set_load_kind(&mut self, kind: i32) -> bool {
        use crate::gui::mode_effects::LoadKind;
        self.interface.loading_kind = kind;
        let Some(load_kind) = LoadKind::from_i32(kind) else {
            // The kinds 0 and 1 end the load: the state's active byte cleared (0x006C64EB), so `IsFinished` answers true.
            if LoadKind::ends_load(kind) {
                self.interface.loading.active = false;
            }
            return false;
        };
        if load_kind.begins_fade() {
            return true;
        }
        self.interface.loading_world_map_asked = LoadKind::uses_world_map_as_screen(kind);
        self.game_mode_loading_state_begin();
        false
    }

    /// `GameModeLoadingState::Begin` (0x006C50B0): the state's active byte (+4) set, which `IsFinished` (0x006C51E0) answers
    /// by, and its fields cleared, of which the error code (+0) is a rule's here. It returns at once, changing nothing, where
    /// the active byte is already set (0x006C50B9), so a begin during a load keeps its fields. The interruptible and LOD bytes
    /// are the mode's (`GameModeLoading` +0xC4, +0xC7), not the state's: the mode's enter clears them.
    fn game_mode_loading_state_begin(&mut self) {
        if !self.interface.loading.active {
            self.interface.loading.active = true; // MOV byte ptr [ESI + 0x4], 0x1 at 0x006C50EC
            self.interface.loading_error = 0; // MOV dword ptr [ESI], EBX at 0x006C50C3
        }
    }

    /// `GameModeLoading::FailLoad` (0x006C5A60): a load failed with `code` (the game load's, the area list swap's and the
    /// area transition's routines call it). The box's string is chosen from the kind the mode runs (its slot +0x34,
    /// `GetLoadKind`, read at 0x006C5AA1 before the kind is cleared) and the code
    /// ([`crate::interface::mode_effects::fail_load`]); the code is stored as the state's error (0x006C5B3D); the kind is set
    /// to 0 through slot +0x38 (`SetLoadKind` at 0x006C5B49), which ends the load, so the controller's next update takes
    /// what waits ([`crate::gui::Interface::takes_request_now`]); and GM_PREGAME (8) is filed unforced (`SetGameMode(8, 0, data)`
    /// at 0x006C5BD5) with a `GameModePregameData` of scene -1 (0x006C5BC0) and the box, or none where no string applies
    /// (0x006C5BC3), which the pregame mode shows as it is entered ([`crate::gui::Interface::pregame_popup`]). Nothing switches in
    /// the call. Answers the failure, whose reason the exe only assigns to a local string it then destroys (0x006C5B22,
    /// 0x006C5BE2): the host may log it.
    ///
    /// The host's: `CClientExoApp::UnloadModule` (0x005D6A50 at 0x006C5B2D) and `DeleteSaveGame` (0x005D4810 at
    /// 0x006C5B38) are made by its start-over when it sees the pregame mode entered from the game (the world made again,
    /// its loaded save let go). That start-over makes a new world, and the start menu's host shows no script-side box, so
    /// the failure's box is asked for here and not yet seen there.
    pub fn fail_load(&mut self, code: i32) -> crate::gui::mode_effects::LoadFailure {
        let failure = crate::gui::mode_effects::fail_load(self.interface.loading_kind, code);
        self.interface.loading_error = code; // MOV dword ptr [EBP], EBX at 0x006C5B3D
        self.set_load_kind(0); // slot +0x38 with 0, the CALL at 0x006C5B49
        self.interface.pregame_scene = -1; // the data's +4, 0x006C5BC0
        self.interface.pregame_popup = failure.popup(); // the data's +8, 0x006C5BC3
        self.interface.set_game_mode(GameMode::Pregame, false); // CALL 0x005D5E90 at 0x006C5BD5
        failure
    }

    /// `CClientExoApp::UnloadModule` (0x005D6A50): the module let go, with everything that is its own. `made` is the world
    /// of the module that comes next (a save's, or a new game's under the start menu), which stands in this one's place:
    /// a world here is one module's, so the exe's deletions are this world dropped whole. That is the module and its
    /// objects (the scalar deleting destructor at 0x005D6A78, the id set to -1 at 0x005D6A80); every event waiting
    /// (`AIMaster::ClearEvents` 0x0064AC80 at 0x005D6A8A empties the list at +0x64, so none of the old module's is
    /// delivered in the next); the groups' hostility (`GroupHostility` deleted, +0x1B0 nulled, 0x005D6AB4 to 0x005D6AC4);
    /// and the GUI's highlights (the GUI system's slot 0x28, `DragonAgeGUISystem::Unload` 0x0060EBD0 at 0x005D6A6E:
    /// `SetAllGuiHighlights(false)` 0x0060EAE0, scene 0x29 of the HUD closed). What is the process's and not the module's
    /// is carried into `made`: the random streams, which no code of the unload touches, and the achievements, the online
    /// features' records (`EclipseGame`'s, not the app's module).
    ///
    /// The host's: the loaded save (+0x14C), deleted unless the loading mode is loading a saved game (`GetLoadingData`
    /// 0x005D5EA0 and its byte +0x68, 0x005D6ACE to 0x005D6B00), which is its `LoadedGame`, replaced by a load and removed by
    /// the start-over; what is shown of the old module, which it despawns.
    ///
    /// Left: the return where there is no module (`GetModule` 0x005D4FC0 null, `JZ` at 0x005D6A5D): a world here always has
    /// its module, and the host unloads only from a game (a load, the way back to the start menu). `ClearEvents` delivers
    /// the destroy events (kind 0xB, `ProcessEvent` 0x0064A8C0 at 0x0064ACB0) where it frees the rest: they destroy objects
    /// that outlived the module's destructor, and none outlives this world. The files and caches let go, which Paragon
    /// reads through the install's index and keeps none of per module: the rim tree (`RIMTreeManager::Clear` 0x00A59C50),
    /// `UnloadModuleResources` (0x005D5290: `moduleglobal.rim`, `extradesignerscripts.rim`, the module's talk table), the
    /// GUI's cached scenes (`UncacheAllScenes` 0x005241A0), the ability chains' cache (`AbilityChains::Clear` 0x0062DA80:
    /// each answer here is made from the data) and the animation cache (`AnimationManager::FlushCache` 0x0080E2E0, slot
    /// 0x54 at 0x005D6B1B). The time-in-modes telemetry (`SendTimeInModesTelemetry` 0x00694390): no online service.
    pub fn unload_module(&mut self, made: World) {
        let gone = std::mem::replace(self, made);
        self.random = gone.random;
        let records = gone.interface;
        self.interface.achievements = records.achievements;
        self.interface.achievement_names = records.achievement_names;
        self.interface.achievement_counts = records.achievement_counts;
    }

    /// `GameModeLoading::UpdateAreaTransition` (0x006C7380), the routine of the area transition's kind (7): nothing where the
    /// load has failed already (the state's error, +0, nonzero: `JNZ` at 0x006C738C); a load failed with
    /// [`FAIL_LOAD_AREA`](crate::interface::mode_effects::FAIL_LOAD_AREA) where the request names no area (its tag's length,
    /// +0xE8, zero: `JZ` at 0x006C7395, `FailLoad` at 0x006C73B8); else `read_arrival_point` runs (`ReadArrivalPoint`
    /// 0x006C7080, CALL at 0x006C73A0), which sets the next kind itself where it finds the arrival and answers whether it did,
    /// and where it set none the kind becomes [`LOAD_KIND_NO_ARRIVAL`](crate::interface::mode_effects::LOAD_KIND_NO_ARRIVAL)
    /// through slot +0x38 (`SetLoadKind`, 0x006C73B2), which ends the load. Answers the failure where the load failed here.
    ///
    /// Left to the host: the requests `ReadArrivalPoint` answers false for (the area the party is in, 0x006C7246; an area
    /// the module has no row for, 0x006C7112) the app's transition drops before it enters the loading mode
    /// ([`crate::world::transition::is_current_area`], or the area's file failing to open), so its call always finds the arrival and the
    /// kind 1 is set by no host call: the mode is not entered and left about such a request as the exe's is.
    pub fn update_area_transition(
        &mut self,
        area: &str,
        read_arrival_point: impl FnOnce(&mut Self) -> bool,
    ) -> Option<crate::gui::mode_effects::LoadFailure> {
        use crate::gui::mode_effects::{FAIL_LOAD_AREA, LOAD_KIND_NO_ARRIVAL};
        if self.interface.loading_error != 0 {
            return None;
        }
        if area.is_empty() {
            return Some(self.fail_load(FAIL_LOAD_AREA));
        }
        if !read_arrival_point(self) {
            self.set_load_kind(LOAD_KIND_NO_ARRIVAL);
        }
        None
    }

    /// `GameModeLoading::UpdateAreaListSwap` (0x006C8800), the routine of the area list swap's kind (4), step 1: the world's
    /// part once the party has left its area (`RemovePartyFromArea` 0x006C8720 and `AIMaster::Update` 0x0064AF00 at
    /// 0x006C8AF0..0x006C8B06, [`crate::vm::events::controlled_exits_area`]): the game paused (`SetPaused(1, 0)`, the CALL at
    /// 0x006C8B15) for the swap's steps. The host makes the routine's steps at once: the list left written and let go (steps 3
    /// to 5), the new list read and its areas loaded (6 to 9), the arrival area switched to and its objects restored (0xA,
    /// 0xB), the party placed (0xD), then [`Self::update_area_list_swap_end`]. Step 1 also logs, sends the online telemetry
    /// (0x006C88FF..0x006C8ACB) and tells the GUI the load began (`NotifyGuiLoadStarted` 0x006C5EC0); step 2 resets the
    /// graphics device (slot +0xF0, 0x006C8B3F), step 7 and 8 set and update the resource tree (0x006C8C87..0x006C8D3C):
    /// none of them a rule of the world's.
    pub fn update_area_list_swap_begin(&mut self) {
        self.set_paused(true); // CALL 0x005D6740 at 0x006C8B15
    }

    /// `GameModeLoading::UpdateAreaListSwap` (0x006C8800), steps 0xD and 0xE, once `PlaceParty` (0x006C73C0, the CALL at
    /// 0x006C8E18) has placed the party: step 0xD goes straight on to 0xE (0x006C8E1D), so unlike the light loading
    /// (0x006C8650) the swap leaves the loading mode's LOD gate as the mode's enter cleared it, until the area's load steps
    /// set it (0x006C9199); step 0xE unpauses the game (`SetPaused(0, 0)`, the CALL at 0x006C8E30), which a training mode
    /// refuses as it refuses every unpause ([`Self::set_paused`]). Answers whether the game is paused after it, for the host's
    /// clock. The kind then becomes the area's load steps (`SetLoadKind(6)` through slot +0x38 at 0x006C8E57), which the host
    /// sets as it queues those steps ([`Self::begin_area_load_steps`]); the resource tree's name cleared (0x006C8E40) is the
    /// host's.
    pub fn update_area_list_swap_end(&mut self) -> bool {
        self.set_paused(false); // CALL 0x005D6740 at 0x006C8E30
        self.paused()
    }

    /// A load's routine has ended and the area's load steps (`GameModeLoading::AreaLoadSteps` 0x006C8EF0) follow: the routine
    /// sets the kind 6 through the mode's slot +0x38 (`SetLoadKind`) as its last work, a game load's last phase at 0x006C8328
    /// ([`LoadPhase::Finish`](crate::interface::mode_effects::LoadPhase)), the light loading's at 0x006C868D and the area list
    /// swap's at 0x006C8E57. The host makes the routines' work at once and then queues the steps' events, so it calls this
    /// before them. Only the loading mode sets a kind: an area shown with no load (a level from the command line) has none.
    /// Answers whether `BeginFade`'s camera work is due ([`Self::set_load_kind`]).
    pub fn begin_area_load_steps(&mut self) -> bool {
        use crate::gui::mode_effects::LoadKind;
        self.interface.game_mode == GameMode::Loading && self.set_load_kind(LoadKind::AreaLoadSteps as i32)
    }

    /// The loading mode's LOD gate set (`GameModeLoading` +0x14B := 1): by the load's worker (0x006C65C6), by the light loading
    /// once the party is placed (0x006C8650) and by the area load's steps while its chunks are pending (0x006C9199). Only the
    /// loading mode's enter clears it, so a set made in another mode stays until the next load.
    pub fn set_loading_lod(&mut self) {
        self.interface.loading_lod = true;
    }

    /// Whether the current mode's frame tail runs `LodManager::Update` ([`GameMode::should_update_lod`]), the loading mode's
    /// gate being [`Interface::loading_lod`].
    pub fn should_update_lod(&self, movie_playing: bool) -> bool {
        self.interface
            .game_mode
            .should_update_lod(movie_playing, self.interface.loading_lod)
    }

    pub fn switch_mode(&mut self, mode: GameMode, force: bool) {
        // -1 (GM_INVALID) asks for no mode: it goes straight to the base slot's store (0x0064165A), replacing a waiting base
        // request, and switches nothing (DAOLib dev/script_commands/game_modes.md, 5a934ff).
        if mode == GameMode::Invalid {
            self.interface.base_mode = mode;
            return;
        }
        // A base mode whose +0x68 byte is set (combat, dead; the others are no base mode or leave saving on) turns saving off when it is asked for, even if it only waits in the
        // base slot (0x006416B6: SaveLoadProxy+0x58 := 0, then PublishSavingEnabled 0x006CB6F0 at 0x006416C4), so a full-screen
        // screen's flag goes off at once; the other modes' flag is set on their enter (`Self::switch_game_mode_with`).
        if matches!(mode, GameMode::Combat | GameMode::Dead) {
            self.interface.saving_flag = false;
        }
        // A script's cutscene takes no request while it plays (GameModeCutscene, vftable 0x00B0E76C: slot 10, base mode, and
        // slot 12, interruptible, are the false stub 0x005C5E80; slot 11, finished, 0x006922D0 reads +0xCC, set only when the
        // player's update ends, 0x00691F40; DAOLib dev/CUTSCENES.md "Who takes it"). A stack mode's request (a conversation,
        // a screen, a movie) waits on the controller's stack, first in first out; a base mode's is filed in the base slot and
        // waits there. The cut's end is the host's: its forced base request (cutscene.rs) stands for the controller's take once
        // +0xCC is set, which takes the stack first and the standing base slot only when the stack is empty, not the mode the
        // host names (`Self::leave_cutscene`).
        // A second cut's request waits as any other does (C5): it is taken at the first cut's end, not switched to now.
        // GameModeMovie (vftable 0x00B11604: slot 10 and slot 12 the false stub 0x005C5E80, slot 11 `IsFinished` 0x006DC3A0,
        // +0x84 clear) takes none either while its queue plays; its end is the host's (`Self::leave_movie`).
        if matches!(self.interface.game_mode, GameMode::Cutscene | GameMode::Movie) {
            if !mode.is_base() {
                self.request(mode, force);
                return;
            }
            if !force {
                self.interface.base_mode = mode;
            } else if self.interface.game_mode == GameMode::Cutscene {
                self.leave_cutscene();
            } else {
                self.leave_movie();
            }
            return;
        }
        // The loading mode takes none until its load is finished (`Self::mode_request_waits`): a stack mode's request waits on the
        // controller's stack, a base mode's in the base slot, and the host's forced base request is the load's end, the take
        // (the take, `Self::take_mode_request`) with it.
        let waits = self.interface.game_mode == GameMode::Loading && self.mode_request_waits(mode); // slot 11, 12 calls 0x00640C9C, 0x00640CAA
        if waits {
            if !mode.is_base() {
                self.request(mode, force); // `InsertRequest`, CALL 0x006415B6
            } else {
                self.interface.base_mode = mode;
                if force {
                    // The load over (the state's active byte cleared, so `IsFinished` 0x006C51E0 answers true): the controller's take,
                    // the stack first, so a conversation or a cut asked during the load follows it directly, else the base slot.
                    self.interface.loading.active = false;
                    self.take_mode_request(); // `TakeRequest`, CALL 0x00641D89 of `SwitchMode`
                }
            }
            return;
        }
        // A conversation takes no request either until it is over (GameModeDialog, vftable 0x00B0E3DC: slot 10, base mode,
        // and slot 12, interruptible, are the false stub 0x005C5E80; slot 11, finished, 0x00561A60 reads +0x2BC, set by the
        // mode's slots 5 and 6 and by 0x0068D810 and 0x0068F640 as the conversation ends, cleared in 0x006913E0; checked
        // by lib-agent-2, DAOLib dev/TURN_BASED.md). `GameModeController::SetGameMode` (0x006414A0) never switches: a stack
        // mode's request goes on the stack (0x00641220, at the front), a base mode's into the base slot, and the controller's
        // take (0x00640C60) waits for the finished flag. So ShowStartMenu's unforced request for GM_PREGAME (8, a stack
        // mode: GameModePregame vftable 0x00B06CE4, slot 10 false, slot 12 true) made in the epilogue's last reply is taken
        // at the conversation's end, before the base slot (#251). Every mode waits so, a cutscene (LoadCutscene's forced 5:
        // the force only escapes the take's same-mode drop) and a conversation (4) among them. The end is the host's: its
        // forced base request stands for the take once +0x2BC is set (`Self::leave_dialogue`).
        if self.interface.game_mode == GameMode::Dialog {
            if !mode.is_base() {
                self.request(mode, force);
            } else if force {
                self.leave_dialogue();
            } else {
                self.interface.base_mode = mode;
            }
            return;
        }
        // A base mode is filed in the controller's base slot (+0x8C), where it stays as the standing base. Under
        // GameModeGUI (a stack mode, not finished, which a base request does not interrupt: slot 11 and 12, 0x00718730,
        // 0x00718740) it waits there until the screen is closed (`Self::leave_gui_mode`); a stack mode (dialogue, a
        // cutscene, loading) takes the mode at once and the GUI mode's leave is the first step of that switch.
        if mode.is_base() {
            self.interface.base_mode = mode;
            self.interface.base_pending = false;
            if self.interface.game_mode == GameMode::Gui {
                return;
            }
        }
        self.switch_game_mode(mode, force);
    }

    /// A stack mode's request filed on the controller's stack (0x00641220): it waits for the current mode's take.
    fn request(&mut self, mode: GameMode, force: bool) {
        self.interface.mode_requests.push_back(crate::gui::ModeRequest {
            mode,
            force,
            cutscene: None,
            conversation: None,
        });
    }

    /// A conversation asked for (`GameModeController::SetGameMode(4, force, data)`, 0x006414A0): where the mode takes no
    /// request (a script's cutscene, another conversation: `Self::mode_request_waits`) it goes on the one stack with the
    /// cuts' requests, first in first out, and the take hands it to the host as it comes to it; otherwise it is the host's
    /// now. The host answers with `Self::enter_conversation` or, where `Conversation::Start` refuses it
    /// (`GameModeDialog::AcceptData` 0x0068FDA0), `Self::refuse_conversation`.
    pub fn ask_conversation(&mut self, request: crate::gui::ConversationRequest) {
        if matches!(self.interface.game_mode, GameMode::Cutscene | GameMode::Dialog)
            || (self.interface.game_mode == GameMode::Loading && self.mode_request_waits(GameMode::Loading))
        {
            self.interface.mode_requests.push_back(crate::gui::ModeRequest {
                mode: GameMode::Dialog,
                force: true,
                cutscene: None,
                conversation: Some(request),
            });
        } else {
            self.conversation = Some(request);
            self.conversation_taken = false;
        }
    }

    /// The host accepted the conversation it took from `conversation`: the mode switches to 4, forced (the take's switch, or
    /// BeginConversation's 0x006976B0 where it was not asked behind another mode).
    pub fn enter_conversation(&mut self) {
        if std::mem::take(&mut self.conversation_taken) || self.interface.game_mode != GameMode::Dialog {
            self.switch_game_mode(GameMode::Dialog, true);
        }
    }

    /// The host refused the conversation it took (no opening line holds, it plays as a bark): when it came off the stack the
    /// take goes on to the next request, else to the base slot; the mode is not switched, as `AcceptData` returns false.
    pub fn refuse_conversation(&mut self) {
        if std::mem::take(&mut self.conversation_taken) {
            self.take_mode_request();
        }
    }

    /// The conversations asked and not yet started let go (a load, the start menu), with the stack's.
    pub fn drop_conversations(&mut self) {
        self.conversation = None;
        self.conversation_taken = false;
        self.interface.mode_requests.retain(|r| r.conversation.is_none());
    }

    /// A script's LoadCutscene (0x0066D3BF) asks for a cut to be loaded: the host reads it, and only a cut that loaded
    /// goes on to `Self::load_cutscene`'s request for mode 5 (the engine builds the player first, so a failed load asks for
    /// no mode and fires no event 60).
    pub fn ask_cutscene(&mut self, name: String, replacements: Vec<(String, u32)>) {
        self.cutscenes_asked.push((name, replacements));
    }

    /// A cutscene loaded (LoadCutscene, 0x0066D3BF: the player built, `SetGameMode(5, 1, data)`): where the current
    /// mode takes no request (a conversation, `Self::mode_request_waits`) the request and its cut wait on the stack, and the
    /// take hands the cut over (`cutscene`, which the host plays) as it enters the mode; otherwise the mode is 5 at once
    /// and the cut is the host's now.
    pub fn load_cutscene(&mut self, name: String, replacements: Vec<(String, u32)>) {
        // Filed with its cut, whatever the mode (`SetGameMode(5, 1, data)`, the CALL at 0x0066D467): the controller's update takes it
        // (`Self::tick`) once the mode takes requests, and hands the cut over as the mode is entered.
        self.interface.mode_requests.push_back(crate::gui::ModeRequest {
            mode: GameMode::Cutscene,
            force: true,
            cutscene: Some((name, replacements)),
            conversation: None,
        });
    }

    /// `CClientExoApp::ReturnToStartMenu` (0x005DD310): the game unpaused first (`SetPaused(0, 0)`, 0x005DD34A), then GM_PREGAME
    /// asked for with the pregame data whose scene is 62, the credits, when `credits` is asked and -1 else (0x005DD4F4: `(credits
    /// ? 0x3f : 0) - 1`). The start-up list ends with it (`GameModeMovie::Finish` 0x006DC040, once; no list at all
    /// `PlayStartupMoviesOrReturnToStartMenu` 0x005DD5A0 goes there directly), the start menu's own command (362) does the same
    /// with the script's flag. With credits the module's name is kept for the credits file (0x005DD440 to 0x005DD4A1: the
    /// module's own credits where the install has them, [`crate::gui::mode_effects::return_to_start_menu_credits_name`], named
    /// by the host's enter, which has the resources and the language). The module's teardown is the pregame enter's, the
    /// host's.
    ///
    /// Left: the module-info list's refresh (0x005DD354 to 0x005DD381: `DeleteAll`, `RefreshModuleInfoList` 0x005DCD00 and
    /// the +0x58 attribute's notify), a list Paragon does not keep: its start menu reads the install's add-ins as it asks.
    /// The pending module loaded in PREGAME's place (EclipseGame +0x104, +0xF0; 0x005DD388 to 0x005DD3EE): only a command
    /// line option writes that name (`ProcessCommandLineOption` 0x00404B10, at 0x00404BE2), so shipped play has none. The
    /// credits scene's null test (slot 0x60 with 0x3E, `JZ` at 0x005DD4C2): the GUI system's constructor always adds the
    /// scene. The data's failed allocation (`JZ` at 0x005DD4F4). The online offers' reset (0x005DD524 to 0x005DD568,
    /// `DADM::RequestOfferReset` 0x004A52B0): Paragon makes no online connection and keeps no offers.
    pub fn return_to_start_menu(&mut self, credits: bool) {
        self.set_paused(false);
        // `GetModule` (0x005D4FC0 at 0x005DD442, `JZ` at 0x005DD449), then its name (`ForScript_GetName`, CALL at 0x005DD452).
        let module = self.get(self.module()).map(|_| self.module_name.clone());
        self.interface.pregame_credits_module = module.filter(|_| credits); // `TEST EDI` at 0x005DD3FB
        self.interface.pregame_scene = if credits { 62 } else { -1 };
        // Filed, not switched (`SetGameMode(8, 0, data)`, the CALL at 0x005DD51F): the controller's update takes it.
        self.interface.set_game_mode(GameMode::Pregame, false);
    }

    /// `GameModeMovie::Finish` (0x006DC040) with its queue empty: the movie's ducking event is stopped
    /// (`ForScript_StopSound("audio_categories/ducking/OnMovie")`, the CALL at 0x006DC0DC), the not-finished byte cleared
    /// (+0x84, 0x006DC0F9), so the controller's update takes the request waiting, and when the start-up list asked for it
    /// (+0x98), that flag is cleared and the start menu asked for, once (`ReturnToStartMenu(0)`, the CALL at 0x006DC111).
    /// `GameModeMovie::Update` (0x006DC200) calls it each frame the queue is empty, so the stop is asked again until the mode
    /// is taken; the start menu is asked once. The player's stop (slot +0x18 of the graphics' movie player, 0x006DC091) and
    /// the queue that gates all of it are the host's.
    pub fn finish_movie(&mut self) {
        self.interface.sounds.push(crate::gui::sound::SoundRequest::Stop {
            event: crate::audio::ON_MOVIE.into(),
        }); // CALL 0x005BA100 at 0x006DC0DC
        self.interface.movie.finish(); // MOV byte ptr [ESI + 0x84], 0x0 at 0x006DC0F9
        if std::mem::take(&mut self.interface.movie.return_to_start_menu) {
            self.return_to_start_menu(false); // CALL 0x005DD310 at 0x006DC111
        }
    }

    /// Whether a dialogue or cutscene mode has been entered since the last call (`CCParty::RemoveMembersAreaEntries`
    /// 0x006300B0 at `GameModeDialog::Enter` 0x0068FE40 and `GameModeCutscene::Enter` 0x00692980): the host then lets the
    /// party's members' area slots go ([`crate::game::move_marker::AreaSlots::remove_members_area_entries`]).
    pub fn take_area_entries_released(&mut self) -> bool {
        std::mem::take(&mut self.area_entries_released)
    }

    /// The walkers the dialogue mode's leave let go, for the host to set each one's wait to run out
    /// ([`crate::ai::in_way::Blocked::release`]).
    pub fn take_released_walkers(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.released_walkers)
    }

    /// The cutscene mode left, the controller's take once it is finished (`Self::take_mode_request`; DAOLib
    /// dev/CUTSCENES.md "Who takes it"). So a conversation asked during the cut follows it directly (event 60: 4, 5),
    /// with no explore between. The host calls it after the cut's end script has run, as `GameModeCutscene::Leave`
    /// (0x00692450) runs that script (0x006925E9) with the world still held and the mode still 5: a cut the script loads is
    /// on the stack by then and is the one taken (5 to 5, one event 60), with no explore between. A no-op in any other mode.
    pub fn leave_cutscene(&mut self) {
        if self.interface.game_mode == GameMode::Cutscene {
            self.take_mode_request();
        }
    }

    /// The conversation over (its +0x2BC set, 0x0068D810): the controller's take, as at a cut's end (0x00640C60): the stack
    /// first, so a mode asked during the conversation (the start menu, a movie, a cutscene a reply loaded) follows it
    /// directly (event 60: the mode asked, 4), else the standing base slot. The dialogue mode's leave (0x006910D0) asks for
    /// no mode itself. A no-op when the mode is no longer 4 (a screen the host opened took it).
    pub fn leave_dialogue(&mut self) {
        self.leave_dialogue_with(|_| {});
    }

    /// [`Self::leave_dialogue`], with what the dialogue mode's leave (`GameModeDialog::Leave` 0x006910D0) does to the
    /// conversation: `during_leave` runs where the leave deletes it (`~Conversation` 0x007F0F50, its end action), after the
    /// hostiles' reactivation and while the mode is still 4, before the next mode's enter and its event 60. Where the take
    /// switches no mode (it takes another conversation, or the mode is no longer 4), it runs all the same, once.
    pub fn leave_dialogue_with(&mut self, during_leave: impl FnOnce(&mut World)) {
        let mut during_leave = Some(during_leave);
        let mut once = |w: &mut World| {
            if let Some(f) = during_leave.take() {
                f(w);
            }
        };
        if self.interface.game_mode == GameMode::Dialog {
            self.take_mode_request_with(&mut once);
        }
        once(self);
    }

    /// The controller's take once the mode is finished (0x00640C60): the oldest request on the stack (0x00640AB0, the back
    /// popped at 0x00640D0F), else the base slot (+0x8C), which is not cleared. A request for the current mode, not forced,
    /// is dropped: from the stack the take goes on to the next (0x00640C80), from the base slot it ends with no switch
    /// (0x00640D86). A cutscene's request hands its cut over as the mode is entered. The requests behind the one taken stay
    /// on the stack for the next take; Paragon makes one only at a cut's or a conversation's end (the other modes' takes,
    /// a screen's or the start menu's while interruptible, are not modelled: their gate is [`GameMode::take_request`]
    /// (0x00640CAE), which waits on [`crate::interface::Interface::set_game_mode`] filing the request instead of switching at once), and a host's load
    /// clears them.
    ///
    /// The gate is asked again before every request (the loop back to 0x00640C80 after a drop, and after a refused
    /// `AcceptData` from 0x00640DEC), so where only the stack opened it (an interruptible mode, not finished:
    /// [`Self::base_request_open`]) a take whose requests were all dropped ends with nothing taken (0x00640CC1 to 0x00640D86,
    /// false at 0x00640E2B) and the base slot waits.
    fn take_mode_request(&mut self) {
        self.take_mode_request_with(&mut |_| {});
    }

    /// Whether the take's gate is open with the stack empty (`TakeRequest` 0x00640C60, 0x00640C80..0x00640CC1 with no request
    /// waiting): no mode, a base mode, or the mode finished. A cutscene and a conversation are finished whenever a take runs
    /// under them, as the host's word at their end makes it (`Self::leave_cutscene`, `Self::leave_dialogue`), and a load once
    /// its state's active byte is clear (`IsFinished` 0x006C51E0); the other modes' slots are the interface's
    /// ([`crate::interface::Interface::takes_base_request_now`]).
    fn base_request_open(&self) -> bool {
        match self.interface.game_mode {
            GameMode::Cutscene | GameMode::Dialog => true,
            GameMode::Loading => self.interface.loading.is_finished(),
            _ => self.interface.takes_base_request_now(),
        }
    }

    /// [`Self::take_mode_request`], `leave` run inside the old mode's leave where the take switches the mode: the controller's
    /// update makes the switch (`GameModeController::Update` 0x00641F90, the CALL to `SwitchMode` at 0x00641F9A) once the mode is
    /// finished.
    fn take_mode_request_with(&mut self, leave: &mut dyn FnMut(&mut World)) {
        loop {
            let Some(request) = self.interface.mode_requests.pop_front() else {
                // Only the stack opened the gate, and it is empty now: nothing is taken (0x00640CC1, 0x00640D86).
                if !self.base_request_open() {
                    return;
                }
                let base = self.interface.base_mode;
                // A forced request for the current mode is taken all the same (0x00640D3E); an unforced one is dropped
                // (0x00640D45). The slot keeps its mode; its force word is zeroed by the switch (0x00641EB7, `Self::switch_taken`),
                // and a dropped request's is zero already.
                let taken = base != self.interface.game_mode || self.interface.base_force;
                self.interface.base_pending = false;
                if taken {
                    self.switch_taken(base, true, leave, true);
                }
                return;
            };
            if !request.force && request.mode == self.interface.game_mode {
                continue;
            }
            // A conversation's data is accepted by the host before the mode is entered (AcceptData runs ahead of the switch).
            if let Some(conversation) = request.conversation {
                self.conversation = Some(conversation);
                self.conversation_taken = true;
                return;
            }
            // A cutscene's data is its player (`GameModeCutsceneData::Create` 0x00692150 builds it, and a cut that fails to load
            // asks for no mode: `Self::ask_cutscene`); `GameModeCutscene::AcceptData` (0x00691D20) takes data that is not one,
            // or holds no player, as refused, and the take goes on to the next request.
            match (request.mode, request.cutscene) {
                (GameMode::Cutscene, None) => continue,
                (_, Some((name, replacements))) => {
                    self.cutscene = Some(name);
                    self.cutscene_replacements = replacements;
                }
                _ => {}
            }
            self.switch_taken(request.mode, request.force, leave, false);
            return;
        }
    }

    /// The second `TakeRequest` of a switch whose first request came from the base slot (0x00641DB7, 0x00641DC6, the CALL to
    /// `TakeRequest` 0x00640C60 at 0x00641DE9):
    /// after the old mode's leave, a request that the leave put on the stack (a conversation's end action loading a cut)
    /// replaces the base request. The take is the same one (0x00640C60): the oldest on the stack, a request for the mode
    /// being left unforced dropped, a cut with no player refused, a conversation accepted by the host before the enter. It
    /// answers the mode and force of the request from the stack that replaces the first, `Some(None)` where a conversation
    /// was accepted, which the host enters, or `None` where the stack gave none: the take's fall to the base slot is
    /// [`Self::switch_taken`]'s.
    fn second_take(&mut self, old: GameMode) -> Option<Option<(GameMode, bool)>> {
        while let Some(request) = self.interface.mode_requests.pop_front() {
            if !request.force && request.mode == old {
                continue;
            }
            if let Some(conversation) = request.conversation {
                self.conversation = Some(conversation);
                self.conversation_taken = true;
                return Some(None);
            }
            match (request.mode, request.cutscene) {
                (GameMode::Cutscene, None) => continue,
                (_, Some((name, replacements))) => {
                    self.cutscene = Some(name);
                    self.cutscene_replacements = replacements;
                }
                _ => {}
            }
            return Some(Some((request.mode, request.force)));
        }
        None
    }

    /// Whether a request for `mode` would wait rather than be taken now: the current mode takes none of that kind (a script's
    /// cutscene takes no request until it ends, a conversation none until it is over, `Self::switch_mode`). A host whose
    /// request does more than switch the mode (a conversation's start, Conversation::Start chosen when the controller takes
    /// dialogue's request: 0x0068FDA0, 0x007F2210, DAOLib dev/TURN_BASED.md "A second conversation waits for the first"; a
    /// save's loading mode; a movie) holds it back while this answers true.
    pub fn mode_request_waits(&self, mode: GameMode) -> bool {
        match self.interface.game_mode {
            // A cut takes no request at all while it plays, a second cut's included: LoadCutscene's `SetGameMode(5, 1, data)`
            // goes on the stack (0x006414A0) and the take (0x00640C60) waits for +0xCC (`IsFinished` 0x006922D0), so the
            // second cut plays after the first has ended by itself, its end script run in its time. A movie's mode is the same
            // (`IsFinished` 0x006DC3A0).
            GameMode::Cutscene | GameMode::Movie => true,
            // The party picker (`GameModePartyPicker`: slot 10 and slot 12 the false stub, slot 11 `IsFinished` 0x0076AAB0 reads the
            // byte +0x98) takes no request until the closing step has set it: a conversation or a cut a script asks for meanwhile
            // waits on the stack ([`crate::interface::Interface::finish_party_picker`]).
            GameMode::PartyPicker => !self.interface.picker_finished,
            // The loading mode (vftable: slot 10, base mode, the inherited false stub; slot 11, `IsFinished` 0x006C51E0, the state's
            // active byte clear; slot 12, `IsInterruptible` 0x006C58C0, +0xC4) takes a request only once the load is finished, or
            // while interruptible with a request on the stack (`GameModeController::TakeRequest` 0x00640C60: the three slot calls
            // at its loop head); the request asked for goes on that stack, so an interruptible load takes it.
            GameMode::Loading => {
                let flags = self.interface.loading;
                // The request asked for is on the stack when the take looks (`stack_waiting`).
                !GameMode::Loading.take_request(flags.is_finished(), flags.is_interruptible(), true)
            }
            // A conversation the cut's end took for the host is started under mode 4 (dialogue.rs): not held.
            GameMode::Dialog => mode != GameMode::Dialog,
            _ => false,
        }
    }

    /// The movie mode finished (`GameModeMovie::Finish` 0x006DC040 with its queue empty clears +0x84, so `IsFinished` 0x006DC3A0
    /// answers true): the controller's take, the stack first, then the base slot, as at a cut's end. A no-op in any other mode.
    pub fn leave_movie(&mut self) {
        if self.interface.game_mode == GameMode::Movie {
            self.interface.movie.finish();
            self.take_mode_request();
        }
    }

    fn switch_game_mode(&mut self, mode: GameMode, force: bool) {
        self.switch_game_mode_with(mode, force, &mut |_| {});
    }

    /// The controller's switch (0x00641220's take): the old mode's leave, `leave` inside it, then the new mode's enter.
    fn switch_game_mode_with(&mut self, mode: GameMode, force: bool, leave: &mut dyn FnMut(&mut World)) {
        self.switch_taken(mode, force, leave, false);
    }

    /// [`Self::switch_game_mode_with`] for a request the take made, `from_base` where it came from the base slot rather than
    /// the stack (`GameModeController::SwitchMode` 0x00641D30; its second take is the CALL at 0x00641DE9).
    fn switch_taken(&mut self, mode: GameMode, force: bool, leave: &mut dyn FnMut(&mut World), from_base: bool) {
        let old = self.interface.game_mode;
        if old == mode && !force {
            return;
        }
        let mut mode = mode;
        // Dialogue mode's leave (0x006910D0) lets the hostiles its enter deactivated go (ReactivateHostiles 0x0068F7A0), then
        // deletes the conversation (`leave`), the mode still 4.
        if old == GameMode::Dialog && !std::mem::take(&mut self.dialog_left) {
            self.dialog_leaving = true; // 0x006910FE
            self.reactivate_hostiles();
            leave(self);
            // The leave then zeroes the box and has each walker it kept let go (0x006910D0, after the conversation's deletion).
            self.released_walkers = self.keep_out.leave();
            self.dialog_leaving = false; // 0x006913BA
        }
        // A request from the base slot with the stack not empty once the old mode has left is replaced by a second take
        // (0x00641DB7, 0x00641DC6, 0x00641DF0). The base slot's force word (+0x94) is zeroed only where the request that
        // stands came from the base slot: the second take rewrites the from-the-stack byte the switch tests (0x00641EB0), so
        // a request from the stack that replaces the first leaves the word as it was.
        let stack_waiting = from_base && !self.interface.mode_requests.is_empty(); // 0x00641DC6
        let second = if stack_waiting { self.second_take(old) } else { None };
        if from_base && second.is_none() {
            // A second take whose stack requests were all dropped ends at the base slot as the leave left it (`TakeRequest`
            // 0x00640C60: 0x00640D17, taken where forced or not the mode being left, 0x00640D3E, 0x00640D45), and that request
            // replaces the first (0x00641DF2); one dropped there leaves the first standing (0x00641DF0).
            if stack_waiting && self.base_request_open() {
                let base = self.interface.base_mode;
                if base != old || self.interface.base_force {
                    mode = base;
                }
            }
            self.interface.base_force = false; // 0x00641EB7
        }
        if let Some(second) = second {
            match second {
                Some((second_mode, _)) => mode = second_mode,
                // The host accepts the conversation and enters the mode (`Self::enter_conversation`), the old mode already left.
                None => {
                    self.dialog_left = old == GameMode::Dialog;
                    return;
                }
            }
        }
        self.interface.game_mode = mode;
        // A switch into a mode clears the camera rig's records (`ClearBehaviours` 0x006C4410 at 0x00641E7E), the explore
        // orbit's with them; a switch to no mode (-1) jumps past it (0x00641E50).
        if mode != GameMode::Invalid {
            self.interface.rig_orbit = false;
        }
        // The switch (0x00641D30) clears the waiting requests (`ClearRequests`, 0x00641EAB) at the pregame mode's enter (0x00641EA7) and at the loading
        // mode's unless its kind is 3 (0x00641EA0).
        if mode == GameMode::Pregame || (mode == GameMode::Loading && self.interface.loading_kind != 3) {
            self.interface.mode_requests.clear();
        }
        // `GameModePregame::Enter` (0x0064CB50) shows the box its data holds (+0x88 not null, `ShowPopup` 0x00606BD0 at
        // 0x0064CCC4): a failed load's (`Self::fail_load`).
        if mode == GameMode::Pregame
            && let Some(popup) = self.interface.pregame_popup.take()
        {
            self.interface.popups.push(popup);
        }
        // The party picker's constructor clears its finished byte (+0x98).
        if mode == GameMode::PartyPicker {
            self.interface.picker_finished = false;
        }
        // `GameModeLoading::Enter` clears the mode's LOD gate (0x006C5953) and its interruptible byte (+0x148, which `IsInterruptible`
        // 0x006C58C0 reads; the store at 0x006C5966). `GameModeLoadingState::Begin` (0x006C50B0) does not touch that byte (it
        // writes +0, +4, +8, +0xC, +0x10, +0x48, +0x64, +0x68, +0x6C, +0x70, +0x74 and keeps every field of a load under way,
        // 0x006C50B9), so the enter alone clears it. `SwitchMode` (0x00641D30) has no test of the new mode against the old: it
        // leaves and enters whatever `TakeRequest` took, and that drops only an unforced request for the current mode (0x00640C60),
        // so a forced one, as the host's begin files, enters the loading mode again and clears the byte again.
        if mode == GameMode::Loading {
            self.interface.loading_lod = false;
            self.interface.loading.interruptible = false;
        }
        // `GameModeCharGen::Enter` (0x00719540) clears the finished byte first (0x0071956A), which `IsFinished` (0x00719250) and
        // `IsInterruptible` (0x00719260) read, so the controller's next take waits on the new mode. The rest of the enter (the
        // pause it remembers and sets, the screen, the animation manager) is the host's, made after the old mode's leave has let
        // its own pause go (`mode_effects::game_mode_char_gen_enter`, from gui.rs `chargen_mode`).
        if mode == GameMode::CharGen {
            self.interface.chargen.finished = false;
        }
        // `GameMode::Enter` (0x00694AE0) asks the band pass at once (0x00694B99). A switch to no mode (-1, the base slot's
        // GM_INVALID) enters none (0x00641E50: the mode pointer only zeroed), so asks none.
        if mode != GameMode::Invalid {
            self.band_pass_due = true;
            // It seeds the mode's idle cursor too (0x00694BD6 to 0x00694C08): `Interface::mode_entries`.
            self.interface.mode_entries = self.interface.mode_entries.wrapping_add(1);
        }
        // After the enter, `SwitchMode` tells the GUI system (its call through `[ClientExoApp+0x158]`, 0x00641EC8), whose
        // `OnGameModeChanged` (0x0060BC60) shows, hides or closes the HUD for the new mode before any of its events run.
        self.interface.on_game_mode_changed();
        // The controller keeps the mode it left (+0x88), which GetGameMode answers in FlyCam's
        // place (DAOLib dev/script_commands/game_modes.md).
        self.interface.previous_game_mode = old;
        // The mode's enter sets the save proxy's saving flag, or leaves it (GameMode::Enter 0x00694AE0).
        if let Some(on) = crate::game_modes::screens::mode_saving(mode) {
            self.interface.saving_flag = on;
        }
        // Dialogue mode's enter deactivates the hostiles (BeginConversation 0x006913E0, reached from the enter's first line
        // shown, so in the same take: Enter 0x0068FE40 -> PlayStartLine -> PlayLine -> BeginOnce).
        if mode == GameMode::Dialog {
            self.deactivate_hostiles();
        }
        // Dialogue's enter and the cutscene's let the party's members' area slots go (`RemoveMembersAreaEntries` 0x006300B0:
        // the CALLs at 0x0068FECB and 0x00692BFA), each time the mode is entered.
        if matches!(mode, GameMode::Dialog | GameMode::Cutscene) {
            self.area_entries_released = true;
        }
        // Then both have the area's type 2 effects' visuals stopped (`ClearType2EffectVisualsInArea` 0x007F2FF0: the CALLs at
        // 0x0068FED0 and 0x00692BFF).
        if matches!(mode, GameMode::Dialog | GameMode::Cutscene)
            && let Some(area) = crate::game::party::selection::current_area(self)
        {
            self.clear_type2_effect_visuals_in_area(area);
        }
        // The cutscene mode's enter holds the world (0x005D5540(1), 0x00692B17) and its leave lets it go
        // (0x005D5540(0), 0x006925F5), whatever it was before: `held`. No other mode touches it.
        self.set_held(mode == GameMode::Cutscene);
        // Leaving explore or combat (whose leave 0x0076E630 runs explore's) for loading, `GameModeExplore::Leave` (0x00711480,
        // 0x007114D1) asks the loading mode's load kind: kind 3 leaves the tutorials as they are, any other turns them off.
        self.interface
            .tutorials
            .mode_changed_by(old, mode, self.interface.loading_kind);
        if mode.is_explore_or_combat() {
            self.game_mode_explore_enter(mode);
        }
        if self.module == OBJECT_INVALID {
            return;
        }
        let mut event = EventData::new(GAMEMODE_CHANGE);
        event.target = self.module;
        event.creator = self.module;
        event.objects = vec![self.module];
        event.ints = vec![mode as i32, old as i32];
        let at = self.now;
        self.queue(Queued {
            at,
            event,
            script: None,
        });
    }

    /// The world's share of `GameModeExplore::Enter` (0x0070E820), which `GameModeCombat::Enter` (0x0076E5B0) runs first, once
    /// the switch has made `mode` (explore or combat) the current one: the party's members are auto levelled
    /// (`AutoLevelUpParty`, 0x0070E966) in explore only (the combat mode's +0x5C is 1, 0x0070E95E), and last, with a training
    /// under way (the tutorial control's +0x88, 0x0070EA35), the game is paused (`SetPaused(1, 0)`, 0x0070EA46).
    ///
    /// The rest of the enter is elsewhere: `GameMode::Enter` (0x0070E849) and `SetEnabled(1)` (0x0070E89C) are the switch's
    /// (`Self::switch_taken`, `Tutorials::mode_changed_by`); the host's are the input groups (0x0070E8C8, 0x0070E9B4,
    /// 0x0070EA6D) and the pre-move byte (0x0070E943, `crate::input::contexts`), the pending target (+0xBC, 0x0070E92F), the
    /// default character (0x0070E959, `Tree::select_default_character`), the glow of a key held (0x0070EA03) and the
    /// camera's retarget (0x0070E863).
    ///
    /// Left: the stores to +0x90 and +0x94 (0x0070E857), which only the mode's copy constructor (0x0070C5A0) reads; the
    /// colour fade's timer and flag (+0xC0, +0xC4, 0x0070E8DF), which stay 0 while the fade's value does and nothing raises
    /// it ([`crate::gui::mode_effects::ColorFade`]); `UpdateRoom` (0x0070E8F8) and `SetFocusObject` (0x0070E916), since the host
    /// works the controlled creature's room out every frame; `ClearCursorLookTarget` (0x0070E93E), which finds nothing
    /// remembered, the leave of explore or combat having cleared it (0x00711560) and no other mode setting it; the tests
    /// for no module and no tutorial control (0x0070E872, 0x0070E885, 0x0070EA22), which explore and combat always have.
    fn game_mode_explore_enter(&mut self, mode: GameMode) {
        if mode == GameMode::Explore {
            let members = crate::gui::explore_targeting::auto_level_up_party(self);
            self.interface.auto_level_requests.extend(members);
        }
        // The `TrainingTutorialMode` group pushed with the pause (0x0070EA6D) is the host's (`training_group`).
        if self.interface.training_mode != 0 {
            self.set_paused(true);
        }
    }

    /// A full-screen screen is opened: the engine's `SetFullScreenGUIMessage` (0x0060B260) asks `SetGameMode(3,0,0)`, and the
    /// controller switches to `GameModeGUI` (enter 0x007187D0; DAOLib dev/GUI.md): `GetGameMode` answers 3 and
    /// `EVENT_TYPE_GAMEMODE_CHANGE` goes to the module (ints 3 and the mode left). A second screen while the mode is 3 is no
    /// switch and no event (a request for the current mode, unforced, is dropped). `paused` is whether the game is already
    /// paused, which the mode keeps (+0x94) for its leave. The mode left, when it is a base mode, is the standing base the
    /// leave returns to. Entering does not touch `Tutorials.Enabled`.
    ///
    /// The host's: the pause itself (the engine's enter calls `SetPaused(1,0)`) and showing the screen.
    pub fn enter_gui_mode(&mut self, paused: bool) {
        if self.interface.game_mode == GameMode::Gui {
            return;
        }
        if self.interface.game_mode.is_base() {
            self.interface.base_mode = self.interface.game_mode;
        }
        self.interface.gui_was_paused = paused;
        self.switch_game_mode(GameMode::Gui, false);
    }

    /// The last full-screen screen is closed (`HideFullScreenGUIMessage`'s clean-up marks the mode finished, 0x00717BA0), so the
    /// controller leaves `GameModeGUI` (0x007188C0) for the standing base mode, the last Explore or Combat asked (the base
    /// slot, +0x8C): `Tutorials.Enabled` goes off and then on again with explore's or combat's enter, and
    /// `EVENT_TYPE_GAMEMODE_CHANGE` carries the base and 3. A no-op when the mode is no longer 3 (a conversation, a cutscene or
    /// a load took it from the screen: that leave has been made, `Self::switch_mode`). Answers whether the host should
    /// unpause: the leave unpauses only if the game was not paused when the mode was entered (0x007189A4).
    pub fn leave_gui_mode(&mut self) -> bool {
        if self.interface.game_mode != GameMode::Gui {
            return false;
        }
        self.switch_game_mode(self.interface.base_mode, true);
        !self.interface.gui_was_paused
    }

    /// The seconds played in this playthrough (GetPlayTime, the saves' `SavegamePlayerTimePlayed`).
    pub fn play_time(&self) -> f64 {
        self.now - self.play_zero
    }

    /// `ScriptBackend::ForScript_LogStoryEvent` (0x00643BF0): an element appended to the save record's story-so-far list
    /// (0x00643C2F) with the id, the play time's whole seconds (`ForScript_GetPlayTime` at 0x00643C92), the UTC time
    /// (`_time64` at 0x00643C77) and the text, as given; no dedup.
    /// Not ported, as play cannot reach them: the exits for a save record with no story-so-far struct (`JZ` at 0x00643C02),
    /// no list in it (0x00643C20) or no element after the append (0x00643C54), since the list here is a `Vec` that is
    /// always there; and the play time left 0 with no client app or player (0x00643C86, 0x00643C90), which both callers
    /// (`LOGSTORYEVENT` 0x00666DA0, the screenshot handler 0x00642050) run only in a loaded game.
    pub fn for_script_log_story_event(&mut self, id: i32, text: &str) {
        let logged_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let event = crate::gui::StoryEvent {
            id: id as u32,
            play_time: self.play_time() as u32,
            logged_at,
            text: text.to_owned(),
        };
        self.interface.story_events.push(event);
    }

    /// `CCPlayer::ResetPlayTime` (0x0069D2B0): the total played back to 0 (+0x88)
    /// at 0x0069D2B3, and the frame clock's whole seconds kept as the last sample (+0x84, the clock `g_eclipseGame`+0xB4
    /// truncated by `_ftol2_sse` at 0x0069D2CF).
    /// GetPlayTime (0x0069D340) adds the whole seconds the clock has moved since its last sample, so what it reads after is
    /// the clock's whole seconds less the sample's: `play_zero` stands where the play time's truncation gives that.
    pub fn reset_play_time(&mut self) {
        let clock = self.now + self.held_for;
        self.play_zero = self.now - clock.fract();
    }

    /// `CCPlayer::CreateHero` (0x0069D910) as far as the world holds it, before its template is laid over: a new creature
    /// (`CCCreature(-1, 1, 1)`, the next free id), made the hero, with CharType 1 (`SetIsPlayerCharacter(true)` 0x0069E480,
    /// the call at 0x0069DA05). Its template (default_player, or the save record's resref) is the host's to load.
    pub(crate) fn create_hero(&mut self) -> u32 {
        self.hero = self.add(
            ObjectType::Creature,
            "player",
            "default_player",
            OBJECT_INVALID,
            Vec3::ZERO,
        );
        // #34: the hero is in the party's pool from the start, so it has tactics, a new object's
        // (combat.rs's `fresh_tactics`).
        if let Some(h) = self.objects.get_mut(&self.hero) {
            crate::game::combat::tactics::fresh_tactics(&mut h.creature);
            h.state.insert(CHAR_TYPE, 1);
            // The player's own group, GROUP_PC (0): the template's GroupId, which `ReadFields` reads over the constructor's -1.
            h.state.insert("group", 0);
        }
        // `CCPlayer::CreateHero` puts the hero in the pool (`AddToPool` 0x0063A020), which makes its party data (0x0063A11C).
        crate::gui::quickbar::ensure_party_data(self, self.hero);
        self.hero
    }

    /// `CCPlayer::CreateParty` (0x0069D200): a new `CCParty` (0x4B0 bytes, its constructor 0x0063A3C0, a new object id)
    /// at the player's +0x58, as the constructor starts every party: what Paragon keeps of it, its state (`PartyData`'s
    /// default is the constructor's), the recipes of its inventory (+0x20C), its tracking (+0x414..+0x430) and the plot
    /// manager it makes afresh (`EnsurePlotManager` 0x0062EBC0: +0x210 is 0 from the constructor), and the player's MapZoom
    /// 1.0 and LegendVisible false (the Set calls through slot 0x54 after it).
    pub(crate) fn create_party(&mut self) {
        self.party = self.add(ObjectType::Party, "", "", OBJECT_INVALID, Vec3::ZERO);
        self.party_state = crate::game::party::PartyData::default();
        self.recipes.clear();
        self.survival = Default::default();
        self.tracked.clear();
        self.plots.clear();
        // The alert container (+0x330) is built empty (`Notifications::Notifications` 0x00629520, the CALL at 0x0063A81E):
        // an alert raised before this went into the old party's container, so what the host has not taken yet is not the
        // new party's. What the host already took, `Tree::set_party` empties.
        let interface = &mut self.interface;
        interface.approval_notices.clear();
        interface.level_up_notices.clear();
        interface.alert_requests.clear();
        interface.items_alert = false;
        interface.quest_notices.clear();
        interface.quest_banners.clear();
        self.journal.codex.pending.clear();
        // `push 0x3f800000` for MapZoom's Set, `push 0` for LegendVisible's (0x0069D200).
        self.map_zoom = 1.0;
        self.legend_visible = false;
    }

    /// The world's clock moved to the host's (`elapsed`, its seconds): `now` follows it, less the time the world has been
    /// held. While held `now` (and so the world timer, the day clock, the effects' ends and the events' due times) stands,
    /// as the world timer's +0x58 hold freezes its time (0x00A35DE0, read through 0x00A35AF0); the frame goes on, and
    /// with it the play time, which GetPlayTime reads off the frame's clock (`g_eclipseGame`+0xB4, DAOLib
    /// dev/script_commands/item_prop.md, GetPlayTime), not the world timer. Let go, `now` goes on from where it stood.
    pub fn tick(&mut self, elapsed: f64) {
        self.step += 1;
        // The controller's update takes a waiting request first (`GameModeController::Update` 0x00641F90, the CALL to `SwitchMode`
        // 0x00641D30 at 0x00641F9A), before the world's pass.
        if self.interface.mode_request_waiting() && self.interface.takes_request_now() {
            self.take_mode_request();
        }
        if self.held {
            let behind = elapsed - self.now;
            self.play_zero -= behind - self.held_for;
            self.held_for = behind;
        } else {
            self.now = elapsed - self.held_for;
        }
    }

    /// The world held or let go by a script's cutscene: its enter (0x00692980) stops the world clocks
    /// (`SetWorldClocksStopped(1)` at 0x00692B17, [`Self::set_world_clocks_stopped`]) and then unpauses the animation
    /// manager again (`SetPaused(0)` through slot 0x14, 0x00692B29), so the cut's figures move while the world stands; its
    /// leave (0x00692450) lets the clocks go (`SetWorldClocksStopped(0)` at 0x006925F5). Only a change is made: the mode
    /// switch asks this for every mode, and only the cutscene's enter and leave call 0x005D5540.
    pub fn set_held(&mut self, held: bool) {
        if self.held == held {
            return;
        }
        self.held = held;
        self.set_world_clocks_stopped(held);
        if held {
            self.interface.animation_pause.set_paused(false);
        }
    }

    /// `CClientExoApp::SetWorldClocksStopped` (0x005D5540): the one state (the app's +0x100) the game's pause and a
    /// cutscene's hold both set, and nothing is done when it is already as asked (0x005D5548). A change stops the world timer
    /// (`WorldTimer::Freeze` 0x00A35DE0, which keeps the reading it stands at, and does nothing if it is frozen already) or
    /// lets it go (`Unfreeze` 0x00A35E20: when frozen, the timer is set to the kept day and milliseconds, and thawed), and
    /// hands the new state to the animation manager (`SetPaused` through slot 0x14, 0x005D55AD). So a pause taken in a cut
    /// leaves the cut's figures moving, and a cut's leave lets the clocks go under a pause that stands.
    ///
    /// The host's: the `Advance` calls around the freeze and the running total kept at +0x30 (0x005D5560..0x005D5592), which
    /// are the host's clock (`now`, [`Self::tick`]); the scene's physics paused or resumed (slots 0x60 and 0x64,
    /// 0x005D55D7..0x005D55DF) and the renderer's own pause (slot 0x6C, 0x005D55E9).
    pub fn set_world_clocks_stopped(&mut self, stopped: bool) {
        if !self.interface.animation_pause.clocks_stopped(stopped) {
            return;
        }
        if stopped {
            if self.timer_frozen.is_none() {
                self.timer_frozen = Some(self.world_timer());
            }
        } else if let Some((day, ms)) = self.timer_frozen.take() {
            self.set_timer(day, ms);
        }
    }

    /// Whether the world is held: a script's cutscene plays (`held`).
    pub fn world_held(&self) -> bool {
        self.held
    }

    /// Whether a creature's update is skipped this frame: the world is held (a cutscene: the AIMaster pass 0x0064B010 does
    /// not run, mode 5's slot 18 being false and the pass testing app+0x100 at 0x0064B01C; DAOLib dev/CUTSCENES.md), or the
    /// creature is frozen by a conversation (`frozen`). Its commands, movement, perception, effects' ageing, regeneration,
    /// threat and decay all stand. A paused game updates none either. Nor does a mode whose slot 18 is false (a cutscene, a
    /// load, a movie, character creation, the party picker, the fixed camera): `GameModeController::Update` (0x00641F90) runs
    /// `ClientAIMaster::Update` and `World_Update` only when `GameMode::runs_world`.
    pub fn update_held(&self, id: u32) -> bool {
        !self.interface.game_mode.runs_world() || self.held || self.paused || self.is_frozen(id)
    }

    /// Whether the per-frame client update (vtable +0x160, `CCCreature::RefreshIsInParty` 0x006BD4D0: the movement controller's
    /// tick, the body tilt, the look-at) is held: the world is held, the game paused, or the mode does not run the world. A
    /// conversation's `frozen` participant is NOT held here: the AIMaster's `CCCreature::Update` skips it, the client update
    /// (`ClientAIMaster::Update` 0x0064A2D0's loop over the listed objects) does not.
    pub fn client_update_held(&self) -> bool {
        !self.interface.game_mode.runs_world() || self.held || self.paused
    }

    /// The seconds `ClientAIMaster::Update` (0x0064A2D0) updates the projectile manager with this frame (app +0x104, slot
    /// +0xC, `CProjectileManager::Update` 0x00679D20, last in the update, after the objects, the effects and the animation
    /// events): the world timer's frame delta (app +0xD4, slot 8), `frame_secs` here, and none unless it is above 0 (`FCOM`
    /// against 0 and `TEST AH, 0x41` at 0x0064A4D2-0x0064A4DB, which a NaN fails too). None either where the update does not
    /// come that far: its paused branch returns before it (0x0064A307-0x0064A314), and a mode that does not run the world
    /// runs none of it ([`World::client_update_held`]). A frame with none flies no projectile, lands none and takes none
    /// away, one marked for removal included: the host runs [`crate::game::effects::projectiles::fly_projectiles`] and its own
    /// projectiles' flight only with this.
    ///
    /// Left of the update, with the reason: the drain of the client master's own delayed events (0x0064A31C-0x0064A413,
    /// `IsFrontEventDue` 0x006499D0, `PopFrontEvent` 0x00649A20) has nothing to take in play, since only the client
    /// implementer's WaitFor and WaitUntil queue to it (`AddEventDeltaTime` 0x0064A230) and Paragon's host fails both
    /// (scripting/machine.rs, `wait_for`).
    pub fn projectile_update_secs(&self, frame_secs: f32) -> Option<f32> {
        (!self.client_update_held() && frame_secs > 0.0).then_some(frame_secs)
    }

    /// Whether a creature's update does not run this frame for either reason: [`World::update_held`], or the AIMaster's time
    /// slice (`World_Update` 0x0064B010) left it out of the pass ([`crate::ai::ai_slice::begin_frame`]). What `CCCreature::Update`
    /// (0x006BE4B0) does, its perception, threat, regeneration, heartbeat, corpse decay and the commands' step, waits for the
    /// creature's turn.
    pub fn update_skipped(&self, id: u32) -> bool {
        self.update_held(id) || !self.slice.due(id)
    }

    /// The milliseconds the creature's update is given this frame: the time since its last update (`ObjectTimer` +8, read at
    /// 0x006BE58D), which is the frame's when the slice has not been run. 0 for a creature the pass skipped.
    pub fn update_ms(&self, id: u32, frame_ms: f32) -> f32 {
        self.slice.update_ms(id, frame_ms)
    }

    /// [`World::update_ms`] in seconds.
    pub fn update_secs(&self, id: u32, frame_secs: f32) -> f32 {
        self.slice.update_secs(id, frame_secs)
    }

    /// `CClientExoApp::IsObjectInDialogOrCutscene` (0x005D5600), which the band pass and `SetVisible` ask before they show or
    /// hide an object: in dialogue mode `GameModeDialog::IsParticipant` (0x0068CC30, [`Self::is_participant`]), in a cutscene
    /// `GameModeCutscene::HasActor` (`CutscenePlayer::IsObjectBound`, the objects in `scene_bound`), in any other mode false.
    pub fn object_in_dialog_or_cutscene(&self, o: u32) -> bool {
        match self.interface.game_mode {
            GameMode::Dialog => self.is_participant(o),
            GameMode::Cutscene => self.scene_bound.contains(&o),
            _ => false,
        }
    }

    /// `GameModeDialog::IsParticipant` (0x0068CC30), which its callers ask only in dialogue mode: false while the mode is being
    /// left (its +0x308, `dialog_leaving`, 0x0068CC32). Otherwise, while a conversation is open (+0x1C8), the conversation's
    /// answer (`Conversation::HasParticipant` 0x007F0930): false while it is being deleted (+0x94, `conversation_ending`), else
    /// whether its participant list holds the object, bound or not (`frozen`, the list's own: [`crate::conversation::participants`]).
    /// With none open, whether the dialogue's own cutscene player (+0x208) has the object bound (`CutscenePlayer::IsObjectBound`
    /// 0x007D05B0, at 0x0068CC56: `scene_bound`, which the host keeps empty while a conversation is open). The list is empty
    /// with no conversation, so of the two sets only the one the exe asks holds anything, and the answer is their union.
    /// `CCCreature::Update`'s ask (0x006BE500) in the pass is [`Self::is_frozen`], the list without the two flags: the pass
    /// updates no creature inside the leave or the deletion, both made within one switch. The update a release calls there
    /// itself (`SendAmbientContinue` 0x007F26F0 at 0x007F27B3) asks this, flags included
    /// ([`crate::world_update::update_out_of_turn`]).
    pub fn is_participant(&self, o: u32) -> bool {
        !self.dialog_leaving && !self.conversation_ending && (self.frozen.contains(&o) || self.scene_bound.contains(&o))
    }

    /// Whether the game is paused.
    pub fn paused(&self) -> bool {
        self.paused
    }

    /// The game is paused or not (the host's clock; `CClientExoApp::SetPaused` 0x005D6740): a paused world updates no
    /// creature, so a command queued in a pause (the save's own: the module's GAMEMODE_CHANGE handler gives the party a
    /// Wait) begins when the game goes on, as the original's saves hold it queued.
    ///
    /// A change is `CClientExoApp::SetPaused`'s: it tells the current mode (`GameModeController::OnPausedChanged` 0x006402F0,
    /// the mode's slot +0x3C). Every mode's, `GameMode::OnPausedChanged` (0x006946E0), clears the tutorial control's byte +0x84
    /// (`ActionPlayAnimation::Reset` 0x007CD350 is the folded `mov byte [ecx+0x84], 0`, called on the module's +0x498, the
    /// `TutorialControl`: its `paused`) when the game goes on, so a tutorial's popup left open over a pause the player lifted
    /// no longer unpauses at its consume ([`crate::gui::tutorials::TutorialControl::consume_in`]). The explore and combat modes'
    /// own addition, `StopIfNoInput`, is the host's (steer.rs). What the change does to the sound (the `OnGamePause` duck
    /// and the speech categories, 0x005D67E8..0x005D69CF) is [`crate::audio::Ducking::set_paused`], which the host gives
    /// this flag as it changes.
    ///
    /// **A training mode refuses every unpause** (0x005D6780..0x005D67AF, DAOLib dev/PLOTS.md, "Training mode"): while the
    /// tutorial control's mode (+0x88, `interface.training_mode`) is set, an unpause is not made and the answer is false (the
    /// popup is refreshed instead, 0x005D68F1: [`crate::gui::tutorials::refresh_popup`]). The one exception is the player's own
    /// unpause for a step that waits for it, [`crate::scripting::functions::Functions::user_set_paused`]: every other caller (`ToggleGamePause`, the
    /// dialogue, the GUI and loading) passes byPlayer 0, the case here. A call that changes nothing is dropped first
    /// (0x005D6757) and answers true. The answer is whether the game is now as asked, so a host whose clock went on first puts
    /// it back where the world stays paused.
    pub fn set_paused(&mut self, paused: bool) -> bool {
        if self.paused == paused {
            return true;
        }
        if !paused && self.interface.training_mode != 0 {
            crate::gui::tutorials::refresh_popup(self);
            return false;
        }
        self.apply_paused(paused);
        true
    }

    /// The pause set (`SetWorldClocksStopped` and the mode's `OnPausedChanged`, 0x005D67D9 on), once `SetPaused` has let it.
    pub(crate) fn apply_paused(&mut self, paused: bool) {
        self.set_world_clocks_stopped(paused);
        self.paused = paused;
        if !paused {
            self.interface.tutorials.paused = false;
        }
    }

    /// Puts the clocks to a save's, as of `now`: the world timer at its day and milliseconds (`WorldTimer::Load`,
    /// 0x00A36010: 16701, 16702, then `SetTime`, `SetWorldTime` 0x00A35A80: the offsets are the loaded time less the running total;
    /// the total moves on by `Advance`, 0x00A35A10, which the host's clock does), the play time at the seconds played.
    /// The time played is `CCPlayer::ResetPlayTime`'s (0x0069D2B0, which the load runs, 0x0069D2B0's caller `UpdateGameLoad`) sample
    /// of the clock's whole seconds and the save's total on top: GetPlayTime (0x0069D340) then gives the total plus the whole
    /// seconds the clock has moved past the sample, so the clock's fraction at the load is counted as [`Self::reset_play_time`] does.
    pub fn set_clocks(&mut self, day: i32, time_ms: i32, played: f64) {
        self.set_timer(day, time_ms);
        let clock = self.now + self.held_for;
        self.play_zero = self.now - played - clock.fract();
    }

    /// `EC::WorldTimer::SetDateTime` (0x00A35E80): the world timer set to a calendar date and time, as `SetWorldTime`
    /// (0x00A35A80) with the date's [`day_number`] and the time's [`milliseconds_of_day`] (at the timer's minutes per
    /// hour), the two passed as they come, the milliseconds not reduced to a day. A frozen timer keeps that pair as its
    /// reading. `SetWorldTime`'s flag to `Advance` (0x00A35A10) the running total first is the host's clock here, which
    /// `now` already is.
    pub fn set_date_time(&mut self, year: u32, month: u32, day: u32, hour: u32, minute: u32, second: u32, ms: i32) {
        let of_day = milliseconds_of_day(hour, minute, second, ms);
        self.set_timer(day_number(year, month, day), of_day);
    }

    /// `WorldTimer::SetWorldTime` (0x00A35A80): the offsets are the given time less the running total; a frozen timer's kept
    /// reading is the given time too.
    fn set_timer(&mut self, day: i32, time_ms: i32) {
        let total_ms = world_timer_advance(self.now) / TIMER_US_PER_MS;
        self.timer_offset_ms = f64::from(day) * DAY_MS as f64 + f64::from(time_ms) - total_ms as f64;
        if self.timer_frozen.is_some() {
            self.timer_frozen = Some((day, time_ms));
        }
    }

    /// The world timer as a save writes it (`WorldTimer::Save`, 0x00A35FD0, writes `WorldTime`, 0xA35AF0): the day and the milliseconds into it,
    /// below [`DAY_MS`]. A frozen timer answers the reading its freeze kept (0x00A35AFB), however `now` moves.
    pub fn world_timer(&self) -> (i32, i32) {
        self.timer_frozen.unwrap_or_else(|| self.timer_after(0.0))
    }

    /// The world timer `seconds` from now: what an event due then is saved with. The running total there is
    /// [`world_timer_advance`]'s whole microseconds, of which `WorldTime` (0x00A35AF0) takes the whole milliseconds
    /// (`__alldiv` by 1,000 at 0x00A35B25).
    pub fn timer_after(&self, seconds: f64) -> (i32, i32) {
        let total_ms = world_timer_advance(self.now + seconds) / TIMER_US_PER_MS;
        let total = self.timer_offset_ms as i64 + total_ms;
        (total.div_euclid(DAY_MS) as i32, total.rem_euclid(DAY_MS) as i32)
    }

    /// The events waiting, each with the object it is delivered to, in the list's order, the front first (the next delivered): what a save writes
    /// (`AIMaster::Save`, 0x0064A9D0).
    pub fn pending_events(&self) -> Vec<(u32, &Queued)> {
        self.queue.iter().map(|(to, q, ..)| (*to, q)).collect()
    }

    /// `AIMaster::WriteEventQueue` (0x0064A9D0): every queued event, whatever its id, one record each in the list's order
    /// from the front (`GetFrontNode` 0x00A3BB80, `StepForward` 0x00A3BB90), each as `CAIEvent::WriteToSave` (0x0079BF10)
    /// writes it: its template by its id ([`WrittenEvent::script_template`]), its due time as it stands, past or not, its
    /// caller, the object it goes to and its id, and its data for ids 10 and 24.
    ///
    /// The caller (the node's +0xC, field 0x40F9, `WriteBaseToSave` 0x0079BE40) is the object the event was queued by,
    /// kept apart from the data's creator: what a save gave it ([`World::load`]), the running script's object for
    /// `SignalEvent` and `DelayEvent` ([`World::add_event_delta_time_by`]), and the event's creator for the entry points
    /// that name no other ([`World::queue_to`]).
    pub fn write_event_queue(&self) -> Vec<WrittenEvent<'_>> {
        self.queue
            .iter()
            .map(|(to, q, _, caller)| {
                let id = q.event.plain.unwrap_or(SCRIPT_EVENT);
                let (day, time) = self.timer_after(q.at - self.now);
                WrittenEvent {
                    script_template: id == SCRIPT_EVENT, // 0x0079BDF0
                    day,
                    time,
                    caller: *caller,
                    target: *to,
                    id,
                    data: SAVED_DATA_EVENTS.contains(&id).then_some(q), // 0x0079BF10
                }
            })
            .collect()
    }

    /// The events waiting, taken, for a test.
    #[cfg(test)]
    pub(crate) fn take_due_events_for_test(&mut self) -> Vec<crate::scripting::events::EventData> {
        self.queue.drain(..).map(|(_, q, ..)| q.event).collect()
    }

    /// The events waiting, taken with the object each is to be delivered to, for a test.
    #[cfg(test)]
    pub(crate) fn take_due_for_test(&mut self) -> Vec<(u32, crate::scripting::events::EventData)> {
        self.queue.drain(..).map(|(to, q, ..)| (to, q.event)).collect()
    }

    /// Queues an event for its time, delivered to its target.
    pub fn queue(&mut self, queued: Queued) {
        let to = queued.event.target;
        self.queue_to(to, queued);
    }

    /// Queues an event for its time, delivered to `to` whatever its target field holds, as the
    /// engine's `AIMaster::AddEventDeltaTime` takes the object to run it apart from the event
    /// (PERCEPTION_APPEAR and ATTACK_IMPACT name another object as their target). One due now stands for the engine's
    /// delivery at once (`AIMaster::DeliverNow`, 0x0064AD80), which a held world still makes; one due later is a delayed
    /// one, which waits while the world is held.
    ///
    /// The entry's caller is the event's creator here and in the other entry points that name none; a script's
    /// `SignalEvent` and `DelayEvent` give their own ([`Self::add_event_delta_time_by`]).
    pub fn queue_to(&mut self, to: u32, queued: Queued) {
        let delayed = queued.at > self.now;
        let caller = queued.event.creator;
        self.push_queued(to, queued, delayed, caller);
    }

    /// Queues an event through `AIMaster::AddEventDeltaTime` (0x0064ACE0) even when it is due now: `DelayEvent`, and
    /// `SignalEvent` without bProcessImmediate (AddEventDeltaTime(0, 0, ...) at 0x00657EDE). Only `AIMaster::Update`
    /// (0x0064AF00, the due loop 0x0064AE30 at 0x0064AF3C) delivers such an event, so it waits while the world is held
    /// (DAOLib dev/CUTSCENES.md, "What holds and what runs during a cut").
    pub fn queue_delayed(&mut self, queued: Queued) {
        let to = queued.event.target;
        let caller = queued.event.creator;
        self.push_queued(to, queued, true, caller);
    }

    /// The last event queued to `to`, taken back off the queue where it is of `kind`: an end's COMMAND_COMPLETE that is
    /// to run at once rather than wait for the next drain (`events::end_finished_command`).
    pub(crate) fn take_last_queued(&mut self, to: u32, kind: i32) -> Option<Queued> {
        let i = self.queue.iter().rposition(|(t, ..)| *t == to)?;
        (self.queue[i].1.event.plain.is_none() && self.queue[i].1.event.kind == kind).then(|| self.queue.remove(i).1)
    }

    /// `queue_delayed` to `to` whatever the event's target: an area of effect's ENTER and EXIT, whose target is the
    /// creature (`AIMaster::AddEventDeltaTime(0, 0, creature, aoe, 10, event)` at 0x00698850; aoe.rs).
    pub(crate) fn queue_delayed_to(&mut self, to: u32, queued: Queued) {
        let caller = queued.event.creator;
        self.push_queued(to, queued, true, caller);
    }

    /// `AIMaster::AddEventDeltaTime` (0x0064ACE0) with its delay as the exe takes it, whole days and milliseconds apart:
    /// `event` (to run `script` where one is given) queued to `to`, due the delay from now (`WorldTimer::AddTime` 0x00A35B90),
    /// waiting while the world is held. Nothing is queued, and false answered, when the milliseconds are not below a day
    /// (AddTime's -2, a signed compare, 0x0064AD32). Which end of its time the event goes to is decided by the milliseconds
    /// alone (0x0064AD56, `TEST EDI, EDI; JBE`): none goes through `AddEventNow`, behind the events due with it, whatever the
    /// days; any other, a negative count included, through `AddEventLater`, before them.
    ///
    /// The entry's caller (the function's third argument, kept in the node's +0xC) is the event's creator here;
    /// [`Self::add_event_delta_time_by`] takes another.
    pub fn add_event_delta_time(
        &mut self,
        to: u32,
        days: i32,
        ms: i32,
        event: crate::scripting::events::EventData,
        script: Option<String>,
    ) -> bool {
        let caller = event.creator;
        self.add_event_delta_time_by(caller, to, days, ms, event, script)
    }

    /// [`Self::add_event_delta_time`] with the entry's caller given, the third argument of `AIMaster::AddEventDeltaTime`
    /// (0x0064ACE0), which `AddEventNow` (0x0064A630) and `AddEventLater` (0x0064A740) store in the new `CAIEvent`'s +0xC:
    /// the running script's object for `SIGNALEVENT` (0x00657E40, `MOV EDX, [ESI+8]` at 0x00657ED3) and `DELAYEVENT`
    /// (0x00657F30, `MOV ECX, [EBP+8]` at 0x00658064), whatever creator the event carries. A save writes it
    /// ([`Self::write_event_queue`]); the event's script is not told it (`CCObject::EventHandler` 0x00698A50 hands a script
    /// event's data alone to `RunEventScript` 0x00698960, and `GETEVENTCREATOR` 0x006582A0 reads the data's own +0x24).
    pub fn add_event_delta_time_by(
        &mut self,
        caller: u32,
        to: u32,
        days: i32,
        ms: i32,
        event: crate::scripting::events::EventData,
        script: Option<String>,
    ) -> bool {
        if i64::from(ms) >= DAY_MS {
            return false;
        }
        let at = self.now + (i64::from(days) * DAY_MS + i64::from(ms)) as f64 / 1000.0;
        let queued = Queued { at, event, script };
        if ms == 0 {
            self.insert_now(to, queued, true, caller);
        } else {
            self.insert_later(to, queued, true, caller);
        }
        true
    }

    /// Puts an event in the queue by the engine's rule. The queue is the AI master's one list, ordered by time (the
    /// front is delivered first). An event due now (`at` is the world's time) goes through `AddEventNow`, any other
    /// through `AddEventLater`: the choice `AIMaster::AddEventDeltaTime` (0x0064ACE0) makes, a delay of exactly 0
    /// to Now (0x0064AD56) and the rest, a past time included, to Later. `delayed` is whether the event waits while
    /// the world is held (it went through AddEventDeltaTime) and has no bearing on the order. Paths that queue an
    /// event due now without AddEventDeltaTime (an engine event raised in a handler, a SPAWN) are taken as
    /// `AddEventNow` (DAOLib dev/PARTY.md names it for the engine's event 104): the same queue and order either way, as
    /// `AddEventDeltaTime` sends a delay of 0 to `AddEventNow` (0x0064ACE0 -> 0x0064A630).
    fn push_queued(&mut self, to: u32, queued: Queued, delayed: bool, caller: u32) {
        if queued.at == self.now {
            self.insert_now(to, queued, delayed, caller);
        } else {
            self.insert_later(to, queued, delayed, caller);
        }
    }

    /// `AddEventLater` (0x0064A740; the client master's 0x00649FA0): the new event goes before every queued event of
    /// its time (the scan runs from the back and stops after the first strictly earlier, `CompareTimes` 0x00A35BE0
    /// answering -1), so events due together come out newest first. Times compare as the engine's do, day first and
    /// then the time of day, here the one count of seconds.
    /// The scan is the exe's walk itself, not a search of a sorted queue: one read back from a save keeps the file's order
    /// ([`World::queue_restored`]).
    fn insert_later(&mut self, to: u32, queued: Queued, delayed: bool, caller: u32) {
        let at = self
            .queue
            .iter()
            .rposition(|(_, q, ..)| q.at.total_cmp(&queued.at).is_lt())
            .map_or(0, |earlier| earlier + 1);
        self.queue.insert(at, (to, queued, delayed, caller));
    }

    /// `AddEventNow` (0x0064A630; the client master's 0x00649E40): the new event goes after every queued event of its
    /// time (the scan runs from the front and stops at the first strictly later, `CompareTimes` answering +1), so
    /// events due together come out oldest first, behind any `AddEventLater` event of that time.
    fn insert_now(&mut self, to: u32, queued: Queued, delayed: bool, caller: u32) {
        let at = self
            .queue
            .iter()
            .position(|(_, q, ..)| q.at.total_cmp(&queued.at).is_gt())
            .unwrap_or(self.queue.len());
        self.queue.insert(at, (to, queued, delayed, caller));
    }

    /// An event read back from a save, appended in file order (`AIMaster::Load` 0x0064AAD0 reads the list 0x40F6 element by
    /// element and `AIEventList::PushBack`s each, the CALL at 0x0064ABD9, with no time comparison): put at the queue's back
    /// whatever its time, so a file not in time order stays as it is, and the later inserts walk it as the exe's do.
    /// Its caller is the event's creator; [`World::load`] gives the record's own.
    pub fn queue_restored(&mut self, to: u32, queued: Queued) {
        let caller = queued.event.creator;
        self.push_restored(caller, to, queued);
    }

    /// [`Self::queue_restored`] with the record's caller (field 0x40F9, which `CAIEvent::ReadBaseFromSave` 0x0079BF60 reads
    /// into the node's +0xC for every id).
    fn push_restored(&mut self, caller: u32, to: u32, queued: Queued) {
        let delayed = queued.at > self.now;
        self.queue.push((to, queued, delayed, caller)); // AIEventList::PushBack, CALL 0x0064ABD9
    }

    /// `AIMaster::Load` (0x0064AAD0): a save's AI event list (field 0x40F6) read back element by element in file order,
    /// each record that `CAIEvent::ReadFromSave` (0x0079C0C0) keeps appended to the queue (`AIEventList::PushBack`, the call
    /// at 0x0064ABD9) with no time comparison, and each it does not deleted (slot 0 at 0x0064ABCD). Answers how many were
    /// kept.
    ///
    /// The record's id alone decides (the switch at 0x0079C0F0): one of [`SAVED_PLAIN_EVENTS`] is read as its five base
    /// fields, whatever else the record holds ([`World::restore_plain_event`]); one of [`SAVED_DATA_EVENTS`] with its script
    /// event too, which is always kept (`ReadBaseFromSave` 0x0079BF60 and `CScriptEvent::ReadFromSave` 0x0069CDC0 both
    /// answer true), a record without that struct reading the constructor's event (`CScriptEvent::CScriptEvent`
    /// 0x0069BAC0: type 0, no creator or target, no script); any other id is deleted. The due time is the record's day and
    /// milliseconds as written (`ReadBaseFromSave` reads them raw), one already past included, so it keeps its own moment
    /// and the next save writes it again ([`World::write_event_queue`]); the world timer is the save's already
    /// ([`World::set_clocks`]).
    ///
    /// An event that names no target of its own takes the object it is delivered to, which `CCObject::DeliverEventScript`
    /// (0x006985F0) gives it when it runs.
    ///
    /// The caller of a record (field 0x40F9, the node's +0xC, which `ReadBaseFromSave` reads for ids 10 and 0x18 as for
    /// the rest) is kept with its entry, apart from the event's creator, and the next save writes it back
    /// ([`World::write_event_queue`]).
    ///
    /// The list reader's null checks (0x0064AB5E, 0x0064AB84) and the failed allocation (0x0064AB9A) have no case here: the
    /// records come parsed. The exe answers a constant 1 (`MOV EAX, 0x1` at 0x0064ABEB), whatever it kept; this answers the
    /// count kept, for the load's log.
    pub fn load(&mut self, records: impl IntoIterator<Item = ReadEvent>) -> usize {
        let mut kept = 0;
        for record in records {
            let moment_ms = f64::from(record.day) * DAY_MS as f64 + f64::from(record.time);
            let at = (moment_ms - self.timer_offset_ms) / 1000.0;
            if SAVED_PLAIN_EVENTS.contains(&record.id) {
                kept += usize::from(self.restore_plain_event(record.id, record.caller, record.target, at));
                continue;
            }
            if !SAVED_DATA_EVENTS.contains(&record.id) {
                continue; // CAIEvent::ReadFromSave answers false: deleted at 0x0064ABCD
            }
            let ReadScriptEvent { mut event, script } = record.data.unwrap_or(ReadScriptEvent {
                event: crate::scripting::events::EventData::new(0),
                script: None,
            });
            if event.target == crate::scripting::value::OBJECT_INVALID {
                event.target = record.target;
            }
            let mut queued = Queued { at, event, script };
            if record.id == LOCATION_EVENT {
                queued.event.plain = Some(LOCATION_EVENT); // as `restore_location_event` marks it
            }
            self.push_restored(record.caller, record.target, queued);
            kept += 1;
        }
        kept
    }

    /// An area's objects let go (the party left it; the host wrote them to the save tree first): destroyed with what they
    /// hold. The queue is left alone, as the engine's is (lib-agent-2): AIMaster's one global queue (app+0x1AC) is
    /// neither purged nor saved by an area swap (0x00683C80 writes no events); an event is delivered by target id,
    /// and ProcessEvent (0x0064A8C0) frees it silently when no object answers (0x0064A9B5, `dispatch`). So one not
    /// yet due reaches the object rebuilt under the same id, and one that falls due while the object is absent is
    /// dropped. A creator is never resolved, only passed through. The perception lists keep the dead ids until the
    /// perceiver's next update drops them by lookup (perception.rs). What the host keeps by object id (the
    /// not-yet-delivered CREATURE_SPAWN_DEAD, path blockers, the additive animations, the walkers' motion) is
    /// dropped here, and the melee rings: released as the attacker's command ends (0x006A3610, 0x007CC060). A destroyed creature's
    /// command ends before it goes: `CCCreature::~CCCreature` (0x006BAFE0) and event 0xB's handler (`CCObject::EventHandler`
    /// 0x00698A50, slot 0xFC) both run `CCCreature::RemoveFromArea` (0x006B6E60), which calls `ClearAllCommands(1, 0)`
    /// (0x0073C930), whose `ClearCurrentCommand` (0x0073C730) ends the current command through `Commands::End`: `EndShared`
    /// (0x00746900, at 0x00746A65) releases the claim on the target's rings. So the claims go with the attacker, here at once (a claim by
    /// a missing id would otherwise mark a place taken, `MeleeRing::MarkPerceivedBody` 0x007CC870).
    pub fn unload(&mut self, ids: &[u32]) {
        let gone: std::collections::HashSet<u32> = ids.iter().copied().collect();
        for id in ids {
            self.destroy(*id);
        }
        self.spawn_dead_pending.retain(|o| !gone.contains(o));
        self.release_shown.retain(|(o, _, _)| !gone.contains(o));
        self.path_blockers.retain(|k, v| !gone.contains(k) && !gone.contains(v));
        self.additive_animations.retain(|(o, ..)| !gone.contains(o));
        self.effect_poses.retain(|(o, ..)| !gone.contains(o));
        self.deactivated_at_end.retain(|o, _| !gone.contains(o));
        self.party_state.motion.retain(|o, _| !gone.contains(o));
        // A non-party follower stays with its area (RemovePartyFromArea 0x006C8720 takes only the pool): unloaded with it, it
        // leaves the list, and the area's load lists it again.
        self.party_state.non_party.retain(|o| !gone.contains(o));
        for id in ids {
            self.melee.forget(*id);
        }
    }

    /// Whether an event of this kind waits in the queue (a load ends its game mode when its last event has run).
    pub fn has_queued(&self, kind: i32) -> bool {
        self.queue
            .iter()
            .any(|(_, q, ..)| q.event.plain.is_none() && q.event.kind == kind)
    }

    /// How many events wait.
    pub fn waiting(&self) -> usize {
        self.queue.len()
    }

    /// Removes an object, and says so in `destroyed`. An item leaves whoever holds it (items.rs);
    /// the items an object holds go with it.
    pub fn destroy(&mut self, id: u32) -> Option<Object> {
        // A creature destroyed in an area is taken out of it first (`~CCCreature` 0x006BAFE0 calls `RemoveFromArea` 0x006B6E60 where
        // `CCObject::GetArea` 0x00695CD0 finds one): its regions left with EXIT to each (0x006AE100 with an empty
        // set, aoe.rs), its areas of effect removed from the area, its commands cleared.
        let creature = self.objects.get(&id).is_some_and(|o| o.kind == ObjectType::Creature);
        // Before that it leaves the party (`CCParty::Remove` and `RemoveFromPartyPool` forced, 0x006BB120 and 0x006BB131).
        if creature {
            crate::game::party::membership::remove_destroyed(self, id);
        }
        let in_area = creature
            && self
                .objects
                .get(&id)
                .is_some_and(|o| self.objects.get(&o.area).is_some_and(|a| a.kind == ObjectType::Area));
        if in_area {
            crate::game::commands::functions::remove_from_area(
                &mut crate::scripting::functions::Functions::new(self),
                id,
            ); // CALL 0x006BB143
        }
        if creature {
            // Off the corpses waiting to decay (`VectorRemoveValue` on 0x00C3552C, 0x006BB15D), the list's only remover
            // besides the decay's own end.
            self.decay.forget(id);
            // Off its AI level's list (`AIMaster::ClearAILevel` 0x0064B240, CALL 0x006BB20F, with the AI master app+0x1AC).
            crate::ai::ai_level::clear_ai_level(self, id);
        }
        // An item's destructor (`CCItem::~CCItem` 0x00755F60) clears its AI level too (`AIMaster::ClearAILevel` 0x0064B240,
        // CALL 0x0075607A): an item holds none (-1) unless a script gave it one (`ForScript_SetAILevel` 0x0064B480), and
        // then it leaves that level's list as it is destroyed. Its other steps leave nothing here: the tag index entry it
        // drops (0x00600270) is `tagged`'s filter over the objects there are, its `RemoveFromArea` (0x00697060, where its
        // possessor has an area, `CCItem::GetArea` 0x00753030) takes it off lists the object's removal below ends, and its
        // animation's release (0x00752B80) is the host's.
        // So do a placeable's, a trigger's and an area of effect's (`AIMaster::ClearAILevel` called by `CCPlaceable`'s
        // 0x00751160, `CCTrigger`'s 0x0079ADD0 and `CCAreaOfEffectObject`'s 0x007E5770): off list 0, or the list a script
        // moved it to.
        if self.objects.get(&id).is_some_and(|o| {
            matches!(
                o.kind,
                ObjectType::Item | ObjectType::Placeable | ObjectType::Trigger | ObjectType::AreaOfEffect
            )
        }) {
            crate::ai::ai_level::clear_ai_level(self, id);
        }
        // An object's destructor ends all its effects with the script events off (the effects holder's 0x007A16F0, called
        // from the object destructors at 0x0069A297 and 0x0068AADF: each valid effect through EndEffect 0x007A0A90): no
        // REMOVE_EFFECT is raised, but a native type's remove handler runs. The area of effect an EFFECT_TYPE_AOE effect
        // made (0x007A0520) is asked to be destroyed. The other native handlers (visuals, movement rate, alpha) leave
        // nothing in this world once their holder is gone.
        let areas: Vec<u32> = self.objects.get(&id).map_or_else(Vec::new, |o| {
            o.effects
                .valid()
                .filter(|e| e.kind == crate::game::effects::TYPE_AOE)
                .filter_map(|e| e.objects.first().copied())
                .collect()
        });
        for aoe in areas {
            crate::game::combat::aoe::area_of_effect_effect_ended(self, aoe);
        }
        let o = self.objects.remove(&id)?;
        self.destroyed.push(id);
        // ~CCObject (0x0069A140) ends every bark the object owns or takes part in, its voice's fade cut (`Clear(id, 0, 1)`).
        let clear = crate::conversation::BarkClear::of(id, true);
        if !self.bark_clears.contains(&clear) {
            self.bark_clears.push(clear);
        }
        // Its floaties go with it (`RemoveFloatiesOfOwner` 0x0063DD70, the floaty layer's `markers` for an object gone), and its
        // visual effects are stopped gracefully (`RemoveEffectsOfObject(id, true)` 0x0079EC20, ~CCObject's at 0x0069A440). A
        // creature's are destroyed at once before that (`~CCCreature` passes false, `PUSH EBX` at 0x006BB373, CALL 0x006BB37C).
        self.vfx_removals.push((id, o.kind != ObjectType::Creature));
        // A creature that has a sound set (+0x980, its name's length, tested at 0x006BB3CD) lets its project go
        // (`SoundManager::UnloadProject` 0x005B8630, CALL 0x006BB3E4).
        if o.kind == ObjectType::Creature
            && let Some(set) = o
                .strings
                .get(crate::world::creature::SOUND_SET)
                .filter(|s| !s.is_empty())
        {
            self.sound_set_unloads.push((self.sound_set_loads.len(), set.clone()));
        }
        self.visible_order.retain(|&v| v != id);
        // ~CCObject (0x0069A140): each object attached to it (the +0x108 list, an area of effect an effect of another made)
        // has its link to its owner (+0x118) set to -1; it is taken off its own owner's list, which is derived from the
        // links here (`carry_attached`) and so needs no step.
        for x in self.objects.values_mut() {
            if let Some(a) = x.aoe.as_mut().filter(|a| a.owner == id) {
                a.owner = OBJECT_INVALID;
            }
        }
        // An area of effect gone leaves no creature listed in it (the engine's creature drops the id at its next
        // crossing, GetObjectById answering none).
        if o.kind == ObjectType::AreaOfEffect {
            for c in self.objects.values_mut() {
                c.creature.regions.retain(|&a| a != id);
            }
        }
        if let Some(item) = &o.item {
            crate::game::items::release(self, id, &o.tag, item);
        }
        // An item's destructor (CCItem 0x00755F60) deletes each rune in its slots (+0x4BC) with it.
        let runes = o
            .item
            .iter()
            .flat_map(|i| i.runes.iter().copied())
            .filter(|&r| r != crate::scripting::value::OBJECT_INVALID);
        let held: Vec<u32> = o
            .equipped
            .values()
            .chain(o.weapon_sets.values())
            .chain(&o.inventory)
            .copied()
            .chain(runes)
            .collect();
        for item in held {
            self.destroy(item);
        }
        // A creature's destructor (0x006BAFE0) destroys its body bag (+0x790) with it only while the bag is still a body bag
        // (+0x600 != 0, 0x006BB17F; JZ 0x006BB185 skips it): the decay's `InitBodyBagFromCreature` (0x007526F0) clears that
        // flag, so a decayed corpse's bag stays, its link (+0x664) left as it was.
        if o.kind == ObjectType::Creature
            && let Some(&bag) = o.state.get("body_bag")
            && self.get(bag as u32).is_some_and(|b| {
                b.kind == ObjectType::Placeable
                    && b.state
                        .get(crate::world::objects::placeables::IS_BODY_BAG)
                        .is_some_and(|&f| f != 0)
            })
        {
            self.destroy(bag as u32);
        }
        Some(o)
    }

    /// The destroy events due by now, delivered ahead of the queue's other events, which are left: a test's shorthand for
    /// the drain where only the destroys are looked at. The drain itself takes each at its place
    /// ([`Self::next_due_event`]).
    #[cfg(test)]
    pub(crate) fn destroy_due(&mut self) {
        let now = self.now;
        let (due, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.queue).into_iter().partition(|(to, q, ..)| {
            q.event.plain == Some(destroy::DESTROY_EVENT)
                && q.at <= now
                && self.get(*to).is_none_or(|o| o.kind != ObjectType::AreaOfEffect)
        });
        self.queue = kept;
        for (id, ..) in due {
            destroy::deliver(self, id);
        }
    }

    /// Takes the next event due by now that runs a script: the front of the time-ordered queue, where it is due
    /// ([`Self::is_front_event_due`]; see `insert_later` and `insert_now` for the order of events due together), the
    /// engine events before it delivered on the way, each at its place ([`Self::next_due_event`]). While the world is held
    /// only those delivered at once are (`held`).
    pub fn next_due(&mut self) -> Option<Queued> {
        self.next_due_to().map(|(_, q)| q)
    }

    /// The next event due, as `next_due`, with the object it is delivered to. An area of effect's destroy met on the way
    /// is delivered with no script runner, so the EXITs its removal raises are queued (a test, a host without scripts; the
    /// frame's drain delivers it with its runner, `events::dispatch`).
    pub fn next_due_to(&mut self) -> Option<(u32, Queued)> {
        loop {
            match self.next_due_event()? {
                Due::Handled => {}
                Due::AreaOfEffectDestroy(aoe) => {
                    crate::scripting::functions::Functions::new(self).area_of_effect_destroy_event(aoe);
                }
                Due::Script(to, queued) => return Some((to, *queued)),
            }
        }
    }

    /// One turn of the drain's loop in `AIMaster::UpdateState` (0x0064AE30): while an event is pending (`EventPending`
    /// 0x0064A850, [`Self::is_front_event_due`]) the front is popped (`PopEvent` 0x0064A8A0, the call at 0x0064AEC4) and
    /// delivered (`AIMaster::ProcessEvent` 0x0064A8C0, the call at 0x0064AED4), whatever its kind: a destroy (0xB) is an
    /// event at its place in the list as any other, so the events queued to an object ahead of its destroy reach it first,
    /// and each event taken is one the budget's test stood before. None when none is due.
    ///
    /// The engine events whose handler needs nothing of the caller are delivered here and answered as [`Due::Handled`]:
    /// the destroy of any object but an area of effect ([`destroy::deliver`]) and a creature's event 0x18
    /// ([`Self::handle_location_event`]). The rest are the caller's to deliver.
    pub fn next_due_event(&mut self) -> Option<Due> {
        crate::game::effects::projectiles::land_projectiles(self);
        self.stack_uses_due();
        let Some(at) = self.is_front_event_due() else {
            self.load_step_pause(None); // GameModeLoading::Update's AreaLoadSteps, CALL 0x006C9705
            return None;
        };
        let (to, queued, ..) = self.queue.remove(at);
        Some(match queued.event.plain {
            // An engine event is the creature handler's own and runs no script, in the queue's order (0x006A2633).
            Some(LOCATION_EVENT) => {
                self.handle_location_event(to, &queued.event); // ProcessEvent's call of slot 0xC8, 0x0064A950
                Due::Handled
            }
            Some(destroy::DESTROY_EVENT) => {
                if self.get(to).is_some_and(|o| o.kind == ObjectType::AreaOfEffect) {
                    Due::AreaOfEffectDestroy(to) // CCAreaOfEffectObject::EventHandler, 0x007E4A50
                } else {
                    destroy::deliver(self, to);
                    Due::Handled
                }
            }
            _ => {
                self.load_step_pause(Some(queued.event.kind)); // AreaLoadSteps, CALL 0x006C9705
                Due::Script(to, Box::new(queued))
            }
        })
    }

    /// `ClientAIMaster::IsFrontEventDue` (0x006499D0), the server's `AIMaster::EventPending` (0x0064A850) alike: the front
    /// event, where it is due by now (`CompareTimes` 0x00A35BE0 answering 0 or less, `SETLE` at 0x00649A0D), and none with
    /// the queue empty (0x006499D4). Only the front is looked at: a due event behind one not yet due waits for it, as in a
    /// queue a save left out of order ([`World::queue_restored`]). The front is the first event this drain hands on: while
    /// the world is held the delayed events wait; and the world map's load step holds its kinds.
    fn is_front_event_due(&self) -> Option<usize> {
        let front = self.queue.iter().position(|(_, q, delayed, _)| {
            !(self.held && *delayed) && !self.world_map_holds(q.event.kind) // load step 7, 0x006C91F2
        })?;
        (self.queue[front].1.at <= self.now).then_some(front)
    }

    /// The `nth` object (from 0) with a tag, as GetObjectByTag (211) finds it in the module's tag
    /// index (+0x198), read by lib-agent-2 (2026-10-18): the index is sorted by an ordinal,
    /// case-sensitive compare of the tag, and an object is inserted at the lower bound of its tag
    /// (0x005FF370, 0x00602650), before every entry of the same tag; the search answers entry
    /// [lower bound + nth] (checked). So among equal tags the newest registration comes first:
    /// one is made when an object is added and again at every SetTag, even to the same tag
    /// (`Object::registered`). No active test and no type filter.
    ///
    /// The index holds the current area list's areas and their objects (a swap builds every area
    /// of the new list, 0x006FABB0, and deletes the old list's, 0x006FBEE0, each object and area
    /// leaving the index as it goes: checked for areas and creatures), and what outlives a swap:
    /// the party pool's creatures and the items they hold (dev/PARTY.md, "A list swap"), and the
    /// module. The host builds every area of the list at its load (`transition::areas_to_build`) and lets them all go at a
    /// swap (`transition::areas_to_let_go`, then `unload`), so an object of an area of the list the party has not entered is
    /// found as in the exe; the index is this filter over the objects there are: `in_index`. Where no list is known
    /// (`current_list` none: a level shown alone, the tests) every object is searched.
    pub fn by_tag(&self, tag: &str, nth: usize) -> Option<u32> {
        self.tagged(tag).get(nth).copied()
    }

    /// Every object `by_tag` finds with a tag, in its order.
    /// The tag is compared exactly, case and all, each side cut to its first 64 UTF-16 units as
    /// the index holds them, and the party is never found: it is not in the index
    /// (`CCModule::ForScript_GetObjectByTag` 0x005FF450, DAOLib dev/script_commands/objects.md).
    pub fn tagged(&self, tag: &str) -> Vec<u32> {
        // Compared in place, with no copy of each object's tag: this runs over every object at each call (#333).
        fn cut(t: &str) -> impl Iterator<Item = u16> + '_ {
            t.encode_utf16().take(TAG_INDEX_UNITS)
        }
        let matching: Vec<&Object> = self
            .objects
            .values()
            .filter(|o| o.kind != ObjectType::Party && cut(&o.tag).eq(cut(tag)))
            .collect();
        // The pool, a walk over every object too, only for a tag something has.
        let pool = match &self.current_list {
            Some(_) if !matching.is_empty() => crate::game::party::membership::pool(self),
            _ => Vec::new(),
        };
        let mut found: Vec<(u64, u32)> = matching
            .into_iter()
            .filter(|o| self.in_index(o, &pool))
            .map(|o| (o.registered, o.id))
            .collect();
        found.sort_unstable_by(|a, b| b.cmp(a));
        found.into_iter().map(|(_, id)| id).collect()
    }

    /// Whether the exe's tag index would hold an object (`by_tag`): the module (and the party, which
    /// `tagged` leaves out all the same); an
    /// area of the current list; a creature of the party pool; an item by whoever holds it; any
    /// other object by its area.
    fn in_index(&self, o: &Object, pool: &[u32]) -> bool {
        let Some(list) = &self.current_list else { return true };
        let mut o = o;
        // Bounded: an item held by an item is not expected, a cycle never.
        for _ in 0..8 {
            match o.kind {
                ObjectType::Module | ObjectType::Party => return true,
                ObjectType::Area => return o.list == *list,
                _ if pool.contains(&o.id) => return true,
                _ => {}
            }
            let holder = o.item.as_ref().map_or(OBJECT_INVALID, |i| i.owner);
            let next = if holder != OBJECT_INVALID { holder } else { o.area };
            match self.get(next) {
                Some(n) => o = n,
                None => return false,
            }
        }
        false
    }

    /// `CCModule::GetObjectIdByTag` (0x005FF580): the `skip`th object (from 0) of type `kind` found by its tag without case
    /// in the module's tag index (the objects `in_index` holds, sorted as `SetNamedSlot` 0x00602650 keeps them: by the cut
    /// tag's units, case-sensitively, and of equal tags the newest registration first). The asked tag is cut as the index's
    /// are (`ECString::Left` at 0x005FF5BF); the walk starts at its case-sensitive lower bound (`FindTagIndex`, 0x005FF5DC)
    /// and stops at the first entry whose tag differs from it without case (`EqualsNoCase`, JZ at 0x005FF662), so an entry
    /// that differs by case and sorts before the key is never reached, nor one past an entry of another tag. An entry of
    /// another type is passed over and the walk goes on (0x005FF6CC); one of the type counts `skip` down (0x005FF6D5).
    pub fn get_object_id_by_tag(&self, tag: &str, kind: ObjectType, skip: usize) -> Option<u32> {
        use crate::world::transition::{tag_units, units_equal_no_case};
        let pool = match &self.current_list {
            Some(_) => crate::game::party::membership::pool(self),
            None => Vec::new(),
        };
        let mut index: Vec<(Vec<u16>, u64, u32, ObjectType)> = self
            .objects
            .values()
            .filter(|o| o.kind != ObjectType::Party && self.in_index(o, &pool))
            .map(|o| (tag_units(&o.tag), o.registered, o.id, o.kind))
            .collect();
        index.sort_unstable_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
        let key = tag_units(tag);
        let lower = index.partition_point(|e| e.0 < key);
        index[lower..]
            .iter()
            .take_while(|e| units_equal_no_case(&e.0, &key))
            .filter(|e| e.3 == kind)
            .nth(skip)
            .map(|e| e.2)
    }

    /// `CCModule::GetWaypointIdByTag` (0x005FF890): the first waypoint of a tag ([`World::get_object_id_by_tag`] with the
    /// waypoint type pushed from 0x00B59402, none skipped).
    pub fn get_waypoint_id_by_tag(&self, tag: &str) -> Option<u32> {
        self.get_object_id_by_tag(tag, ObjectType::Waypoint, 0)
    }

    /// A tag registered again (SetTag, 0x00602650's insert after a removal): the object goes before
    /// every other of its tag.
    pub fn register(&mut self, id: u32) {
        self.registrations += 1;
        let at = self.registrations;
        if let Some(o) = self.objects.get_mut(&id) {
            o.registered = at;
        }
    }

    /// The running campaign's `CampaignCIFPackagesList` (ModuleResourceManager +0x84, filled by LoadModuleResources
    /// 0x005FCE80 at 0x005FD8E1; DAOLib dev/script_commands/item_prop.md).
    pub fn set_packages(&mut self, packages: impl IntoIterator<Item = String>) {
        self.packages = packages.into_iter().collect();
    }

    /// `ModuleResourceManager::IsPackageLoaded` (0x005FBC10): whether any entry of the campaign's package list (the
    /// vector at +0x88..+0x8C, 0x1C-byte strings, read in order) equals the name once both are lowercased by
    /// `String::ToLowerAscii` (0x004C3970, at 0x005FBC4D and 0x005FBCCE: A to Z only, other letters as they are) and
    /// compared whole (`operator==` 0x004C0DE0). An empty list answers false (0x005FBC68).
    pub fn is_package_loaded(&self, name: &str) -> bool {
        self.packages.iter().any(|p| p.eq_ignore_ascii_case(name))
    }

    /// The campaign's area lists (the host's, from its .cif): each area's resref and tag with the
    /// list (the tree's top-level group) it belongs to. Areas already added take theirs.
    pub fn set_area_lists(&mut self, areas: impl IntoIterator<Item = (String, String)>) {
        self.area_lists = areas.into_iter().map(|(a, l)| (a.to_ascii_lowercase(), l)).collect();
        let lists: Vec<(u32, String)> = self
            .objects
            .values()
            .filter(|o| o.kind == ObjectType::Area)
            .map(|o| {
                let list = self.list_named(&o.resref).or_else(|| self.list_named(&o.tag));
                (o.id, list.unwrap_or_default())
            })
            .collect();
        for (id, list) in lists {
            if let Some(o) = self.objects.get_mut(&id) {
                o.list = list;
            }
        }
    }

    /// Whether the module has an area of this tag, as `CCModule::ForScript_DoAreaTransition` (0x00600A40) asks it: the
    /// campaign's areas (`set_area_lists`, each by its tag and resref) and the areas made, the tag compared without case
    /// (the engine's area map is keyed by tag).
    pub fn module_has_area(&self, tag: &str) -> bool {
        self.area_lists.contains_key(&tag.to_ascii_lowercase())
            || self
                .objects
                .values()
                .any(|o| o.kind == ObjectType::Area && o.tag.eq_ignore_ascii_case(tag))
    }

    /// The area list an area is in (`al_*.rim`, the campaign's), by its resref or tag.
    pub fn list_of(&self, area: &str) -> Option<String> {
        self.list_named(area)
    }

    /// The entries of the current list, by area tag, the ones `CSAreaList::UpdateStep` (0x006FA700) walks (+0xB8 to +0xBC,
    /// 0x48 bytes each, the area id first): in the order `CSAreaList::ReadAreas` (0x006FBFF0) pushed them, which is not the
    /// order the areas were made in (the host makes the area arrived in before the rest of the list). An entry names its
    /// area whether or not it is made; `transition::area_named` finds it. None while no list is current: no step is made.
    pub fn current_list_entries(&self) -> Vec<&str> {
        let Some(list) = self.current_list.as_deref() else {
            return Vec::new();
        };
        self.list_order.areas(list)
    }

    /// The list of the area the party is in.
    pub fn current_list(&self) -> Option<&str> {
        self.current_list.as_deref()
    }

    fn list_named(&self, area: &str) -> Option<String> {
        self.area_lists.get(&area.to_ascii_lowercase()).cloned()
    }

    /// The party entered an area: its list becomes the current one (none for an area of no known
    /// list, and then `by_tag` searches everything).
    pub fn enter(&mut self, area: u32) {
        self.current_list = self.get(area).map(|a| a.list.clone()).filter(|l| !l.is_empty());
        // A list other than the one the party was in is a new `CSAreaList`, whose scripts run once (list_scripts.rs);
        // the shared character stage is none.
        let stage = self
            .get(area)
            .is_some_and(|a| crate::scripting::list_scripts::is_shared_stage(&a.tag));
        let list = self.current_list.clone().filter(|_| !stage);
        // A new list's step starts at its first entry: the constructor 0x006FBE50 zeroes the cursor +0xC4 (0x006FBEA7), and
        // `CSAreaList::ReadAreas` (0x006FBFF0) zeroes it again with the load cursor +0xC8 once the entries are read (0x006FC361).
        if self.list_scripts.entered(list) {
            self.area_cursor = 0;
        }
    }
}

impl Object {
    /// Whether it is active as the exe's test answers (0x00699FA0: +0x2C5 set and +0x421 clear,
    /// dev/PARTY.md): active and no deactivation pending. `GetObjectActive` and the searches'
    /// filter (0x0067FEC0) ask it.
    pub fn is_active(&self) -> bool {
        self.active && !self.deactivating
    }
}

#[cfg(test)]
mod lod_state_tests {
    use super::*;

    /// `ForceModelLevel` (0x007CD160): every level but the lod unavailable, `~(1 << (lod & 0x1F)) & 0xF`; -1 and 4 and up leave
    /// none free.
    #[test]
    fn force_model_level_0x007cd160_frees_only_the_actors_level() {
        /// Fixture: the cut's usual CutsceneActorLod, and one past the four levels.
        const NO_LOD: i32 = -1;
        /// Fixture: a lod past the four levels.
        const PAST_LEVELS: i32 = 5;
        /// Fixture: the cut's lod 2.
        const LOD_2: i32 = 2;
        /// Fixture: lod 2's mask, every level but 2 (0b1011).
        const LOD_2_MASK: u8 = 0b1011;
        /// Fixture: lod 0's mask, levels 1 to 3 (0b1110).
        const LOD_0_MASK: u8 = 0b1110;
        assert_eq!(forced_unavailable_levels(NO_LOD), MODEL_LEVELS);
        assert_eq!(forced_unavailable_levels(PAST_LEVELS), MODEL_LEVELS);
        assert_eq!(forced_unavailable_levels(0), LOD_0_MASK);
        assert_eq!(forced_unavailable_levels(LOD_2), LOD_2_MASK);
    }

    /// `Actor::Bind` forces the levels (0x007E39C6) before `BindLookAt` saves them (0x007F24C9), so `ReleaseLookAt`'s restore
    /// (0x007F2839) puts back the forced levels, not the ones from before the cut (#467), and clears what it kept.
    #[test]
    fn save_lod_state_0x006952a0_after_the_force_keeps_the_cuts_levels_past_the_release() {
        let mut w = World::default();
        let hero = w.hero();
        let o = w.get_mut(hero).unwrap();
        assert_eq!(o.unavailable_levels, 0);
        o.force_model_level(-1);
        o.save_lod_state(NO_MODEL_LEVEL);
        o.restore_lod_state();
        assert_eq!(o.unavailable_levels, MODEL_LEVELS);
        assert_eq!(o.saved_unavailable_levels, 0);
        // A save before any force keeps level 1's bit, as `GetUnavailableLevels` answers it (0x00A5CB10).
        let mut fresh = w.get(hero).unwrap().clone();
        fresh.unavailable_levels = 0;
        fresh.save_lod_state(NO_MODEL_LEVEL);
        fresh.restore_lod_state();
        assert_eq!(fresh.unavailable_levels, LEVEL_1_UNAVAILABLE);
    }

    /// `CCObject::GetUnavailableLevels` (0x00695240) answers a model's levels as `AnimBase::UnavailableLevels` (0x00A5CB10,
    /// `OR EAX, 2`) does: level 1 set, so none stored answers level 1 alone and a forced set answers itself with level 1.
    #[test]
    fn get_unavailable_levels_0x00695240_sets_level_1_on_a_models_levels() {
        let mut w = World::default();
        let hero = w.hero();
        let o = w.get_mut(hero).unwrap();
        assert_eq!(o.get_unavailable_levels(), LEVEL_1_UNAVAILABLE);
        o.force_model_level(0);
        assert_eq!(
            o.get_unavailable_levels(),
            forced_unavailable_levels(0) | LEVEL_1_UNAVAILABLE
        );
        o.force_model_level(-1);
        assert_eq!(o.get_unavailable_levels(), MODEL_LEVELS);
    }

    /// The model's other bits are passed through as stored (0x00A5CB10 reads +0x15C whole): each level's bit, with level 1
    /// set or not before, comes back with level 1 added and nothing else changed.
    #[test]
    fn get_unavailable_levels_0x00695240_passes_the_other_levels_through() {
        let mut w = World::default();
        let hero = w.hero();
        let o = w.get_mut(hero).unwrap();
        for levels in [0b0001, 0b0100, 0b1000, 0b1101, 0b0010, 0b1111] {
            o.unavailable_levels = levels;
            assert_eq!(o.get_unavailable_levels(), levels | LEVEL_1_UNAVAILABLE, "{levels:#b}");
            // A read: the stored levels stay as they were.
            assert_eq!(o.unavailable_levels, levels, "{levels:#b}");
        }
    }

    /// `SaveLodState` (0x006952A0) keeps what the function answers and `RestoreLodState` (0x006952C0) sets it back: a
    /// placeable's levels with level 1, as a creature's.
    #[test]
    fn get_unavailable_levels_0x00695240_is_what_save_lod_state_keeps() {
        let mut w = World::default();
        let placeable = w.add(ObjectType::Placeable, "q", "q", w.module(), Vec3::ZERO);
        let o = w.get_mut(placeable).unwrap();
        // Forced to level 1, the one level the force leaves free and the answer takes away again.
        o.force_model_level(1);
        assert_eq!(o.unavailable_levels & LEVEL_1_UNAVAILABLE, 0);
        o.save_lod_state(NO_MODEL_LEVEL);
        assert_eq!(o.saved_unavailable_levels, o.get_unavailable_levels());
        assert_eq!(o.saved_unavailable_levels, MODEL_LEVELS);
        o.restore_lod_state();
        assert_eq!(o.unavailable_levels, MODEL_LEVELS);
    }

    /// `SaveLodState` (0x006952A0) keeps `GetUnavailableLevels`' answer at +0x424 (0x006952AB): the stored levels with level
    /// 1 added, even where level 1 was clear.
    #[test]
    fn save_lod_state_0x006952a0_keeps_the_levels_with_level_1() {
        let mut w = World::default();
        let hero = w.hero();
        let o = w.get_mut(hero).unwrap();
        o.unavailable_levels = 0b0101;
        o.save_lod_state(NO_MODEL_LEVEL);
        assert_eq!(o.saved_unavailable_levels, 0b0101 | LEVEL_1_UNAVAILABLE);
    }

    /// `SaveLodState` keeps slot 0x64's answer at +0x428 (0x006952B8): `GetModelLodLevel` (0x00695DE0), the level its model is
    /// drawn at, -1 with no model.
    #[test]
    fn save_lod_state_0x006952a0_keeps_the_model_level() {
        let mut w = World::default();
        let hero = w.hero();
        w.model_levels.insert(hero, 3);
        let level = w.get_model_lod_level(hero);
        assert_eq!(level, 3);
        w.get_mut(hero).unwrap().save_lod_state(level);
        assert_eq!(w.get(hero).unwrap().saved_model_level, 3);

        let placeable = w.add(ObjectType::Placeable, "q", "q", w.module(), Vec3::ZERO);
        let none = w.get_model_lod_level(placeable);
        assert_eq!(none, NO_MODEL_LEVEL);
        w.get_mut(placeable).unwrap().save_lod_state(none);
        assert_eq!(w.get(placeable).unwrap().saved_model_level, NO_MODEL_LEVEL);
    }

    /// `SaveLodState` writes only +0x424 and +0x428: the model's stored levels and the level it is drawn at are read, not
    /// changed.
    #[test]
    fn save_lod_state_0x006952a0_changes_nothing_it_reads() {
        let mut w = World::default();
        let hero = w.hero();
        w.model_levels.insert(hero, 2);
        let level = w.get_model_lod_level(hero);
        let o = w.get_mut(hero).unwrap();
        o.unavailable_levels = 0b1000;
        o.save_lod_state(level);
        assert_eq!(o.unavailable_levels, 0b1000);
        assert_eq!(w.model_levels.get(&hero), Some(&2));
    }

    /// Each save stores both values whole (0x006952AB, 0x006952B8): a second save replaces the first's, nothing combined.
    #[test]
    fn save_lod_state_0x006952a0_a_second_save_replaces_the_first() {
        let mut w = World::default();
        let hero = w.hero();
        let o = w.get_mut(hero).unwrap();
        o.unavailable_levels = 0b1001;
        o.save_lod_state(3);
        o.unavailable_levels = 0b0100;
        o.save_lod_state(0);
        assert_eq!(o.saved_unavailable_levels, 0b0100 | LEVEL_1_UNAVAILABLE);
        assert_eq!(o.saved_model_level, 0);
    }

    /// Fixture: a living creature with a model drawn at `level`, in combat so its AI level reads its band (0x007C49B0).
    fn modelled_creature(w: &mut World, level: i32) -> u32 {
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        w.set_dead_for_test(c, false);
        w.model_levels.insert(c, level);
        w.get_mut(c).unwrap().state.insert("combat_state", 1);
        c
    }

    /// `RestoreLodState` (0x006952C0) puts the levels kept at +0x424 back on the model (`SetUnavailableLevels` at
    /// 0x006952CA), level 1 included as the save kept it.
    #[test]
    fn restore_lod_state_0x006952c0_puts_the_kept_levels_back() {
        let mut w = World::default();
        let c = modelled_creature(&mut w, 0);
        let o = w.get_mut(c).unwrap();
        o.unavailable_levels = 0b0100;
        o.save_lod_state(0);
        o.unavailable_levels = MODEL_LEVELS;
        w.restore_lod_state(c);
        assert_eq!(w.get(c).unwrap().unavailable_levels, 0b0100 | LEVEL_1_UNAVAILABLE);
    }

    /// The kept model level goes to slot 0x144 (0x006952E0, `CCCreature::SetModelLodLevel` 0x0069F180): the creature's band
    /// is that level again, whatever the band pass handed it since.
    #[test]
    fn restore_lod_state_0x006952c0_hands_the_kept_level_back_as_the_band() {
        let mut w = World::default();
        for kept in [0, 2, 3] {
            let c = modelled_creature(&mut w, kept);
            let level = w.get_model_lod_level(c);
            w.get_mut(c).unwrap().save_lod_state(level);
            crate::rendering::lod_band::set_band(&mut w, c, Some(if kept == 3 { 0 } else { 3 }));
            w.restore_lod_state(c);
            assert_eq!(crate::rendering::lod_band::band(&w, c), Some(kept), "kept {kept}");
        }
    }

    /// Where the hand-over changed the level, `CCCreature::SetModelLodLevel` runs `UpdateAILevel` at once (0x0069F1BA): a
    /// creature in combat kept at level 0 and since handed band 3 has its AI level chosen anew on band 0
    /// (`AdjustAILevelForBand` 0x007C49B0: base 2, +2 for level 0).
    #[test]
    fn restore_lod_state_0x006952c0_chooses_the_ai_level_anew() {
        let mut w = World::default();
        let c = modelled_creature(&mut w, 0);
        let level = w.get_model_lod_level(c);
        w.get_mut(c).unwrap().save_lod_state(level);
        crate::rendering::lod_band::set_band(&mut w, c, Some(3));
        let far = crate::ai::ai_level::ai_level(&w, c);
        assert_eq!(far, 2);
        w.restore_lod_state(c);
        assert_eq!(crate::ai::ai_level::ai_level(&w, c), 4);
        assert_eq!(
            crate::ai::ai_level::ai_level(&w, c),
            crate::ai::ai_level::chosen_ai_level(&w, c)
        );
    }

    /// The levels are set (0x006952CA) before the band is handed over (0x006952E0): the level the model draws is chosen
    /// with the restored levels (0x00A5D5D5), not the conversation's.
    #[test]
    fn restore_lod_state_0x006952c0_the_band_is_chosen_with_the_restored_levels() {
        let mut w = World::default();
        let c = modelled_creature(&mut w, 0);
        let o = w.get_mut(c).unwrap();
        o.force_model_level(2);
        o.save_lod_state(0);
        // Held at level 3 alone during the conversation.
        o.force_model_level(3);
        w.restore_lod_state(c);
        let o = w.get(c).unwrap();
        let drawn = crate::rendering::model_node::lod_of_band_unavailable(
            crate::rendering::lod_band::band(&w, c),
            o.unavailable_levels,
        );
        assert_eq!(drawn, 2);
    }

    /// After handing over, +0x424 goes to 0 (0x006952E2) and +0x428 to -1 (0x006952EC), the levels and the band it put
    /// back left as they are.
    #[test]
    fn restore_lod_state_0x006952c0_clears_what_it_kept() {
        let mut w = World::default();
        let c = modelled_creature(&mut w, 2);
        let o = w.get_mut(c).unwrap();
        o.unavailable_levels = 0b1000;
        o.save_lod_state(2);
        w.restore_lod_state(c);
        let o = w.get(c).unwrap();
        assert_eq!(o.saved_unavailable_levels, 0);
        assert_eq!(o.saved_model_level, NO_MODEL_LEVEL);
        assert_eq!(o.unavailable_levels, 0b1000 | LEVEL_1_UNAVAILABLE);
        assert_eq!(crate::rendering::lod_band::band(&w, c), Some(2));
    }

    /// An object with no model takes no level (the null model at 0x00695E2B, so no `UpdateAILevel`, 0x0069F1AE): the band
    /// and the AI level it has stay, and its keeping is cleared all the same.
    #[test]
    fn restore_lod_state_0x006952c0_a_creature_with_no_model_takes_no_band() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        w.set_dead_for_test(c, false);
        w.get_mut(c).unwrap().state.insert("combat_state", 1);
        crate::rendering::lod_band::set_band(&mut w, c, Some(3));
        let ai = crate::ai::ai_level::ai_level(&w, c);
        w.get_mut(c).unwrap().save_lod_state(0);
        w.restore_lod_state(c);
        assert_eq!(crate::rendering::lod_band::band(&w, c), Some(3));
        assert_eq!(crate::ai::ai_level::ai_level(&w, c), ai);
        assert_eq!(w.get(c).unwrap().saved_model_level, NO_MODEL_LEVEL);
        assert_eq!(w.get(c).unwrap().saved_unavailable_levels, 0);
    }

    /// A kept -1 (+0x428 as constructed, 0x006999A5) is handed to slot 0x144 as the band -1, which the model's choice reads
    /// as band 0's row (`LevelOrderRow` 0x00617024, in `LodLevelFromBand` 0x00A5D5D0): with the restored levels leaving
    /// level 0 free, the creature draws level 0 and its AI level is chosen on it (base 2, +2).
    #[test]
    fn restore_lod_state_0x006952c0_a_kept_minus_1_draws_band_0s_level() {
        let mut w = World::default();
        let c = modelled_creature(&mut w, 3);
        crate::rendering::lod_band::set_band(&mut w, c, Some(3));
        assert_eq!(w.get(c).unwrap().saved_model_level, NO_MODEL_LEVEL);
        w.restore_lod_state(c);
        assert_eq!(crate::rendering::lod_band::band(&w, c), Some(0));
        assert_eq!(crate::ai::ai_level::ai_level(&w, c), 4);
    }

    /// `Conversation::ReleaseLookAt` (0x007F2800) restores at 0x007F2839: the band kept by the bind is the creature's again.
    #[test]
    fn restore_lod_state_0x006952c0_is_run_by_the_release() {
        let mut w = World::default();
        let c = modelled_creature(&mut w, 2);
        let level = w.get_model_lod_level(c);
        w.get_mut(c).unwrap().save_lod_state(level);
        crate::rendering::lod_band::set_band(&mut w, c, Some(3));
        crate::scripting::functions::Functions::new(&mut w).release_look_at(c, None);
        assert_eq!(crate::rendering::lod_band::band(&w, c), Some(2));
    }

    /// A constructed object keeps -1 at +0x428 (`CCObject::CCObject` 0x006999A5), and `RestoreLodState` (0x006952EC) puts
    /// -1 back after a save.
    #[test]
    fn save_lod_state_0x006952a0_kept_level_is_minus_1_before_and_after() {
        let mut w = World::default();
        let hero = w.hero();
        let o = w.get_mut(hero).unwrap();
        assert_eq!(o.saved_model_level, NO_MODEL_LEVEL);
        o.save_lod_state(2);
        o.restore_lod_state();
        assert_eq!(o.saved_model_level, NO_MODEL_LEVEL);
    }
}

#[cfg(test)]
mod clock_tests {
    use super::*;
    use crate::scripting::commands::IS_HERO;
    use crate::scripting::events::Queued;

    /// #52: IsHero (500) answers the creature's CharType == 1 (0x00660A20): the world's hero has it from its make, a
    /// template's CharType 1 (aluviandarkstar's) gives it, any other value or none (the constructor's 0xFF) does not, an
    /// object not a creature never; a destroy event spares a CharType 1 creature.
    #[test]
    fn is_hero_reads_the_char_type() {
        use crate::game::combat::tests::call;
        use crate::scripting::value::Value::{Int as I, Object as O};
        let mut w = World::default();
        let hero = w.hero();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let other = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let star = w.add(ObjectType::Creature, "star", "aluviandarkstar", area, Vec3::ZERO);
        let odd = w.add(ObjectType::Creature, "odd", "odd", area, Vec3::ZERO);
        let chest = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.get_mut(star).unwrap().state.insert(CHAR_TYPE, 1);
        w.get_mut(odd).unwrap().state.insert(CHAR_TYPE, 2);
        w.get_mut(chest).unwrap().state.insert(CHAR_TYPE, 1);
        let is_hero = |w: &mut World, o: u32| call(w, hero, IS_HERO, &[O(o)]);
        assert_eq!(is_hero(&mut w, hero), [I(1)]);
        assert_eq!(is_hero(&mut w, star), [I(1)]);
        assert_eq!(is_hero(&mut w, other), [I(0)]);
        assert_eq!(is_hero(&mut w, odd), [I(0)]);
        assert_eq!(is_hero(&mut w, chest), [I(0)]);
        assert_eq!(is_hero(&mut w, OBJECT_INVALID), [I(0)]);
        // A destroy event spares a CharType 1 creature, not the other.
        for o in [star, other] {
            destroy::queue(&mut w, o, 0.0);
        }
        w.destroy_due();
        assert!(w.get(star).is_some() && w.get(other).is_none());
    }

    /// IsHero on one object: what the command left on the stack.
    fn is_hero_of(w: &mut World, o: u32) -> Vec<crate::scripting::value::Value> {
        let hero = w.hero();
        crate::game::combat::tests::call(w, hero, IS_HERO, &[crate::scripting::value::Value::Object(o)])
    }

    /// A creature whose CharType byte (+0x7D4) is 1 is a hero: 1 is pushed (`CMP byte [EAX+0x7D4],1` at 0x00660A6C,
    /// `MOV EDI,1` at 0x00660A75).
    #[test]
    fn is_hero_0x00660a20_char_type_1_creature_pushes_1() {
        use crate::scripting::value::Value::Int as I;
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.get_mut(c).unwrap().state.insert(CHAR_TYPE, 1);
        assert_eq!(is_hero_of(&mut w, c), [I(1)]);
    }

    /// A creature with any other CharType, another value or the constructor's [`NO_CHAR_TYPE`] (none set), is not: 0
    /// (the JNZ at 0x00660A73 past `MOV EDI,1`; EDI zeroed at 0x00660A49).
    #[test]
    fn is_hero_0x00660a20_other_char_type_creature_pushes_0() {
        use crate::scripting::value::Value::Int as I;
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let two = w.add(ObjectType::Creature, "two", "two", area, Vec3::ZERO);
        let zero = w.add(ObjectType::Creature, "zero", "zero", area, Vec3::ZERO);
        let unset = w.add(ObjectType::Creature, "unset", "unset", area, Vec3::ZERO);
        w.get_mut(two).unwrap().state.insert(CHAR_TYPE, 2);
        w.get_mut(zero).unwrap().state.insert(CHAR_TYPE, NO_CHAR_TYPE);
        assert_eq!(is_hero_of(&mut w, two), [I(0)]);
        assert_eq!(is_hero_of(&mut w, zero), [I(0)]);
        assert_eq!(is_hero_of(&mut w, unset), [I(0)]);
    }

    /// An object not a creature is never a hero, whatever CharType its state carries: the creature cast (vtable +0x10)
    /// gives null and the JZ at 0x00660A61 skips the read.
    #[test]
    fn is_hero_0x00660a20_not_a_creature_pushes_0() {
        use crate::scripting::value::Value::Int as I;
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let chest = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.get_mut(chest).unwrap().state.insert(CHAR_TYPE, 1);
        w.get_mut(area).unwrap().state.insert(CHAR_TYPE, 1);
        assert_eq!(is_hero_of(&mut w, chest), [I(0)]);
        assert_eq!(is_hero_of(&mut w, area), [I(0)]);
    }

    /// An id that is no object, OBJECT_INVALID or a creature destroyed, pushes 0 (`GetObjectById` null, the JZ at
    /// 0x00660A54).
    #[test]
    fn is_hero_0x00660a20_no_object_pushes_0() {
        use crate::scripting::value::Value::Int as I;
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let gone = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.get_mut(gone).unwrap().state.insert(CHAR_TYPE, 2);
        destroy::queue(&mut w, gone, 0.0);
        w.destroy_due();
        assert!(w.get(gone).is_none());
        assert_eq!(is_hero_of(&mut w, gone), [I(0)]);
        assert_eq!(is_hero_of(&mut w, OBJECT_INVALID), [I(0)]);
    }

    /// One object popped, one int pushed, the stack below left as it was; with no object to pop the command fails and
    /// pushes nothing (the JNZ at 0x00660A32 to the failed return).
    #[test]
    fn is_hero_0x00660a20_pops_one_object_pushes_one_int() {
        use crate::scripting::functions::Functions;
        use crate::scripting::machine::{Machine, Op, Script};
        use crate::scripting::value::Value::{Int as I, Object as O, String as S};
        use std::sync::Arc;
        let mut w = World::default();
        let hero = w.hero();
        let run = |w: &mut World, ops: Vec<Op>| {
            let script = Arc::new(Script::assemble("test", ops));
            let mut m = Machine::default();
            m.caller = hero;
            let r = m.run(&script, &mut Functions::new(w));
            (r.is_ok(), m.stack().to_vec())
        };
        let action = Op::Action {
            command: IS_HERO,
            args: 1,
        };
        let below = S(Arc::from("below"));
        let ops = vec![Op::Const(below.clone()), Op::Const(O(hero)), action.clone(), Op::Retn];
        assert_eq!(run(&mut w, ops), (true, vec![below, I(1)]));
        // Not an object on top: the pop fails.
        let ops = vec![Op::Const(I(1)), action.clone(), Op::Retn];
        let (ok, _) = run(&mut w, ops);
        assert!(!ok);
        // Nothing on the stack at all.
        let (ok, stack) = run(&mut w, vec![action, Op::Retn]);
        assert!(!ok);
        assert!(!stack.contains(&I(0)) && !stack.contains(&I(1)));
    }

    /// A day's seconds into the timer's day and whole days (`WorldTimer::SecondsToDayMilliseconds` 0x00A35CF0, `SecondsToDays`
    /// 0x00A35D80): the two split a count so that days times a day plus the milliseconds is the count.
    #[test]
    fn seconds_split_into_days_and_milliseconds() {
        for seconds in [0.0_f32, 1.5, 7_199.0, 7_200.0, 7_200.5, 14_400.0, 20_000.0, 72_100.25] {
            let (d, ms) = (seconds_to_days(seconds), seconds_to_day_milliseconds(seconds));
            assert!((0..DAY_MS as i32).contains(&ms), "{seconds}");
            let back = f64::from(d) * DAY_MS as f64 + f64::from(ms);
            assert!(
                (back - f64::from(seconds) * 1000.0).abs() < 1.0,
                "{seconds}: {d} days {ms} ms"
            );
        }
        assert_eq!(seconds_to_day_milliseconds(-3.0), 0, "a negative count is none");
        assert_eq!(
            seconds_to_days(7_200.0),
            1,
            "an equal count enters the loop (0x00A35D95): one day's seconds is one day"
        );
        assert_eq!(
            seconds_to_day_milliseconds(7_200.0),
            0,
            "and no milliseconds (0x00A35D1A)"
        );
    }

    /// A held world's timer stands and is the same when let go (Freeze 0x00A35DE0, Unfreeze 0x00A35E20); a time set while it is
    /// frozen (a load) is what it is let go at.
    #[test]
    fn a_held_timer_is_let_go_where_it_was_frozen() {
        let mut w = World {
            now: 120.0,
            ..World::default()
        };
        w.set_clocks(450_280, 5_610_030, 10.0);
        w.set_held(true);
        let at = w.world_timer();
        w.tick(w.now + 50.0);
        assert_eq!(w.world_timer(), at);
        w.set_held(false);
        assert_eq!(w.world_timer(), at, "let go where it was frozen");
        w.set_held(true);
        w.set_clocks(450_300, 100, 10.0);
        w.set_held(false);
        assert_eq!(w.world_timer(), (450_300, 100), "a time set while frozen is kept");
    }

    /// A load puts the world timer and the time played to the save's whatever the host's clock says, and the clocks
    /// go on from there; the queue is read back in the list's order (time first).
    #[test]
    fn the_clocks_go_on_from_a_save() {
        let mut w = World {
            now: 120.0,
            ..World::default()
        };
        w.set_clocks(450_280, 5_610_030, 4_241.0);
        assert_eq!(w.world_timer(), (450_280, 5_610_030));
        assert_eq!(w.play_time() as i32, 4_241);
        w.now = 130.5;
        assert_eq!(w.world_timer(), (450_280, 5_620_530));
        // WorldTime carries the milliseconds into days of 7,200,000.
        assert_eq!(w.timer_after(1_600.0), (450_281, 20_530));
        assert_eq!(
            World::default().world_timer(),
            (450_381, 3_296_000),
            "a new game's date"
        );
        assert_eq!(w.play_time() as i32, 4_251);
        let event = |kind: i32, at: f64| Queued {
            at,
            event: crate::scripting::events::EventData::new(kind),
            script: None,
        };
        w.queue_to(7, event(1, 140.0));
        w.queue_to(8, event(2, 135.0));
        let pending = w.pending_events();
        assert_eq!(
            pending.iter().map(|(to, q)| (*to, q.event.kind)).collect::<Vec<_>>(),
            [(8, 2), (7, 1)],
            "the list is ordered by time: what a save writes is the order of delivery"
        );
    }

    fn event(kind: i32, at: f64) -> Queued {
        Queued {
            at,
            event: crate::scripting::events::EventData::new(kind),
            script: None,
        }
    }

    /// The kinds of the events due now, taken in order.
    fn due(w: &mut World) -> Vec<i32> {
        std::iter::from_fn(|| w.next_due_to())
            .map(|(_, q)| q.event.kind)
            .collect()
    }

    /// A script's cutscene (mode 5) holds the world as 0x005D5540(1) does at its enter (0x00692B17): `now`, the world
    /// timer and so the day clock stand while the host's clock goes on, and the play time, read off the frame's clock,
    /// goes on. Its leave (0x005D5540(0), 0x006925F5) lets it go and `now` goes on from where it stood.
    #[test]
    fn a_cutscene_holds_the_worlds_clock_and_not_the_play_time() {
        let mut w = World::default();
        w.tick(10.0);
        assert_eq!(w.now, 10.0);
        let timer = w.world_timer();
        w.switch_mode(GameMode::Cutscene, true);
        assert!(w.world_held());
        w.tick(10.5);
        w.tick(14.0);
        assert_eq!(w.now, 10.0, "the world's time stands");
        assert_eq!(w.world_timer(), timer, "and the day clock with it");
        assert_eq!(w.play_time(), 14.0, "the play time goes on");
        w.switch_mode(GameMode::Explore, true);
        assert!(!w.world_held(), "the leave lets go unconditionally");
        w.tick(15.0);
        assert_eq!(w.now, 11.0, "on from where it stood, less the 4 s held");
        assert_eq!(w.play_time(), 15.0);
    }

    /// `ResetPlayTime` (0x0069D2B0) clears the total played (+0x88, 0x0069D2B3) and samples the clock (+0x84, 0x0069D2D4):
    /// whatever was played before, the play time reads 0 straight after.
    #[test]
    fn reset_play_time_0x0069d2b0_reads_zero_whatever_was_played() {
        let mut w = World::default();
        w.tick(30.0);
        assert_eq!(w.play_time() as i32, 30);
        w.reset_play_time();
        assert_eq!(w.play_time() as i32, 0);
    }

    /// The sample is the clock truncated to whole seconds (`_ftol2_sse` at 0x0069D2CF), so the play time after counts the
    /// clock's whole seconds crossed, not the seconds elapsed: reset at 10.7, 10.9 is still 0, 11.1 is 1, 12.2 is 2.
    #[test]
    fn reset_play_time_0x0069d2b0_counts_whole_seconds_crossed_from_the_sample() {
        let mut w = World::default();
        w.tick(10.7);
        w.reset_play_time();
        w.tick(10.9);
        assert_eq!(w.play_time() as i32, 0);
        w.tick(11.1);
        assert_eq!(w.play_time() as i32, 1, "0.4 s elapsed, but a whole second crossed");
        w.tick(12.2);
        assert_eq!(w.play_time() as i32, 2);
    }

    /// The clock sampled is the frame's (`g_eclipseGame`+0xB4, slot +0x14 at 0x0069D2CD), not the world timer: held after
    /// the reset, the world's time stands but the play time goes on.
    #[test]
    fn reset_play_time_0x0069d2b0_counts_on_while_the_world_is_held() {
        let mut w = World::default();
        w.tick(10.7);
        w.reset_play_time();
        w.set_held(true);
        w.tick(13.1);
        assert_eq!(w.now, 10.7, "the world's time stands");
        assert_eq!(w.play_time() as i32, 3);
    }

    /// Reset while the world is held, and after it has been held a while: the sample is the frame clock's whole seconds
    /// (10.7 + 2.5 held = 13.2, so 13), not the world's stood time's, and the count goes on from there held or let go.
    #[test]
    fn reset_play_time_0x0069d2b0_samples_the_frame_clock_when_held() {
        let mut w = World::default();
        w.tick(10.7);
        w.set_held(true);
        w.tick(13.2);
        w.reset_play_time();
        assert_eq!(w.play_time() as i32, 0);
        w.tick(13.9);
        assert_eq!(w.play_time() as i32, 0, "13.9 is still in the sampled second 13");
        w.tick(14.1);
        assert_eq!(w.play_time() as i32, 1);
        w.set_held(false);
        w.tick(16.05);
        assert_eq!(
            w.play_time() as i32,
            3,
            "let go, the frame clock's 16 less the sample's 13"
        );
    }

    /// `ForScript_GetPlayTime` (0x0069D340) adds trunc(clock) less the last sample and keeps the new one (0x0069D35A..
    /// 0x0069D368): the additions telescope, so reads in between change nothing a later read answers. Read at every
    /// tick or only at the end, the answer at 12.6 after a reset at 10.7 is the same 2.
    #[test]
    fn get_play_time_0x0069d340_reads_in_between_change_nothing() {
        let mut often = World::default();
        let mut once = World::default();
        for w in [&mut often, &mut once] {
            w.tick(10.7);
            w.reset_play_time();
        }
        for t in [10.9, 11.05, 11.8, 12.3, 12.6] {
            often.tick(t);
            let _ = often.play_time() as i32;
            assert_eq!(
                often.play_time() as i32,
                often.play_time() as i32,
                "two reads at one clock agree"
            );
        }
        once.tick(12.6);
        assert_eq!(often.play_time() as i32, 2);
        assert_eq!(once.play_time() as i32, 2);
    }

    /// A paused game updates no creature, so a command queued in the pause is not begun: the save's own Wait is queued
    /// in the loading mode and begins when the game goes on.
    #[test]
    fn a_paused_game_updates_no_creature() {
        let mut w = World::default();
        assert!(!w.update_held(7));
        w.set_paused(true);
        assert!(w.update_held(7));
        w.set_paused(false);
        assert!(!w.update_held(7));
    }

    /// In a held world the delayed events (DelayEvent, SignalEvent without bProcessImmediate: AddEventDeltaTime) wait,
    /// even one due now, since only AIMaster::Update (0x0064AF00) delivers them; one delivered at once (DeliverNow,
    /// 0x0064AD80: GAMEMODE_CHANGE, an immediate SignalEvent) is. A delay queued in the cut is timed from the frozen
    /// time, so after the leave it falls due by its whole delay.
    #[test]
    fn a_cutscene_holds_the_delayed_events_and_delivers_the_immediate() {
        let mut w = World::default();
        w.tick(10.0);
        // Before the cut: one due at 11 s, one queued through AddEventDeltaTime for now.
        w.queue_to(7, event(1, 11.0));
        w.switch_mode(GameMode::Cutscene, true);
        w.queue_delayed(event(2, w.now));
        w.queue(event(3, w.now));
        let delay = w.now + 2.0;
        w.queue_delayed(event(4, delay));
        w.tick(20.0);
        assert_eq!(
            due(&mut w),
            [60, 3],
            "GAMEMODE_CHANGE and the immediate one, nothing delayed"
        );
        w.queue(event(5, w.now));
        assert_eq!(due(&mut w), [5], "an immediate one is delivered in the cut");
        // The leave: the frame after it the delayed events due by the world's time come in their order.
        w.switch_mode(GameMode::Explore, true);
        w.tick(20.5);
        assert_eq!(w.now, 10.5);
        let mut after = due(&mut w);
        after.sort_unstable();
        assert_eq!(
            after,
            [2, 60],
            "the one due at the frozen time, and the leave's GAMEMODE_CHANGE"
        );
        w.tick(21.0);
        assert_eq!(due(&mut w), [1], "the one due at 11 s");
        w.tick(21.9);
        assert!(
            due(&mut w).is_empty(),
            "the cut's 2 s delay counts from the frozen time"
        );
        w.tick(22.0);
        assert_eq!(due(&mut w), [4]);
    }

    /// A conversation (mode 4), where a line's cut plays, holds nothing (it never calls 0x005D5540): the clock goes
    /// on, delayed events come due and only its frozen participants are not updated.
    #[test]
    fn a_conversation_holds_nothing() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", OBJECT_INVALID, Vec3::ZERO);
        let other = w.add(ObjectType::Creature, "o", "o", OBJECT_INVALID, Vec3::ZERO);
        w.tick(10.0);
        w.switch_mode(GameMode::Dialog, true);
        w.frozen.insert(c);
        assert!(!w.world_held());
        w.queue_delayed(event(2, w.now + 1.0));
        w.tick(11.0);
        assert_eq!(w.now, 11.0);
        assert_eq!(due(&mut w), [60, 2]);
        assert!(w.update_held(c) && !w.update_held(other), "only the participants stand");
        // A cut (after the conversation: one asked in it waits for its end): every creature stands; after it, the frozen
        // set alone again.
        w.frozen.clear();
        w.switch_mode(GameMode::Explore, true);
        w.switch_mode(GameMode::Cutscene, true);
        assert!(w.update_held(c) && w.update_held(other));
        w.switch_mode(GameMode::Explore, true);
        assert!(!w.update_held(c) && !w.update_held(other));
    }

    /// `CommandPool::New` (0x007468C0): a command gets the counter, and the counter goes up by one (0x007468D6 to 0x007468E1).
    #[test]
    fn command_pool_new_0x007468c0_gives_the_counter_and_raises_it() {
        let mut w = World {
            next_command: 40,
            ..World::default()
        };
        assert_eq!([w.next_command_id(), w.next_command_id()], [40, 41]);
        assert_eq!(w.next_command, 42);
    }

    /// `CSCommandHandler::CSCommandHandler` (0x00746840) starts the counter at 1 (0x0074689C), so a world's first command is 1
    /// and its second 2 (`CommandPool::New` 0x007468C0).
    #[test]
    fn command_pool_new_0x007468c0_numbers_a_new_worlds_commands_from_1() {
        let mut w = World::default();
        assert_eq!([w.next_command_id(), w.next_command_id()], [1, 2]);
    }

    /// `CommandPool::New` (0x007468C0): the counter is a word, so giving 65535 leaves it at 0 (the 16-bit store at 0x007468DD).
    #[test]
    fn command_pool_new_0x007468c0_wraps_the_word_past_65535_to_0() {
        let mut w = World {
            next_command: u16::MAX,
            ..World::default()
        };
        assert_eq!(w.next_command_id(), u64::from(u16::MAX));
        assert_eq!(w.next_command, 0);
    }

    /// `CommandPool::New` (0x007468C0): a counter of 0 (`JBE` at 0x007468D4) is set to 1 and 1 is given (0x007468EA). The counter
    /// stays 1, so after a wrap 1 is given twice, and never 0.
    #[test]
    fn command_pool_new_0x007468c0_gives_1_twice_after_a_wrap() {
        let mut w = World {
            next_command: u16::MAX,
            ..World::default()
        };
        let given: Vec<u64> = (0..4).map(|_| w.next_command_id()).collect();
        assert_eq!(given, [u64::from(u16::MAX), 1, 1, 2]);
        assert!(!given.contains(&0));
    }

    /// Events due together: `AddEventLater` (0x0064A740) puts the new one before those of its time, `AddEventNow`
    /// (0x0064A630) after them (DAOLib dev/LOAD_EVENTS.md, #357).
    #[test]
    fn events_due_together_come_out_in_the_engines_order() {
        let mut w = World {
            now: 10.0,
            ..World::default()
        };
        // Later: newest first.
        w.queue_delayed(event(1, 12.0));
        w.queue_delayed(event(2, 12.0));
        w.queue_delayed(event(3, 11.0));
        w.now = 12.0;
        assert_eq!(due(&mut w), [3, 2, 1]);
        // Now: oldest first.
        w.queue_delayed(event(4, w.now));
        w.queue_delayed(event(5, w.now));
        assert_eq!(due(&mut w), [4, 5]);
        // Mixed: the Later ones newest first, then the Now ones oldest first, however they were queued.
        w.now = 20.0;
        w.queue_delayed(event(10, 20.0));
        w.queue_delayed(event(11, 22.0));
        w.queue_delayed(event(12, 22.0));
        w.queue_delayed(event(13, 20.0));
        w.now = 22.0;
        assert_eq!(due(&mut w), [10, 13, 12, 11]);
        w.now = 30.0;
        w.queue_delayed(event(20, 31.0));
        w.queue_delayed(event(21, 31.0));
        w.queue_delayed(event(22, 30.0));
        w.now = 31.0;
        assert_eq!(due(&mut w), [22, 21, 20]);
        // A Now event due at a later time (the world's clock got there) goes behind a Later one queued before.
        w.queue_delayed(event(30, 33.0));
        w.now = 33.0;
        w.queue_delayed(event(31, 33.0));
        w.queue_delayed(event(32, 34.0));
        w.queue_delayed(event(33, 33.0));
        assert_eq!(due(&mut w), [30, 31, 33]);
    }
}

/// `CCArea::AddToObjectLists` (0x00682450) for an object put in `area`: where it is another area than it was in, it joins the
/// new one's list at the end (`CCArea::AddToMobileObjectList` 0x00682420, called at 0x00682483: a push at the end (0x0068243f, the call of the vector's push_back) where the id is absent, the
/// find at 0x0068242e giving -1, tested at 0x00682436),
/// so [`Object::area_joined`] is the next join's number; into the area it is in, nothing changes. Its caller `CCArea::AddObject`
/// (0x0068BF90, CALL at 0x0068C00E) is where a creature is put in an area.
pub fn add_to_object_lists(world: &mut World, object: u32, area: u32) {
    let next = world.area_joins + 1;
    let Some(o) = world.objects.get_mut(&object) else {
        return;
    };
    if o.area != area {
        o.area = area;
        o.area_joined = next;
        world.area_joins = next;
    }
}

/// The events the host's effect pictures follow, as the exe makes and stops them at the moment (no walk of the held effects each
/// frame): each picture stopped, each object's activity changed and each held picture started. The host takes every list.
#[derive(Clone, Debug, Default)]
pub struct Pictures {
    /// Visual effects whose picture stops while the effect is taken off or kept (the holder and the effect's id): the remove
    /// handler of types 2 and 4 (`RemoveVisualEffect` 0x007A0150, which kills the handle at +0x74), the death's stop of the
    /// innate ones, the holder's `StopAllEffectVisuals` (0x007A0750), and an effect removed from its holder with its visual
    /// made (`EffectsManager::RemoveEffect` 0x007A08E0). The host stops each picture, its cessation played, unless the stop
    /// is immediate (the third field: the holder's keep byte, which `RemoveVisualEffect` hands to `CCObject::RemoveVfx`
    /// 0x00695360, slot 0x44, and `VfxManager::StopEffect` 0x0079E3E0 takes as a destroy at once, 0x0079E3FC).
    pub stops: Vec<(u32, i32, bool)>,
    /// Objects whose activity changed while the game runs (`CCObject::SetActive` 0x00698CD0): an object made inactive has its
    /// effects' pictures taken off at once (slot +0x8C, 0x0079EC20, no cessation), one made active has them made again
    /// (`ResumeEffects` 0x006978F0).
    pub activity: Vec<(u32, bool)>,
}

impl Pictures {
    /// The stop of an effect's picture (`RemoveVisualEffect` 0x007A0150), for the host: `immediate`, destroyed with no cessation.
    pub(crate) fn stop(&mut self, holder: u32, id: i32, immediate: bool) {
        self.stops.push((holder, id, immediate));
    }
}

/// An object's activity set while the game runs: the byte's write of `CCObject::SetActive` (0x00698CD0; `CMP` at 0x00698CFC,
/// `MOV` at 0x00698D02), and a change handed to the host's pictures ([`Pictures::activity`]). Whether it changed. The whole
/// function is [`World::set_active`].
pub fn set_object_active(world: &mut World, id: u32, active: bool) -> bool {
    let Some(o) = world.objects.get_mut(&id) else {
        return false;
    };
    let changed = o.active != active;
    o.active = active;
    if changed {
        world.pictures.activity.push((id, active));
    }
    changed
}

#[cfg(test)]
mod id_pool_tests {
    use super::*;

    /// Fixture: the saved last ids of the three pools, each in its own range (0x004D5CD0 keeps one only within it).
    const FIXTURE_CURSORS: [u32; 3] = [9_000, 0x4000_0100, 0x8000_0200];
    /// Fixture: a pool number past the three.
    const FIXTURE_NO_POOL: u32 = 3;

    /// `WorldDatabase::ReadFromSave` (0x004D5D00) puts each saved pool back into the pool its number picks, 0, 1 or 2
    /// (0x004D5D88, 0x004D5D91, 0x004D5DA0), so the ids made after a load go on from all three cursors.
    #[test]
    fn world_database_read_from_save_loads_all_three_pools() {
        let mut w = World::default();
        for (pool, cursor) in FIXTURE_CURSORS.into_iter().enumerate() {
            w.load_id_pool(pool as u32, cursor);
        }
        assert_eq!(w.id_cursors(), FIXTURE_CURSORS);
        w.load_id_pool(FIXTURE_NO_POOL, FIXTURE_CURSORS[0]);
        assert_eq!(w.id_cursors(), FIXTURE_CURSORS, "another pool number is ignored");
    }

    /// `WorldDatabase::WriteToSave` (0x004D5AD0) writes the world's three pools as pool 1, pool 0, pool 2, each with its own
    /// cursor, and `ReadFromSave` (0x004D5D00) puts that list back into another world's pools.
    #[test]
    fn world_database_write_to_save_0x004d5ad0_writes_the_worlds_pools_for_a_load() {
        let mut w = World::default();
        for (pool, cursor) in FIXTURE_CURSORS.into_iter().enumerate() {
            w.load_id_pool(pool as u32, cursor);
        }
        let written = w.world_database_write_to_save();
        assert_eq!(
            written,
            [
                (1, FIXTURE_CURSORS[1]),
                (0, FIXTURE_CURSORS[0]),
                (2, FIXTURE_CURSORS[2])
            ]
        );
        let mut back = World::default();
        for (pool, cursor) in written {
            back.load_id_pool(pool, cursor);
        }
        assert_eq!(back.id_cursors(), FIXTURE_CURSORS);
    }

    /// `WorldDatabase::AddObject` (0x004D6760) returns the id it gave (MOV EAX, EDI at 0x004D6694) and the object is stored
    /// under it, an asked -1 taking the next free id like none asked.
    #[test]
    fn world_database_add_object_0x004d6760_stores_the_object_under_the_id_returned() {
        let mut w = World::default();
        let asked = w.add_as(Some(700), ObjectType::Waypoint, "a", "a", 0, Vec3::ZERO);
        assert_eq!(asked, 700);
        assert_eq!(w.get(asked).map(|o| o.id), Some(700));
        let unasked = w.add_as(Some(OBJECT_INVALID), ObjectType::Waypoint, "b", "b", 0, Vec3::ZERO);
        assert_eq!(unasked, 701);
        assert_eq!(w.get(unasked).map(|o| o.tag.as_str()), Some("b"));
        assert!(w.get(OBJECT_INVALID).is_none());
    }

    /// TakeId refused at 0x004D6660, then TakeNextId (0x004D6669) and the map insert (0x004D668F) under EDI: an asked id the
    /// world already holds leaves its object alone, and the new one is stored under its pool's next id, which is returned.
    #[test]
    fn world_database_add_object_with_id_0x004d6610_a_held_id_stores_the_new_object_under_the_next() {
        let mut w = World::default();
        let first = w.add_as(Some(700), ObjectType::Waypoint, "a", "a", 0, Vec3::ZERO);
        let second = w.add_as(Some(700), ObjectType::Waypoint, "b", "b", 0, Vec3::ZERO);
        assert_eq!((first, second), (700, 701));
        assert_eq!(w.get(700).map(|o| o.tag.as_str()), Some("a"));
        assert_eq!(w.get(701).map(|o| (o.id, o.tag.as_str())), Some((701, "b")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::mode_effects::{
        FAIL_BAD_SAVE, FAIL_CHARACTER, FAIL_LOAD_AREA, FAIL_NO_IFO, FAIL_POPUP_BUTTON, FAIL_POPUP_EVENT, FAIL_VERSION,
    };

    /// A world in the loading mode, its load of `kind` begun: every kind with a routine begins the loading state but the
    /// area load steps' (6), whose case of `SetLoadKind` (0x006C63F0) is `BeginFade` alone (0x006C64C4), with no
    /// `GameModeLoadingState::Begin` (0x006C50B0).
    fn loading(kind: i32) -> World {
        let mut w = World::default();
        w.begin_loading(kind);
        assert_eq!(w.interface.game_mode, GameMode::Loading);
        assert_eq!(
            w.interface.loading.active,
            kind != crate::gui::mode_effects::LoadKind::AreaLoadSteps as i32
        );
        w
    }

    /// `CClientExoApp::GetObjectById` (0x005D5BE0): an id naming a `CCObject` gives that object, its slot +0x18 cast
    /// (0x005D5C11) answering itself.
    #[test]
    fn get_object_by_id_0x005d5be0_gives_a_ccobject() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        for kind in [
            ObjectType::Creature,
            ObjectType::Placeable,
            ObjectType::Item,
            ObjectType::Trigger,
            ObjectType::Waypoint,
            ObjectType::Store,
            ObjectType::Sound,
            ObjectType::Projectile,
            ObjectType::AreaOfEffect,
        ] {
            let id = w.add(kind, "o", "o", area, Vec3::ZERO);
            assert_eq!(w.object(id).map(|o| o.kind), Some(kind), "{kind:?}");
            assert!(w.object_mut(id).is_some(), "{kind:?}");
        }
    }

    /// `CClientExoApp::GetObjectById` (0x005D5BE0): the module, an area, the party, a world map and a pin are found by the
    /// array but are no `CCObject`; their slot +0x18 cast (0x005D5C11) answers null, so none.
    #[test]
    fn get_object_by_id_0x005d5be0_gives_none_for_what_is_no_ccobject() {
        let mut w = World::default();
        let module = w.module();
        let area = w.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
        let party = w.party();
        let map = w.add(ObjectType::Map, "m", "m", module, Vec3::ZERO);
        let pin = w.add(ObjectType::MapPatch, "p", "p", module, Vec3::ZERO);
        for id in [module, area, party, map, pin] {
            assert!(w.get(id).is_some(), "{id:#x}: in the array");
            assert!(w.object(id).is_none(), "{id:#x}");
            assert!(w.object_mut(id).is_none(), "{id:#x}");
        }
    }

    /// `CClientExoApp::GetObjectById` (0x005D5BE0, `JNZ` at 0x005D5C03, `JZ` at 0x005D5C0A): an id naming no object,
    /// OBJECT_INVALID or one never given, gives none.
    #[test]
    fn get_object_by_id_0x005d5be0_gives_none_for_an_id_naming_no_object() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        for id in [OBJECT_INVALID, c + 1000] {
            assert!(w.object(id).is_none(), "{id:#x}");
            assert!(w.object_mut(id).is_none(), "{id:#x}");
        }
    }

    /// A caller of `GetObjectById` (0x005D5BE0): GetArea (0x00655000) answers OBJECT_INVALID for a world map and a pin
    /// as for an area, though each is held in an area or the module; a placeable answers its own.
    #[test]
    fn get_area_0x00655000_answers_no_area_for_a_map_or_a_pin() {
        let mut w = World::default();
        let module = w.module();
        let area = w.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
        let map = w.add(ObjectType::Map, "m", "m", area, Vec3::ZERO);
        let pin = w.add(ObjectType::MapPatch, "p", "p", area, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "pl", "pl", area, Vec3::ZERO);
        assert_eq!(w.area_of(map), OBJECT_INVALID);
        assert_eq!(w.area_of(pin), OBJECT_INVALID);
        assert_eq!(w.area_of(p), area);
    }

    /// `GameModeLoading::FailLoad` (0x006C5A60), the jump table at 0x006C5AB5 on the kind read through slot +0x34: the
    /// kinds 2 and 8 give the string 0x609F6, the kinds 4, 5 and 7 give 0x609F8, the kinds 3 and 6 give none. The codes
    /// 0x11 and 0x12 keep the kind's string.
    #[test]
    fn fail_load_0x006c5a60_takes_the_string_of_the_load_kind() {
        for (kind, string) in [
            (2, 0x609F6),
            (8, 0x609F6),
            (4, 0x609F8),
            (5, 0x609F8),
            (7, 0x609F8),
            (3, 0),
            (6, 0),
        ] {
            for code in [FAIL_NO_IFO, FAIL_LOAD_AREA] {
                let mut w = loading(kind);
                assert_eq!(w.fail_load(code).string, string, "kind {kind} code {code:#x}");
            }
        }
        // A kind outside 2 to 8 (the `JA` at 0x006C5AAC): none.
        let mut w = World::default();
        assert_eq!(w.interface.loading_kind, 0);
        assert_eq!(w.fail_load(FAIL_LOAD_AREA).string, 0);
    }

    /// An event of `kind` due at once, with no script of its own.
    fn waiting(kind: i32) -> Queued {
        Queued {
            at: 0.0,
            event: crate::scripting::events::EventData::new(kind),
            script: None,
        }
    }

    /// `UnloadModule` (0x005D6A50): the module is deleted with its objects (the deleting destructor at 0x005D6A78, the id
    /// -1 at 0x005D6A80), so none of them is found after, and the next module's are.
    #[test]
    fn unload_module_0x005d6a50_lets_the_old_modules_objects_go() {
        let mut w = World::default();
        let area = w.module();
        for _ in 0..3 {
            w.add(ObjectType::Creature, "old_thing", "old", area, Vec3::ZERO);
        }
        assert_eq!(w.tagged("old_thing").len(), 3);
        let mut made = World::default();
        let new_thing = made.add(ObjectType::Placeable, "new_thing", "new", made.module(), Vec3::ZERO);
        w.unload_module(made);
        assert!(w.tagged("old_thing").is_empty());
        assert_eq!(w.by_tag("new_thing", 0), Some(new_thing));
        assert_eq!(w.get(new_thing).map(|o| o.kind), Some(ObjectType::Placeable));
    }

    /// `AIMaster::ClearEvents` (0x0064AC80, called at 0x005D6A8A) empties the event list: nothing the old module queued
    /// waits, or is delivered, after the unload.
    #[test]
    fn unload_module_0x005d6a50_clears_the_events_waiting() {
        let mut w = World::default();
        let to = w.module();
        w.queue_to(to, waiting(1001));
        w.queue_to(
            to,
            Queued {
                at: 30.0,
                ..waiting(1002)
            },
        );
        assert!(w.has_queued(1001) && w.has_queued(1002));
        w.unload_module(World::default());
        assert!(!w.has_queued(1001));
        assert!(!w.has_queued(1002));
        w.tick(60.0);
        assert!(
            w.next_due_to().is_none(),
            "none of the old module's events is delivered"
        );
    }

    /// The group hostility is destroyed (0x005D6AB4 to 0x005D6AC4): a pair a script set hostile in the old module is not
    /// hostile after.
    #[test]
    fn unload_module_0x005d6a50_forgets_the_groups_hostility() {
        let mut w = World::default();
        assert!(!w.hostile(5, 6));
        w.set_hostile(5, 6, true);
        assert!(w.hostile(5, 6));
        w.unload_module(World::default());
        assert!(!w.hostile(5, 6));
        assert!(!w.hostile(6, 5));
    }

    /// `DragonAgeGUISystem::Unload` (0x0060EBD0, the GUI system's slot 0x28 at 0x005D6A6E) turns every GUI highlight off
    /// (`SetAllGuiHighlights(false)` 0x0060EAE0).
    #[test]
    fn unload_module_0x005d6a50_turns_the_gui_highlights_off() {
        let mut w = World::default();
        w.interface.gui_highlights[0] = Some(1);
        w.interface.gui_highlights[crate::gui::GUI_HIGHLIGHTS - 1] = Some(7);
        w.unload_module(World::default());
        assert_eq!(w.interface.gui_highlights, [None; crate::gui::GUI_HIGHLIGHTS]);
    }

    /// No instruction of the unload touches the scripts' random streams: the next module draws what the old one would
    /// have drawn next, not the streams it was made with.
    #[test]
    fn unload_module_0x005d6a50_leaves_the_random_streams_where_they_stood() {
        let mut w = World::default();
        w.random.seed([11, 22, 33, 44]);
        w.random_below(100);
        let mut stood = w.random;
        let mut made = World::default();
        made.random.seed([5, 6, 7, 8]);
        assert_ne!(made.random, stood);
        w.unload_module(made);
        assert_eq!(w.random, stood);
        let next: Vec<i32> = (0..4).map(|_| stood.below(1000)).collect();
        let drawn: Vec<i32> = (0..4).map(|_| w.random_below(1000)).collect();
        assert_eq!(drawn, next);
    }

    /// The achievements are the online features' records, which the unload does not touch: those unlocked by id and by
    /// name and each count go on, and are the old ones alone (the next module's world brings none of its own).
    #[test]
    fn unload_module_0x005d6a50_keeps_the_achievements() {
        let mut w = World::default();
        w.interface.unlock_achievement(3, "first".to_owned());
        w.interface.achievement_counts.insert(9, 4);
        let mut made = World::default();
        made.interface.unlock_achievement(8, "made".to_owned());
        made.interface.achievement_counts.insert(2, 1);
        w.unload_module(made);
        let (names, ids, counts) = w.interface.achievements_sorted();
        assert_eq!(names, ["first"]);
        assert_eq!(ids, [3]);
        assert_eq!(counts, [(9, 4)]);
    }

    /// What the next module's world was made with stands as made: its events, its groups' hostility, its highlights and
    /// its clock are not the old module's.
    #[test]
    fn unload_module_0x005d6a50_keeps_the_next_module_as_made() {
        let mut w = World::default();
        w.tick(500.0);
        w.set_hostile(5, 6, true);
        let mut made = World::default();
        made.tick(12.0);
        made.set_hostile(7, 8, true);
        made.interface.gui_highlights[2] = Some(3);
        let to = made.module();
        made.queue_to(to, waiting(1003));
        w.unload_module(made);
        assert_eq!(w.now, 12.0);
        assert!(w.hostile(7, 8));
        assert!(!w.hostile(5, 6));
        assert_eq!(w.interface.gui_highlights[2], Some(3));
        assert!(w.has_queued(1003));
        assert_eq!(w.next_due_to().map(|(_, q)| q.event.kind), Some(1003));
    }

    /// `UpdateAreaTransition` (0x006C7380), `JNZ` at 0x006C738C: a load whose state has an error already is left alone: the
    /// `ReadArrivalPoint` is not called, the load not failed, the kind kept.
    #[test]
    fn update_area_transition_0x006c7380_does_nothing_once_the_load_has_failed() {
        let mut w = loading(crate::gui::mode_effects::LoadKind::AreaTransition as i32);
        w.interface.loading_error = FAIL_NO_IFO;
        let mut read = false;
        let failed = w.update_area_transition("a", |_| {
            read = true;
            false
        });
        assert!(failed.is_none());
        assert!(!read, "ReadArrivalPoint is not called");
        assert_eq!(
            w.interface.loading_kind,
            crate::gui::mode_effects::LoadKind::AreaTransition as i32
        );
        assert_eq!(w.interface.loading_error, FAIL_NO_IFO);
        assert!(w.interface.loading.active);
        assert_eq!(w.interface.game_mode, GameMode::Loading);
        // An empty area changes nothing either: the error is tested first.
        assert!(w.update_area_transition("", |_| true).is_none());
        assert_eq!(w.interface.loading_error, FAIL_NO_IFO);
        assert_eq!(
            w.interface.loading_kind,
            crate::gui::mode_effects::LoadKind::AreaTransition as i32
        );
    }

    /// `UpdateAreaTransition` (0x006C7380), `JZ` at 0x006C7395: a request naming no area fails the load with 0x12
    /// (`FailLoad` at 0x006C73B8), the kind 7's box (0x609F8), and `ReadArrivalPoint` is not called.
    #[test]
    fn update_area_transition_0x006c7380_fails_a_request_naming_no_area() {
        let mut w = loading(crate::gui::mode_effects::LoadKind::AreaTransition as i32);
        let mut read = false;
        let failure = w
            .update_area_transition("", |_| {
                read = true;
                true
            })
            .expect("the load fails");
        assert!(!read, "ReadArrivalPoint is not called");
        assert_eq!(failure.reason, Some("LOAD AREA FAILED"));
        assert_eq!(failure.string, 0x609F8);
        assert_eq!(w.interface.loading_error, FAIL_LOAD_AREA);
        assert_eq!(w.interface.loading_kind, 0);
        assert!(w.interface.loading.is_finished());
        assert!(w.interface.pregame_popup.is_some());
    }

    /// `UpdateAreaTransition` (0x006C7380), `JNZ` at 0x006C73A7: where `ReadArrivalPoint` answers true the kind it set
    /// stands and the load goes on.
    #[test]
    fn update_area_transition_0x006c7380_keeps_the_kind_the_arrival_set() {
        for kind in [
            crate::gui::mode_effects::LoadKind::AreaListSwap,
            crate::gui::mode_effects::LoadKind::LightLoading,
        ] {
            let mut w = loading(crate::gui::mode_effects::LoadKind::AreaTransition as i32);
            let failed = w.update_area_transition("a", |w| {
                w.set_load_kind(kind as i32);
                true
            });
            assert!(failed.is_none());
            assert_eq!(w.interface.loading_kind, kind as i32, "{kind:?}");
            assert!(w.interface.loading.active, "{kind:?}");
            assert_eq!(w.interface.loading_error, 0);
        }
    }

    /// `UpdateAreaTransition` (0x006C7380), 0x006C73A9 to 0x006C73B2: where `ReadArrivalPoint` answers false the kind
    /// becomes 1 through `SetLoadKind`, which ends the load; no error is set.
    #[test]
    fn update_area_transition_0x006c7380_ends_the_load_where_no_arrival_is_found() {
        use crate::gui::mode_effects::LOAD_KIND_NO_ARRIVAL;
        let mut w = loading(crate::gui::mode_effects::LoadKind::AreaTransition as i32);
        let mut read = false;
        let failed = w.update_area_transition("a", |_| {
            read = true;
            false
        });
        assert!(failed.is_none());
        assert!(read);
        assert_eq!(LOAD_KIND_NO_ARRIVAL, 1);
        assert_eq!(w.interface.loading_kind, LOAD_KIND_NO_ARRIVAL);
        assert!(w.interface.loading.is_finished());
        assert_eq!(w.interface.loading_error, 0);
        assert!(w.interface.pregame_popup.is_none(), "not a failure");
    }

    /// `UpdateAreaListSwap` (0x006C8800) step 1: once the party has left, the game is paused (`SetPaused(1, 0)` at
    /// 0x006C8B15), whatever it was.
    #[test]
    fn update_area_list_swap_0x006c8800_step_1_pauses_the_game() {
        let mut w = loading(crate::gui::mode_effects::LoadKind::AreaListSwap as i32);
        assert!(!w.paused());
        w.update_area_list_swap_begin();
        assert!(w.paused());
        // Already paused: stays so.
        w.update_area_list_swap_begin();
        assert!(w.paused());
    }

    /// `UpdateAreaListSwap` (0x006C8800) step 0xE: the game unpaused (`SetPaused(0, 0)` at 0x006C8E30), a game the player had
    /// paused before the swap too, since step 1 paused it anyway.
    #[test]
    fn update_area_list_swap_0x006c8800_step_0xe_unpauses_the_game() {
        for paused_before in [false, true] {
            let mut w = loading(crate::gui::mode_effects::LoadKind::AreaListSwap as i32);
            w.set_paused(paused_before);
            w.update_area_list_swap_begin();
            assert!(!w.update_area_list_swap_end(), "paused before: {paused_before}");
            assert!(!w.paused(), "paused before: {paused_before}");
        }
    }

    /// `UpdateAreaListSwap` (0x006C8800) step 0xE's unpause passes byPlayer 0, so a training mode refuses it
    /// (`CClientExoApp::SetPaused` 0x005D6780..0x005D67AF): the game stays as step 1 paused it, and the answer says so.
    #[test]
    fn update_area_list_swap_0x006c8800_a_training_mode_keeps_the_game_paused() {
        let mut w = loading(crate::gui::mode_effects::LoadKind::AreaListSwap as i32);
        w.interface.training_mode = 1;
        w.update_area_list_swap_begin();
        assert!(w.update_area_list_swap_end());
        assert!(w.paused());
    }

    /// `UpdateAreaListSwap` (0x006C8800) step 0xD goes from `PlaceParty` straight on to 0xE (0x006C8E18..0x006C8E21): unlike the
    /// light loading (0x006C8650) it sets no LOD gate (+0x14B), so the loading mode updates no LOD until the area's load steps.
    #[test]
    fn update_area_list_swap_0x006c8800_sets_no_lod_gate_after_the_party_is_placed() {
        let mut w = loading(crate::gui::mode_effects::LoadKind::AreaListSwap as i32);
        w.update_area_list_swap_begin();
        w.update_area_list_swap_end();
        assert!(!w.interface.loading_lod);
        assert!(!w.should_update_lod(false));
    }

    /// `UpdateAreaListSwap` (0x006C8800) step 0xE ends by setting the kind 6 through slot +0x38 (`SetLoadKind` at 0x006C8E57): the
    /// swap's pause and unpause leave the kind 4 as it is, and the area's load steps make it 6, whose case begins the fade.
    #[test]
    fn update_area_list_swap_0x006c8800_the_kind_becomes_the_area_load_steps() {
        let mut w = loading(crate::gui::mode_effects::LoadKind::AreaListSwap as i32);
        w.update_area_list_swap_begin();
        w.update_area_list_swap_end();
        assert_eq!(
            w.interface.loading_kind,
            crate::gui::mode_effects::LoadKind::AreaListSwap as i32
        );
        assert!(w.begin_area_load_steps(), "kind 6, BeginFade");
        assert_eq!(
            w.interface.loading_kind,
            crate::gui::mode_effects::LoadKind::AreaLoadSteps as i32
        );
        assert!(!w.paused(), "the kind's case leaves the unpause");
    }

    /// `FailLoad` (0x006C5A60), the switch at 0x006C5AEC: the code 0x21 gives the string 0x5B697 (0x006C5B01), the codes
    /// 0x22 and 0x23 give 0x609F7 (0x006C5B19), whatever the kind gave; a code with no case keeps the kind's.
    #[test]
    fn fail_load_0x006c5a60_code_overrides_the_kinds_string() {
        for kind in [2, 3, 7] {
            let mut w = loading(kind);
            assert_eq!(
                w.fail_load(FAIL_BAD_SAVE).string,
                crate::gui::load_slot::LOAD_FAILED_TEXT as u32
            );
            assert_eq!(crate::gui::load_slot::LOAD_FAILED_TEXT, 0x5B697);
            for code in [FAIL_VERSION, FAIL_CHARACTER] {
                let mut w = loading(kind);
                assert_eq!(w.fail_load(code).string, 0x609F7, "kind {kind} code {code:#x}");
            }
        }
        let mut w = loading(7);
        assert_eq!(
            w.fail_load(0x13).string,
            0x609F8,
            "0x13 has no case: the kind's string stands"
        );
        let mut w = loading(2);
        assert_eq!(
            w.fail_load(0x24).string,
            0x609F6,
            "past the table (the `JA` at 0x006C5AE3)"
        );
    }

    /// `FailLoad` (0x006C5A60): the code is stored as the loading state's error (`MOV [EBP], EBX` at 0x006C5B3D), a code
    /// with no case too.
    #[test]
    fn fail_load_0x006c5a60_stores_the_code_as_the_states_error() {
        for code in [FAIL_NO_IFO, FAIL_BAD_SAVE, FAIL_CHARACTER, 0x13, 99] {
            let mut w = loading(2);
            assert_eq!(w.interface.loading_error, 0);
            w.fail_load(code);
            assert_eq!(w.interface.loading_error, code);
        }
    }

    /// `FailLoad` (0x006C5A60) sets the kind 0 through slot +0x38 (0x006C5B49): `SetLoadKind` (0x006C63F0) stores it
    /// (0x006C63F8) and its case for 0 clears the state's active byte (0x006C64EB), so `IsFinished` (0x006C51E0) answers
    /// true.
    #[test]
    fn fail_load_0x006c5a60_clears_the_kind_and_finishes_the_load() {
        let mut w = loading(7);
        assert!(!w.interface.loading.is_finished());
        w.fail_load(FAIL_LOAD_AREA);
        assert_eq!(w.interface.loading_kind, 0);
        assert!(w.interface.loading.is_finished());
    }

    /// `FailLoad` (0x006C5A60): `SetGameMode(8, 0, data)` (0x006C5BD5) files GM_PREGAME on the controller's stack, unforced;
    /// nothing switches inside the call.
    #[test]
    fn fail_load_0x006c5a60_files_pregame_unforced_and_switches_nothing() {
        let mut w = loading(2);
        w.fail_load(FAIL_BAD_SAVE);
        assert_eq!(w.interface.game_mode, GameMode::Loading, "filed, not switched");
        assert_eq!(w.interface.mode_requests.len(), 1);
        assert_eq!(w.interface.mode_requests[0].mode, GameMode::Pregame);
        assert!(!w.interface.mode_requests[0].force);
        assert!(w.interface.popups.is_empty(), "the box is the pregame mode's to show");
    }

    /// `FailLoad` (0x006C5A60): the pregame data's scene is -1 (`MOV [EAX + 4], EDI` at 0x006C5BC0, EDI -1), so the
    /// pregame mode pushes none.
    #[test]
    fn fail_load_0x006c5a60_gives_the_pregame_data_no_scene() {
        let mut w = loading(2);
        w.interface.pregame_scene = 62;
        w.fail_load(FAIL_VERSION);
        assert_eq!(w.interface.pregame_scene, -1);
    }

    /// `FailLoad` (0x006C5A60), 0x006C5B51 to 0x006C5BA4: with a string the data carries a box whose text is the string,
    /// with no input field (+0x138 cleared at 0x006C5B8D), one button labelled 0x4F76B (0x006C5B85) that sends
    /// "GUI.DialogBoxClosed" (0x006C5B99). With no string (the `JZ` at 0x006C5B4F) the data's box is null.
    #[test]
    fn fail_load_0x006c5a60_builds_the_box_only_for_a_string() {
        let mut w = loading(2);
        w.fail_load(FAIL_CHARACTER);
        let popup = w.interface.pregame_popup.as_ref().expect("a string: a box");
        assert_eq!(popup.message, 0x609F7);
        assert!(!popup.input);
        assert_eq!(popup.argument, None);
        let button = popup.notice.as_ref().expect("its one button");
        assert_eq!((button.label, FAIL_POPUP_BUTTON), (0x4F76B, 0x4F76B));
        assert_eq!(
            (button.callback.as_str(), FAIL_POPUP_EVENT),
            ("GUI.DialogBoxClosed", "GUI.DialogBoxClosed")
        );

        // A save's kind (3) with a code that names no string: no box.
        let mut w = loading(3);
        w.fail_load(FAIL_LOAD_AREA);
        assert_eq!(w.interface.pregame_popup, None);
    }

    /// The controller's update after a `FailLoad` (0x006C5A60): the loading mode is finished (`IsFinished` 0x006C51E0), so
    /// `TakeRequest` (0x00640C60) takes the pregame request, and `GameModePregame::Enter` (0x0064CB50) shows the data's box
    /// (`ShowPopup` at 0x0064CCC4), once; a failure with no string shows none.
    #[test]
    fn fail_load_0x006c5a60_pregame_is_taken_at_the_next_update_and_shows_the_box() {
        let mut w = loading(2);
        w.fail_load(FAIL_BAD_SAVE);
        w.tick(w.now);
        assert_eq!(w.interface.game_mode, GameMode::Pregame);
        assert_eq!(w.interface.previous_game_mode, GameMode::Loading);
        let [popup] = w.interface.popups.as_slice() else {
            panic!("one box shown");
        };
        assert_eq!(popup.message, crate::gui::load_slot::LOAD_FAILED_TEXT);
        assert_eq!(w.interface.pregame_popup, None, "handed to the GUI system");
        w.tick(w.now);
        assert_eq!(w.interface.popups.len(), 1, "shown once");

        let mut w = loading(3);
        w.fail_load(FAIL_NO_IFO);
        w.tick(w.now);
        assert_eq!(w.interface.game_mode, GameMode::Pregame);
        assert!(w.interface.popups.is_empty());
    }

    /// `ReturnToStartMenu` (0x005DD310): the game unpaused first (`SetPaused(0, 0)` at 0x005DD34A).
    #[test]
    fn return_to_start_menu_0x005dd310_unpauses_the_game() {
        for credits in [false, true] {
            let mut w = World::default();
            assert!(w.set_paused(true));
            w.return_to_start_menu(credits);
            assert!(!w.paused());
        }
    }

    /// `ReturnToStartMenu` (0x005DD310): GM_PREGAME is filed unforced (`SetGameMode(8, 0, data)` at 0x005DD51F), the mode
    /// unchanged until the controller's update takes it.
    #[test]
    fn return_to_start_menu_0x005dd310_files_pregame_unforced() {
        let mut w = World::default();
        w.switch_mode(GameMode::Explore, true);
        w.return_to_start_menu(true);
        assert_eq!(w.interface.game_mode, GameMode::Explore);
        let request = w.interface.mode_requests.back().expect("a request filed");
        assert_eq!(request.mode, GameMode::Pregame);
        assert!(!request.force);
        w.tick(w.now);
        assert_eq!(w.interface.game_mode, GameMode::Pregame);
    }

    /// `ReturnToStartMenu` (0x005DD310): the pregame data's scene is the credits' with bShowCredits and none without
    /// (0x005DD4F6..0x005DD4FD).
    #[test]
    fn return_to_start_menu_0x005dd310_gives_the_data_the_credits_scene_or_none() {
        use crate::gui::{scenes, screens::NO_PREGAME_SCENE, tree::Screen};
        let mut w = World::default();
        w.return_to_start_menu(true);
        assert_eq!(w.interface.pregame_scene, scenes::def(Screen::Credits).id);
        w.return_to_start_menu(false);
        assert_eq!(w.interface.pregame_scene, NO_PREGAME_SCENE);
    }

    /// `ReturnToStartMenu` (0x005DD310): with bShowCredits and a module, the module's name is what its credits are looked
    /// for under (`ForScript_GetName` at 0x005DD452); without credits (`JZ` at 0x005DD3FD) or without a module (`JZ` at
    /// 0x005DD449) none.
    #[test]
    fn return_to_start_menu_0x005dd310_keeps_the_modules_name_for_credits_alone() {
        let mut w = World {
            module_name: "My Campaign".into(),
            ..World::default()
        };
        w.return_to_start_menu(true);
        assert_eq!(w.interface.pregame_credits_module.as_deref(), Some("My Campaign"));
        w.return_to_start_menu(false);
        assert_eq!(w.interface.pregame_credits_module, None);
        w.module = OBJECT_INVALID;
        w.return_to_start_menu(true);
        assert_eq!(w.interface.pregame_credits_module, None);
    }

    /// `GameModePregame::Enter` (0x0064CB50) runs `GameMode::Enter` (0x00694AE0, the CALL at 0x0064CBA6): the start menu's
    /// mode, taken by the controller's update after ShowStartMenu's request, asks the band pass and seeds the idle cursor.
    #[test]
    fn game_mode_pregame_enter_0x0064cb50_runs_the_base_enter() {
        let mut w = World::default();
        w.return_to_start_menu(false);
        w.band_pass_due = false;
        let entries = w.interface.mode_entries;
        w.tick(w.now);
        assert_eq!(w.interface.game_mode, GameMode::Pregame);
        assert!(w.band_pass_due, "the base enter asks the band pass");
        assert_eq!(w.interface.mode_entries, entries.wrapping_add(1));
    }

    /// `FailLoad` (0x006C5A60) reads the kind (0x006C5AA1) before it clears it (0x006C5B49): the box has the kind's string
    /// although the kind is 0 when the call returns.
    #[test]
    fn fail_load_0x006c5a60_reads_the_kind_before_clearing_it() {
        let mut w = loading(4);
        let failure = w.fail_load(FAIL_LOAD_AREA);
        assert_eq!(w.interface.loading_kind, 0);
        assert_eq!(failure.string, 0x609F8);
        assert_eq!(w.interface.pregame_popup.as_ref().map(|p| p.message), Some(0x609F8));
    }

    /// `GameModeLoadingState::Begin` (0x006C50B0) after a `FailLoad` (0x006C5A60): the state's active byte is clear, so the
    /// begin clears its fields, the error code (+0) `FailLoad` stored among them.
    #[test]
    fn fail_load_0x006c5a60_error_is_cleared_by_the_next_loads_begin() {
        let mut w = loading(2);
        w.fail_load(FAIL_CHARACTER);
        assert_eq!(w.interface.loading_error, FAIL_CHARACTER);
        w.begin_loading(2);
        assert_eq!(w.interface.loading_error, 0);
        assert!(w.interface.loading.active);
        assert_eq!(w.interface.loading_kind, 2);
    }

    /// `SetLoadKind` (0x006C63F0) as `FailLoad` (0x006C5A60) relies on it: only the kinds 0 and 1 take the case at
    /// 0x006C64E5 that clears the active byte; a kind above 8 takes none (the `JA` at 0x006C6405) and 6 only begins the
    /// fade (0x006C64C4), each leaving a load under way.
    #[test]
    fn set_load_kind_0x006c63f0_only_the_kinds_0_and_1_end_the_load() {
        for (kind, ends) in [(0, true), (1, true), (6, false), (9, false), (100, false)] {
            let mut w = loading(2);
            w.interface.loading_error = FAIL_CHARACTER;
            w.set_load_kind(kind);
            assert_eq!(w.interface.loading_kind, kind);
            assert_eq!(w.interface.loading.is_finished(), ends, "kind {kind}");
            // The case writes the active byte alone: the state's error code (+0) stays.
            assert_eq!(w.interface.loading_error, FAIL_CHARACTER, "kind {kind}");
        }
    }

    /// The kinds whose case begins the loading state (`GameModeLoadingState::Begin` 0x006C50B0, the CALLs at 0x006C6418,
    /// 0x006C643F, 0x006C6466, 0x006C6498 and 0x006C64DA): 2, 3, 4, 5, 7 and 8.
    const BEGINNING_KINDS: [crate::gui::mode_effects::LoadKind; 6] = [
        crate::gui::mode_effects::LoadKind::GameLoad,
        crate::gui::mode_effects::LoadKind::Save,
        crate::gui::mode_effects::LoadKind::AreaListSwap,
        crate::gui::mode_effects::LoadKind::LightLoading,
        crate::gui::mode_effects::LoadKind::AreaTransition,
        crate::gui::mode_effects::LoadKind::NewGame,
    ];

    /// `SetLoadKind` (0x006C63F0) stores the kind (0x006C63F8) before its switch, whatever case takes it or none.
    #[test]
    fn set_load_kind_0x006c63f0_stores_every_kind() {
        for kind in 0..=12 {
            let mut w = World::default();
            w.set_load_kind(kind);
            assert_eq!(w.interface.loading_kind, kind);
        }
    }

    /// `SetLoadKind` (0x006C63F0) alone answers the fade for the kind 6 (`BeginFade`, the CALL at 0x006C64C4): no other
    /// kind's case calls it, and a kind above 8 takes none.
    #[test]
    fn set_load_kind_0x006c63f0_runs_the_fade_for_the_kind_6_alone() {
        for kind in 0..=12 {
            let mut w = World::default();
            assert_eq!(
                w.set_load_kind(kind),
                kind == crate::gui::mode_effects::LoadKind::AreaLoadSteps as i32,
                "kind {kind}"
            );
        }
    }

    /// `SetLoadKind` (0x006C63F0): the kinds 2, 3, 4, 5, 7 and 8 begin the loading state themselves (0x006C50B0): from a
    /// finished load, its active byte set (0x006C50EC) and its error code cleared (0x006C50C3).
    #[test]
    fn set_load_kind_0x006c63f0_begins_the_state_for_the_kinds_2_to_5_7_and_8() {
        for kind in BEGINNING_KINDS {
            let mut w = World::default();
            w.interface.loading_error = FAIL_CHARACTER;
            assert!(w.interface.loading.is_finished());
            w.set_load_kind(kind as i32);
            assert!(!w.interface.loading.is_finished(), "{kind:?}");
            assert_eq!(w.interface.loading_error, 0, "{kind:?}");
        }
    }

    /// `SetLoadKind` (0x006C63F0) during a load: `Begin` (0x006C50B0) returns at once where the active byte is set
    /// (0x006C50B9), so the state's error code is kept.
    #[test]
    fn set_load_kind_0x006c63f0_a_begin_during_a_load_keeps_its_fields() {
        for kind in BEGINNING_KINDS {
            let mut w = loading(2);
            w.interface.loading_error = FAIL_CHARACTER;
            w.set_load_kind(kind as i32);
            assert!(w.interface.loading.active, "{kind:?}");
            assert_eq!(w.interface.loading_error, FAIL_CHARACTER, "{kind:?}");
        }
    }

    /// `SetLoadKind` (0x006C63F0): the kind 6's case is `BeginFade` (0x006C64C4) alone: no begin, so a finished load stays
    /// finished, and no `UseWorldMapAsScreen`, so the screen choice the kind before made stays.
    #[test]
    fn set_load_kind_0x006c63f0_the_kind_6_only_begins_the_fade() {
        let area_load_steps = crate::gui::mode_effects::LoadKind::AreaLoadSteps as i32;
        let mut w = World::default();
        w.interface.loading_error = FAIL_CHARACTER;
        assert!(w.set_load_kind(area_load_steps));
        assert!(w.interface.loading.is_finished());
        assert_eq!(w.interface.loading_error, FAIL_CHARACTER);
        for (before, asked) in [
            (crate::gui::mode_effects::LoadKind::LightLoading, true),
            (crate::gui::mode_effects::LoadKind::GameLoad, false),
        ] {
            let mut w = World::default();
            w.set_load_kind(before as i32);
            assert!(w.set_load_kind(area_load_steps));
            assert_eq!(w.interface.loading_world_map_asked, asked, "{before:?}");
        }
    }

    /// `SetLoadKind` (0x006C63F0) asks `UseWorldMapAsScreen` (0x006C6060) for the kinds 4, 5 and 7 (0x006C647A,
    /// 0x006C64AC, 0x006C64CF); the kinds 2, 3 and 8 set a screen of their own instead.
    #[test]
    fn set_load_kind_0x006c63f0_asks_the_world_map_for_the_kinds_4_5_and_7() {
        for kind in BEGINNING_KINDS {
            let mut w = World::default();
            w.interface.loading_world_map_asked = !matches!(
                kind,
                crate::gui::mode_effects::LoadKind::AreaListSwap
                    | crate::gui::mode_effects::LoadKind::LightLoading
                    | crate::gui::mode_effects::LoadKind::AreaTransition
            );
            w.set_load_kind(kind as i32);
            let asked = matches!(
                kind,
                crate::gui::mode_effects::LoadKind::AreaListSwap
                    | crate::gui::mode_effects::LoadKind::LightLoading
                    | crate::gui::mode_effects::LoadKind::AreaTransition
            );
            assert_eq!(w.interface.loading_world_map_asked, asked, "{kind:?}");
        }
    }

    /// `SetLoadKind` (0x006C63F0): a kind above 8 takes no case (the `JA` at 0x006C6405): no begin, no fade, and the
    /// screen choice is left.
    #[test]
    fn set_load_kind_0x006c63f0_a_kind_above_8_changes_nothing_but_the_kind() {
        for (kind, asked) in [(9, true), (100, false)] {
            let mut w = World::default();
            w.interface.loading_world_map_asked = asked;
            assert!(!w.set_load_kind(kind));
            assert!(w.interface.loading.is_finished(), "kind {kind}");
            assert_eq!(w.interface.loading_world_map_asked, asked, "kind {kind}");
        }
    }

    /// `GameModeController::TakeRequest` (0x00640C60) under a load that has not failed: `IsFinished` (0x006C51E0) answers
    /// false, so a request filed during the load waits through the controller's updates; `FailLoad` (0x006C5A60) is what
    /// lets its own request, and one filed before it, be taken, first in first out.
    #[test]
    fn fail_load_0x006c5a60_requests_wait_until_the_load_fails() {
        let mut w = loading(2);
        w.interface.set_game_mode(GameMode::Movie, false);
        w.tick(w.now);
        assert_eq!(
            w.interface.game_mode,
            GameMode::Loading,
            "the load under way takes none"
        );
        w.fail_load(FAIL_NO_IFO);
        w.tick(w.now);
        assert_eq!(w.interface.game_mode, GameMode::Movie, "the older request first");
    }

    /// `ScriptBackend::ForScript_SetLocalInt` (0x00703DB0) with the flag set: the value is stored at +0xC (0x00703DCE) and
    /// the changed byte (+0x10) is set (0x00703DD3), so `WriteToSave` writes the variable. An existing value is overwritten.
    #[test]
    fn for_script_set_local_int_0x00703db0_flag_set_stores_and_marks_changed() {
        let mut l = Locals::default();
        l.ints.declare("N".to_owned(), 1);
        l.ints.set_local("N".to_owned(), 5, true);
        assert_eq!(l.ints.get("N"), Some(&5));
        assert!(l.ints.is_changed("N"));
        assert_eq!(l.write_to_save(), [("N".to_owned(), SavedVar::Int(5))]);
    }

    /// `ScriptBackend::ForScript_SetLocalInt` (0x00703DB0) with the flag clear: the value is stored (0x00703DCE), but the
    /// changed byte is left as it was (`JZ` at 0x00703DD1). An unmarked variable stays out of the save, and one already
    /// marked stays marked.
    #[test]
    fn for_script_set_local_int_0x00703db0_flag_clear_leaves_the_changed_byte() {
        let mut l = Locals::default();
        l.ints.set_local("FRESH".to_owned(), 2, false);
        assert_eq!(l.ints.get("FRESH"), Some(&2));
        assert!(!l.ints.is_changed("FRESH"));
        assert!(l.write_to_save().is_empty());
        l.ints.set_local("MARKED".to_owned(), 3, true);
        l.ints.set_local("MARKED".to_owned(), 4, false);
        assert_eq!(l.ints.get("MARKED"), Some(&4));
        assert!(l.ints.is_changed("MARKED"), "a set byte is not cleared");
        assert_eq!(l.write_to_save(), [("MARKED".to_owned(), SavedVar::Int(4))]);
    }

    fn unix_now() -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
    }

    fn area_lists(w: &mut World, tags: &[&str]) {
        w.set_area_lists(tags.iter().map(|t| (t.to_string(), "l".to_string())));
    }

    /// `CCModule::ForScript_DoAreaTransition` (0x00600A40): a tag in the module's own area map (the find at 0x00600A89,
    /// the compare at 0x00600AA3) is an area the module has, no area list holding it.
    #[test]
    fn for_script_do_area_transition_0x00600a40_an_area_of_the_module_is_had() {
        let mut w = World::default();
        let module = w.module();
        w.add(ObjectType::Area, "made", "made", module, Vec3::ZERO);
        assert!(w.module_has_area("made"));
    }

    /// `CCModule::ForScript_DoAreaTransition` (0x00600A40): a tag the module's map lacks but an area list (+0x300, the
    /// find at 0x00600B2D, the flag at 0x00600B4D) holds is had too.
    #[test]
    fn for_script_do_area_transition_0x00600a40_an_area_of_a_list_is_had() {
        let mut w = World::default();
        area_lists(&mut w, &["one", "listed"]);
        assert!(w.module_has_area("listed"));
        assert!(w.module_has_area("one"));
    }

    /// `CCModule::ForScript_DoAreaTransition` (0x00600A40): a tag neither the module nor any list holds answers false
    /// (`XOR AL, AL` at 0x00600B66).
    #[test]
    fn for_script_do_area_transition_0x00600a40_an_area_nobody_holds_is_not_had() {
        let mut w = World::default();
        assert!(!w.module_has_area("nowhere"));
        let module = w.module();
        w.add(ObjectType::Area, "made", "made", module, Vec3::ZERO);
        area_lists(&mut w, &["listed"]);
        assert!(!w.module_has_area("nowhere"));
    }

    /// `CCModule::ForScript_DoAreaTransition` (0x00600A40): the tag is looked up as given, with no test before
    /// (0x00600A69..0x00600A89): an empty tag the module lacks answers false, one a list holds true.
    #[test]
    fn for_script_do_area_transition_0x00600a40_the_empty_tag_is_looked_up_as_given() {
        let mut w = World::default();
        area_lists(&mut w, &["listed"]);
        assert!(!w.module_has_area(""));
        area_lists(&mut w, &[""]);
        assert!(w.module_has_area(""));
    }

    /// `CCModule::ForScript_DoAreaTransition` (0x00600A40) through command 745 (0x0065F5F0): an area only a list holds is
    /// requested with the waypoint (`GameModeLoadingData_transition` 0x006C5640 at 0x00600B90, `SetGameMode(9, 1, ..)` at
    /// 0x00600BAC), the answer 1; a tag nobody holds requests nothing, the answer 0.
    #[test]
    fn for_script_do_area_transition_0x00600a40_requests_the_listed_area_with_its_waypoint() {
        use crate::scripting::commands::DO_AREA_TRANSITION;
        let s = |t: &str| crate::scripting::value::Value::String(std::sync::Arc::from(t));
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        area_lists(&mut w, &["far"]);
        let stack = crate::test_support::call(&mut w, hero, DO_AREA_TRANSITION, &[s("nowhere"), s("wp")]);
        assert_eq!(stack, [crate::scripting::value::Value::Int(0)]);
        assert!(w.area_transition.is_none());
        let stack = crate::test_support::call(&mut w, hero, DO_AREA_TRANSITION, &[s("far"), s("wp_gate")]);
        assert_eq!(stack, [crate::scripting::value::Value::Int(1)]);
        assert_eq!(w.area_transition, Some(("far".into(), "wp_gate".into())));
    }

    /// `ScriptVariableKey::GetName` (0x00702930): the save writers (0x00705A70, 0x00704BA0) label each variable with the
    /// name its key gives back, the very name it was set under, whatever its type, case and spelling kept.
    #[test]
    fn get_name_0x00702930_a_saved_variable_is_labelled_with_the_name_it_was_set_under() {
        let mut l = Locals::default();
        l.ints.insert("PLOT_Done".to_owned(), 3);
        l.floats.insert("fSpeed".to_owned(), 1.5);
        l.strings.insert("sTag".to_owned(), "x".to_owned());
        l.objects.insert("oTarget".to_owned(), 7);
        l.resources.insert("rDialog".to_owned(), "d.dlg".to_owned());
        let mut names: Vec<String> = l.write_to_save().into_iter().map(|(n, _)| n).collect();
        names.sort();
        assert_eq!(names, ["PLOT_Done", "fSpeed", "oTarget", "rDialog", "sTag"]);
        let saved = l.write_to_save();
        assert!(saved.contains(&("PLOT_Done".to_owned(), SavedVar::Int(3))));
        assert!(saved.contains(&("rDialog".to_owned(), SavedVar::Resource("d.dlg".to_owned()))));
    }

    /// `ScriptVariableKey::ScriptVariableKey_wstring` (0x004E8960): the key is made from the name's characters, whether the
    /// wstring holds them in its own buffer (capacity under 8, 0x004E8964) or on the heap, so a variable set under a name
    /// is found again by that name at any length, case and spelling kept, and by no other.
    #[test]
    fn script_variable_key_wstring_0x004e8960_a_name_of_any_length_finds_its_own_variable() {
        let names = [
            "N",
            "SEVEN_7",
            "EIGHT__8",
            "A_MUCH_LONGER_VARIABLE_NAME_THAN_THE_BUFFER",
        ];
        let mut l = Locals::default();
        for (i, name) in names.iter().enumerate() {
            l.ints.insert((*name).to_owned(), i as i32 + 1);
        }
        for (i, name) in names.iter().enumerate() {
            assert_eq!(l.ints.get(*name), Some(&(i as i32 + 1)), "{name}");
        }
        assert_eq!(l.ints.get("n"), None);
        assert_eq!(l.ints.get("EIGHT__"), None);
        assert_eq!(l.ints.get("EIGHT__8_"), None);
    }

    /// `CCCreature::InitMembers` (0x006B4070): a creature just made is unseen by the party (+0xB80 = 0, 0x006B4163), not a
    /// plot giver (+0x25A = 0, 0x006B416A), not stealthed (+0x7F0 = 0, 0x006B4545), out of combat (`SetCombatState(0)`,
    /// 0x006B4597) with an empty perception list (+0xC18, 0x006B457F), no sub-action progress (+0xB64 = 0, 0x006B413D), its
    /// effects dirty (+0xC3D = 1, 0x006B4627), an upkeep cost of 0 (0x006B462E), not yet spawned (+0xC54 = 0, 0x006B4551)
    /// and no CharType but the constructor's (0x006B453E), so not a hero.
    #[test]
    fn init_members_0x006b4070_a_creature_starts_unseen_calm_and_dirty() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        let o = w.get(c).unwrap();
        assert!(!o.creature.seen_by_party);
        assert!(o.creature.perceived.is_empty());
        assert!(o.creature.timers.effects_dirty);
        assert_eq!(o.creature.ability_upkeep_cost, 0.0);
        assert_eq!(o.progress, crate::game::cast::SubActionProgress::default());
        assert_eq!(o.state.get("stealth").copied().unwrap_or(0), 0);
        assert_eq!(o.state.get("plot_giver").copied().unwrap_or(0), 0);
        assert_eq!(o.state.get(CHAR_TYPE).copied().unwrap_or(NO_CHAR_TYPE), 0);
        assert!(!o.state.contains_key(SPAWNED));
        assert!(!crate::game::approach::is_in_combat(&w, c));
        assert!(!w.is_hero(c));
    }

    /// `ForScript_LogStoryEvent` (0x00643BF0) appends at the end (0x00643C2F, element count-1 read at 0x00643C4A): the
    /// events already there are kept, in order.
    #[test]
    fn for_script_log_story_event_0x00643bf0_appends_after_the_events_there() {
        let mut w = World::default();
        w.for_script_log_story_event(3, "");
        w.for_script_log_story_event(9, "");
        w.for_script_log_story_event(5, "");
        let ids: Vec<u32> = w.interface.story_events.iter().map(|e| e.id).collect();
        assert_eq!(ids, [3, 9, 5]);
    }

    /// Field 0x424B is the id as given (SetUInt32 at 0x00643CA8).
    #[test]
    fn for_script_log_story_event_0x00643bf0_keeps_the_id_as_given() {
        let mut w = World::default();
        w.for_script_log_story_event(12345, "");
        assert_eq!(w.interface.story_events[0].id, 12345);
    }

    /// Field 0x424C is GetPlayTime's answer at the log (0x0069D340, called at 0x00643C92): whole seconds, truncated.
    #[test]
    fn for_script_log_story_event_0x00643bf0_takes_the_play_time_whole_seconds() {
        let mut w = World::default();
        w.tick(10.9);
        w.for_script_log_story_event(1, "");
        w.tick(42.2);
        w.for_script_log_story_event(2, "");
        let times: Vec<u32> = w.interface.story_events.iter().map(|e| e.play_time).collect();
        assert_eq!(times, [10, 42], "truncated, not rounded, and read at each log");
    }

    /// The play time logged is the one GetPlayTime gives after a reset (`ResetPlayTime` 0x0069D2B0), not the world's clock.
    #[test]
    fn for_script_log_story_event_0x00643bf0_play_time_counts_from_the_reset() {
        let mut w = World::default();
        w.tick(30.0);
        w.reset_play_time();
        w.tick(37.0);
        w.for_script_log_story_event(1, "");
        assert_eq!(w.interface.story_events[0].play_time, 7);
    }

    /// Field 0x424D is the UTC time of the log in seconds since 1970 (`_time64` at 0x00643C77, SetUInt64 at 0x00643CDC).
    #[test]
    fn for_script_log_story_event_0x00643bf0_stamps_the_utc_time_of_the_log() {
        let mut w = World::default();
        let before = unix_now();
        w.for_script_log_story_event(1, "");
        let after = unix_now();
        let at = w.interface.story_events[0].logged_at;
        assert!((before..=after).contains(&at), "{before} <= {at} <= {after}");
    }

    /// Field 0x424E is the string as given (SetStringById at 0x00643CEF).
    #[test]
    fn for_script_log_story_event_0x00643bf0_keeps_the_string_as_given() {
        let mut w = World::default();
        w.for_script_log_story_event(1, "shot_0001");
        assert_eq!(w.interface.story_events[0].text, "shot_0001");
    }

    /// No search before the append: the same id logged twice is two elements.
    #[test]
    fn for_script_log_story_event_0x00643bf0_keeps_a_repeated_id() {
        let mut w = World::default();
        w.for_script_log_story_event(4, "");
        w.for_script_log_story_event(4, "");
        assert_eq!(w.interface.story_events.len(), 2);
    }

    /// An object of `kind` at x made in no area, then put in `area` by `AddToObjectLists` (0x00682450).
    fn joined(w: &mut World, kind: ObjectType, x: f32, area: u32) -> u32 {
        let id = w.add(kind, "o", "o", OBJECT_INVALID, Vec3::new(x, 0.0, 0.0));
        add_to_object_lists(w, id, area);
        id
    }

    /// The area's x-sorted list (+0x690) of the ids given, in its order.
    fn by_x(w: &World, area: u32, ids: &[u32]) -> Vec<u32> {
        crate::world::creature::area_by_x(w, area)
            .into_iter()
            .filter(|id| ids.contains(id))
            .collect()
    }

    /// FindObjectIndexByX (0x0067CD00) and InsertAt at 0x006824C4: an object added goes in before the first one whose x is
    /// not below its own.
    #[test]
    fn add_to_object_lists_0x00682450_inserts_by_x() {
        let (mut w, area) = crate::test_support::world();
        let a = joined(&mut w, ObjectType::Placeable, 1.0, area);
        let c = joined(&mut w, ObjectType::Placeable, 3.0, area);
        let b = joined(&mut w, ObjectType::Placeable, 2.0, area);
        assert_eq!(w.get(b).unwrap().area, area);
        assert_eq!(by_x(&w, area, &[a, b, c]), [a, b, c]);
    }

    /// The lower bound of 0x0067CD00: of equal x, the one added last comes first.
    #[test]
    fn add_to_object_lists_0x00682450_puts_the_latest_first_among_equal_x() {
        let (mut w, area) = crate::test_support::world();
        let first = joined(&mut w, ObjectType::Placeable, 2.0, area);
        let second = joined(&mut w, ObjectType::Creature, 2.0, area);
        let third = joined(&mut w, ObjectType::Placeable, 2.0, area);
        assert_eq!(by_x(&w, area, &[first, second, third]), [third, second, first]);
    }

    /// FindObjectIndexByX answering none, push_back at 0x006824DB: an x above every listed one goes at the end.
    #[test]
    fn add_to_object_lists_0x00682450_pushes_the_greatest_x_at_the_end() {
        let (mut w, area) = crate::test_support::world();
        let a = joined(&mut w, ObjectType::Placeable, 1.0, area);
        let b = joined(&mut w, ObjectType::Placeable, 5.0, area);
        let far = joined(&mut w, ObjectType::Placeable, 50.0, area);
        assert_eq!(by_x(&w, area, &[a, b, far]), [a, b, far]);
    }

    /// AddToMobileObjectList (0x00682420, at 0x00682483): a creature goes at the end of the area's creature list, which
    /// GetCreaturesInAOE walks, whatever its x.
    #[test]
    fn add_to_object_lists_0x00682450_appends_a_creature_to_the_areas_creatures() {
        let (mut w, area) = crate::test_support::world();
        let aoe = w.add(ObjectType::AreaOfEffect, "aoe", "aoe", area, Vec3::ZERO);
        w.get_mut(aoe).unwrap().aoe = Some(crate::game::combat::aoe::AoeData::default());
        let early = joined(&mut w, ObjectType::Creature, 9.0, area);
        let late = joined(&mut w, ObjectType::Creature, 1.0, area);
        for c in [early, late] {
            w.get_mut(c).unwrap().creature.regions.push(aoe);
        }
        assert_eq!(crate::game::combat::aoe::creatures_in(&w, aoe), [early, late]);
    }

    /// An area of effect in `area` that lists each of `creatures` as inside: GetCreaturesInAOE then walks the area's
    /// creature list (+0x680) in its order.
    fn aoe_over(w: &mut World, area: u32, creatures: &[u32]) -> u32 {
        let aoe = w.add(ObjectType::AreaOfEffect, "aoe", "aoe", area, Vec3::ZERO);
        w.get_mut(aoe).unwrap().aoe = Some(crate::game::combat::aoe::AoeData::default());
        for &c in creatures {
            w.get_mut(c).unwrap().creature.regions.push(aoe);
        }
        aoe
    }

    /// AddToMobileObjectList (0x00682420): an id already in the list is found (0x0068242E) and not pushed again (the JNZ
    /// at 0x00682436): a creature put again in the area it is in keeps its place, ahead of one that joined after it.
    #[test]
    fn add_to_mobile_object_list_0x00682420_keeps_the_place_of_one_listed() {
        let (mut w, area) = crate::test_support::world();
        let early = joined(&mut w, ObjectType::Creature, 0.0, area);
        let late = joined(&mut w, ObjectType::Creature, 0.0, area);
        let place = w.get(early).unwrap().area_joined;
        add_to_object_lists(&mut w, early, area);
        assert_eq!(w.get(early).unwrap().area_joined, place);
        let aoe = aoe_over(&mut w, area, &[early, late]);
        assert_eq!(crate::game::combat::aoe::creatures_in(&w, aoe), [early, late]);
    }

    /// A creature taken off the area's lists as it leaves (`CCObject::RemoveFromArea` 0x00697060: its area -1 at 0x00697079,
    /// `RemoveFromObjectLists` at 0x0068B07B) is absent again: put back, it is pushed at the end (0x0068243F), behind those
    /// that stayed.
    #[test]
    fn add_to_mobile_object_list_0x00682420_one_that_left_joins_at_the_end() {
        let (mut w, area) = crate::test_support::world();
        let first = joined(&mut w, ObjectType::Creature, 0.0, area);
        let second = joined(&mut w, ObjectType::Creature, 0.0, area);
        w.get_mut(first).unwrap().area = OBJECT_INVALID;
        add_to_object_lists(&mut w, first, area);
        assert!(w.get(first).unwrap().area_joined > w.get(second).unwrap().area_joined);
        let aoe = aoe_over(&mut w, area, &[first, second]);
        assert_eq!(crate::game::combat::aoe::creatures_in(&w, aoe), [second, first]);
    }

    /// A creature coming from another area is absent from this one's list (the other area's `RemoveFromObjectLists`
    /// leaves it in none here): it joins at the end, though its id is older.
    #[test]
    fn add_to_mobile_object_list_0x00682420_one_from_another_area_joins_at_the_end() {
        let (mut w, area) = crate::test_support::world();
        let elsewhere = w.add(ObjectType::Area, "b", "b", OBJECT_INVALID, Vec3::ZERO);
        let mover = joined(&mut w, ObjectType::Creature, 0.0, elsewhere);
        let here = joined(&mut w, ObjectType::Creature, 0.0, area);
        add_to_object_lists(&mut w, mover, area);
        let aoe = aoe_over(&mut w, area, &[mover, here]);
        assert_eq!(crate::game::combat::aoe::creatures_in(&w, aoe), [here, mover]);
    }

    /// The switch at 0x00682470 falls through to 0x00682492 for every type: a placeable, a waypoint and a creature all join
    /// the x-sorted list.
    #[test]
    fn add_to_object_lists_0x00682450_lists_every_type_by_x() {
        let (mut w, area) = crate::test_support::world();
        let wp = joined(&mut w, ObjectType::Waypoint, 3.0, area);
        let p = joined(&mut w, ObjectType::Placeable, 1.0, area);
        let c = joined(&mut w, ObjectType::Creature, 2.0, area);
        assert_eq!(by_x(&w, area, &[wp, p, c]), [p, c, wp]);
    }

    /// `CCParty::CCParty` 0x0063A8A6: a new party runs (+0x4A8 = 1).
    #[test]
    fn ccparty_0x0063a3c0_a_new_party_runs() {
        let mut w = World::default();
        w.party_state.run = false;
        w.create_party();
        assert!(w.party_state.run);
    }

    /// 0x0063A8AD: a new party's pack-full flag (+0x4A9) is clear.
    #[test]
    fn ccparty_0x0063a3c0_a_new_party_is_not_full() {
        let mut w = World::default();
        w.party_state.inventory_full = true;
        w.create_party();
        assert!(!w.party_state.inventory_full);
    }

    /// 0x0063A464-0x0063A4C9: AutoLevelDefault, QuickbarLocked and HoldPositions false, QuickbarExpandValue 0.0.
    #[test]
    fn ccparty_0x0063a3c0_a_new_partys_settings_are_off() {
        let mut w = World::default();
        let p = &mut w.party_state;
        p.auto_level_default = true;
        p.quickbar_locked = true;
        p.hold = true;
        p.quickbar_expand = 5.0;
        w.create_party();
        let p = &w.party_state;
        assert!(!p.auto_level_default);
        assert!(!p.quickbar_locked);
        assert!(!p.hold);
        assert_eq!(p.quickbar_expand, 0.0);
    }

    /// 0x0063A902-0x0063A90A: a new party's leader (+0x1E8) is -1.
    #[test]
    fn ccparty_0x0063a3c0_a_new_party_has_no_leader() {
        let mut w = World::default();
        w.party_state.leader = w.hero();
        w.create_party();
        assert_eq!(w.party_state.leader, OBJECT_INVALID);
    }

    /// 0x0063A5F2-0x0063A717: a new party's selection, active list, pool and non-party followers are empty.
    #[test]
    fn ccparty_0x0063a3c0_a_new_partys_lists_are_empty() {
        let mut w = World::default();
        let p = &mut w.party_state;
        p.selection = vec![7];
        p.joined = vec![7];
        p.pooled = vec![7];
        p.non_party = vec![8];
        w.create_party();
        let p = &w.party_state;
        assert!(p.selection.is_empty());
        assert!(p.joined.is_empty());
        assert!(p.pooled.is_empty());
        assert!(p.non_party.is_empty());
    }

    /// 0x0063A87E-0x0063A89E: a new party's first, last and dog names are empty.
    #[test]
    fn ccparty_0x0063a3c0_a_new_partys_names_are_empty() {
        let mut w = World::default();
        let n = &mut w.party_state.names;
        n.first = "A".into();
        n.last = "B".into();
        n.dog = "C".into();
        w.create_party();
        assert_eq!(w.party_state.names, crate::game::party::names::PartyNames::default());
        assert!(w.party_state.names.first.is_empty() && w.party_state.names.dog.is_empty());
    }

    /// 0x0063A904: the party's group id (+0x1E4) is 0, which a creature joining the active party of a new party takes.
    #[test]
    fn ccparty_0x0063a3c0_a_new_partys_group_is_0() {
        assert_eq!(crate::game::party::membership::PARTY_GROUP, 0);
        let mut w = World::default();
        w.create_party();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        w.get_mut(c).unwrap().state.insert("group", 3);
        crate::game::party::membership::set_follower_state(&mut w, c, crate::game::party::membership::ACTIVE);
        assert_eq!(crate::game::combat::perception::group(&w, c), 0);
    }

    /// 0x0063A877 and 0x0063A6CC: the follow's sides are not swapped (+0x450 = 1) and its flip clock (+0x228) is 0.
    #[test]
    fn ccparty_0x0063a3c0_a_new_partys_follow_is_not_swapped() {
        let mut w = World::default();
        w.party_state.follow.swapped = true;
        w.party_state.follow.since_flip = 3.0;
        w.create_party();
        assert!(!w.party_state.follow.swapped);
        assert_eq!(w.party_state.follow.since_flip, 0.0);
    }

    /// 0x0063A995: a new party's Inventory is new: an empty purse, an empty backpack and no recipes.
    #[test]
    fn ccparty_0x0063a3c0_a_new_partys_inventory_is_empty() {
        let mut w = World::default();
        let old = w.party();
        w.set_money(old, 40);
        w.recipes.push(9);
        w.create_party();
        let party = w.party();
        assert_eq!(w.money(party), 0);
        assert!(w.get(party).unwrap().inventory.is_empty());
        assert!(w.recipes.is_empty());
    }

    /// 0x0063A81E: a new party's alert container (+0x330) is built empty (`Notifications::Notifications` 0x00629520), so an
    /// alert raised before the party was made, which went into the old party's container, does not reach the new one.
    #[test]
    fn ccparty_0x0063a3c0_alerts_raised_before_a_new_party_do_not_reach_it() {
        let mut w = World::default();
        let i = &mut w.interface;
        i.approval_notices.push((7, 5));
        i.level_up_notices.push((7, true));
        i.alert_requests.push(crate::gui::AlertRequest::Money(5));
        i.items_alert = true;
        i.quest_notices.push(Default::default());
        i.quest_banners.push_back(Default::default());
        w.journal.codex.pending.push(crate::world::codex::CodexUpdate {
            resref: "c".into(),
            was_locked: true,
            name: 1,
            alert: None,
        });
        w.create_party();
        assert!(crate::gui::interface_queues::take_approval_notices(&mut w).is_empty());
        assert!(crate::gui::interface_queues::take_level_up_notices(&mut w).is_empty());
        assert!(crate::gui::interface_queues::take_alert_requests(&mut w).is_empty());
        assert!(!crate::gui::interface_queues::take_items_alert(&mut w));
        assert!(w.interface.quest_notices.is_empty());
        assert!(w.interface.quest_banners.is_empty());
        assert!(w.journal.codex.pending.is_empty());
    }

    /// 0x0063A841-0x0063A869: a new party's PartyStoredItem map (+0x434) is empty.
    #[test]
    fn ccparty_0x0063a3c0_a_new_party_has_no_stored_items() {
        let mut w = World::default();
        w.party_state.stored_items.insert(5, Default::default());
        w.create_party();
        assert!(w.party_state.stored_items.is_empty());
    }

    /// `CCObject::FindEventEntry` (0x00697350) finds the target's one record of the type, which holds its listeners in the
    /// order `RegisterEventListener` (0x0069B270) appended them: every listener of the type, in registration order.
    #[test]
    fn find_event_entry_0x00697350_gives_the_types_listeners_in_registration_order() {
        let mut w = World::default();
        w.listen(1, 30, 5);
        w.listen(1, 10, 5);
        w.listen(1, 20, 5);
        assert_eq!(w.listeners_of(1, 5), vec![30, 10, 20]);
    }

    /// No record of the type on the target: the scan runs out and answers null (0x006973A7), so nobody listens.
    #[test]
    fn find_event_entry_0x00697350_gives_no_listener_for_a_type_without_a_record() {
        let mut w = World::default();
        assert!(w.listeners_of(1, 5).is_empty());
        w.listen(1, 10, 6);
        assert!(w.listeners_of(1, 5).is_empty());
    }

    /// Only the record whose type equals the one asked (0x0069739E) is found: another type's listeners on the same target,
    /// registered before, between or after, are not among them.
    #[test]
    fn find_event_entry_0x00697350_keeps_each_types_listeners_apart() {
        let mut w = World::default();
        w.listen(1, 10, 7);
        w.listen(1, 20, 5);
        w.listen(1, 30, 3);
        w.listen(1, 40, 5);
        assert_eq!(w.listeners_of(1, 5), vec![20, 40]);
        assert_eq!(w.listeners_of(1, 7), vec![10]);
        assert_eq!(w.listeners_of(1, 3), vec![30]);
    }

    /// The records searched are the object's own (ESI+0x29C): another target's listeners of the same type are not found.
    #[test]
    fn find_event_entry_0x00697350_reads_only_the_targets_own_records() {
        let mut w = World::default();
        w.listen(1, 10, 5);
        w.listen(2, 20, 5);
        assert_eq!(w.listeners_of(1, 5), vec![10]);
        assert_eq!(w.listeners_of(2, 5), vec![20]);
        assert!(w.listeners_of(3, 5).is_empty());
    }

    /// `CCObject::UnregisterEventListener` (0x006983A0): `VectorRemoveValue` (0x004E9640, `std::remove` then `erase`) takes
    /// every copy of the id out of the record, so a listener registered twice hears the type no more.
    #[test]
    fn unregister_event_listener_0x006983a0_removes_every_copy() {
        let mut w = World::default();
        w.listen(1, 10, 5);
        w.listen(1, 10, 5);
        w.unlisten(1, 10, 5);
        assert!(w.listeners_of(1, 5).is_empty());
    }

    /// `CCObject::UnregisterEventListener` (0x006983A0): `std::remove` keeps the order of what it leaves, so the type's other
    /// listeners stay in the order they registered.
    #[test]
    fn unregister_event_listener_0x006983a0_keeps_the_others_in_order() {
        let mut w = World::default();
        for listener in [30, 10, 20, 10, 40] {
            w.listen(1, listener, 5);
        }
        w.unlisten(1, 10, 5);
        assert_eq!(w.listeners_of(1, 5), vec![30, 20, 40]);
    }

    /// `CCObject::UnregisterEventListener` (0x006983A0): only the record `FindEventEntry` (0x00697350) finds for the type on
    /// the target is touched: the listener on another type of that target, or on another target, still hears.
    #[test]
    fn unregister_event_listener_0x006983a0_touches_only_the_types_record() {
        let mut w = World::default();
        w.listen(1, 10, 5);
        w.listen(1, 10, 6);
        w.listen(2, 10, 5);
        w.unlisten(1, 10, 5);
        assert!(w.listeners_of(1, 5).is_empty());
        assert_eq!(w.listeners_of(1, 6), vec![10]);
        assert_eq!(w.listeners_of(2, 5), vec![10]);
    }

    /// `CCObject::UnregisterEventListener` (0x006983A0): no record of the type (the null test at 0x006983AC) or no such
    /// listener in it changes nothing.
    #[test]
    fn unregister_event_listener_0x006983a0_without_a_record_or_listener_does_nothing() {
        let mut w = World::default();
        w.unlisten(1, 10, 5);
        assert!(w.listeners_of(1, 5).is_empty());
        w.listen(1, 20, 5);
        w.unlisten(1, 10, 5);
        w.unlisten(1, 20, 9);
        assert_eq!(w.listeners_of(1, 5), vec![20]);
    }

    /// `RegisterEventListener` (0x0069B270) appends to the record it finds with no check for the id, so registering twice
    /// hears twice; `UnregisterEventListener` (0x006983A0) removes every copy from the found record, leaving the other
    /// listeners in order and other types untouched, and does nothing where no record or no such listener is.
    #[test]
    fn find_event_entry_0x00697350_record_found_by_register_and_unregister() {
        let mut w = World::default();
        w.listen(1, 10, 5);
        w.listen(1, 20, 5);
        w.listen(1, 10, 5);
        w.listen(1, 10, 6);
        assert_eq!(w.listeners_of(1, 5), vec![10, 20, 10]);
        w.unlisten(1, 10, 5);
        assert_eq!(w.listeners_of(1, 5), vec![20]);
        assert_eq!(w.listeners_of(1, 6), vec![10]);
        w.unlisten(1, 10, 9);
        w.unlisten(1, 99, 5);
        assert_eq!(w.listeners_of(1, 5), vec![20]);
        assert_eq!(w.listeners_of(1, 6), vec![10]);
    }

    /// `CCObject::RegisterEventListener` (0x0069B270): with no record for the type, one is made (0x0069B2AF-0x0069B33A) and
    /// the listener is put on it. Before the registration the type has no listener; after it, the listener is heard.
    #[test]
    fn register_event_listener_0x0069b270_a_new_type_hears_its_listener() {
        let mut w = World::default();
        assert!(w.listeners_of(1, 5).is_empty());
        w.listen(1, 10, 5);
        assert_eq!(w.listeners_of(1, 5), vec![10]);
    }

    /// `CCObject::RegisterEventListener` (0x0069B270) adds the id to the end of the record's list (0x0069B36D-0x0069B394):
    /// listeners added after the first follow it in order, whatever their ids.
    #[test]
    fn register_event_listener_0x0069b270_appends_in_registration_order() {
        let mut w = World::default();
        w.listen(1, 30, 5);
        w.listen(1, 10, 5);
        w.listen(1, 20, 5);
        w.listen(1, 5, 5);
        assert_eq!(w.listeners_of(1, 5), vec![30, 10, 20, 5]);
    }

    /// `CCObject::RegisterEventListener` (0x0069B270) does not check for an id already on the record, so the same listener
    /// registered twice for a type is listed twice.
    #[test]
    fn register_event_listener_0x0069b270_twice_lists_the_listener_twice() {
        let mut w = World::default();
        w.listen(1, 10, 5);
        w.listen(1, 10, 5);
        assert_eq!(w.listeners_of(1, 5), vec![10, 10]);
    }

    /// `CCObject::RegisterEventListener` (0x0069B270): every type has its own record (the type is stored at 0x0069B2DE),
    /// so registering for one type leaves the other types' lists as they were. That holds whether the new type sorts
    /// before or after the existing ones (the insert at 0x0069B32C, the push at 0x0069B33A).
    #[test]
    fn register_event_listener_0x0069b270_leaves_other_types_alone() {
        let mut w = World::default();
        w.listen(1, 10, 5);
        w.listen(1, 20, 9);
        w.listen(1, 30, 2);
        w.listen(1, 40, 7);
        assert_eq!(w.listeners_of(1, 5), vec![10]);
        assert_eq!(w.listeners_of(1, 9), vec![20]);
        assert_eq!(w.listeners_of(1, 2), vec![30]);
        assert_eq!(w.listeners_of(1, 7), vec![40]);
        assert!(w.listeners_of(1, 6).is_empty());
    }

    /// `CCObject::RegisterEventListener` (0x0069B270) writes to the target's own records (+0x298), so another target has no
    /// listener of that type.
    #[test]
    fn register_event_listener_0x0069b270_is_the_targets_own() {
        let mut w = World::default();
        w.listen(1, 10, 5);
        w.listen(2, 20, 5);
        assert_eq!(w.listeners_of(1, 5), vec![10]);
        assert_eq!(w.listeners_of(2, 5), vec![20]);
        assert!(w.listeners_of(3, 5).is_empty());
    }

    /// `CCModule::FindEventListener` (0x005FE8A0): the module's record whose type equals the one asked (0x005FE8EE) is
    /// found, so a listener registered on the module for the type is heard.
    #[test]
    fn find_event_listener_0x005fe8a0_finds_the_modules_listener_of_the_type() {
        let mut w = World::default();
        let module = w.module();
        w.listen(module, 10, 5);
        assert_eq!(w.listeners_of(module, 5), vec![10]);
    }

    /// `CCModule::FindEventListener` (0x005FE8A0): a type with no record runs the scan out and answers null (0x005FE8F7);
    /// other types' listeners are not given for it.
    #[test]
    fn find_event_listener_0x005fe8a0_finds_nothing_for_a_type_nobody_listens_to() {
        let mut w = World::default();
        let module = w.module();
        w.listen(module, 10, 6);
        w.listen(module, 20, 4);
        assert!(w.listeners_of(module, 5).is_empty());
    }

    /// `CCModule::FindEventListener` (0x005FE8A0): with no records at all (the list's null start, 0x005FE8B8) nothing is
    /// found.
    #[test]
    fn find_event_listener_0x005fe8a0_finds_nothing_with_no_records() {
        let w = World::default();
        assert!(w.listeners_of(w.module(), 5).is_empty());
    }

    /// `CCModule::FindEventListener` (0x005FE8A0) answers the first record of the type (0x005FE8F0), the one
    /// `CCModule::RegisterEventListener` (0x00601D00) appends to: the type's listeners together, in registration order,
    /// whatever was registered for other types between them.
    #[test]
    fn find_event_listener_0x005fe8a0_keeps_the_types_listeners_in_registration_order() {
        let mut w = World::default();
        let module = w.module();
        w.listen(module, 30, 5);
        w.listen(module, 99, 7);
        w.listen(module, 10, 5);
        w.listen(module, 20, 5);
        assert_eq!(w.listeners_of(module, 5), vec![30, 10, 20]);
        assert_eq!(w.listeners_of(module, 7), vec![99]);
    }

    /// `CCModule::RegisterEventListener` (0x00601D00): with no record for the type (0x00601D39) one is made for it
    /// (0x00601D6E) holding the listener alone.
    #[test]
    fn register_event_listener_0x00601d00_makes_the_types_record_with_the_listener() {
        let mut w = World::default();
        let module = w.module();
        assert!(w.listeners_of(module, 5).is_empty());
        w.listen(module, 10, 5);
        assert_eq!(w.listeners_of(module, 5), vec![10]);
    }

    /// `CCModule::RegisterEventListener` (0x00601D00): to a record already there the listener is appended at its end
    /// (0x00601E00, or the vector's insert at its end 0x00601E24).
    #[test]
    fn register_event_listener_0x00601d00_appends_to_the_types_record() {
        let mut w = World::default();
        let module = w.module();
        w.listen(module, 30, 5);
        w.listen(module, 10, 5);
        w.listen(module, 20, 5);
        assert_eq!(w.listeners_of(module, 5), vec![30, 10, 20]);
    }

    /// `CCModule::RegisterEventListener` (0x00601D00): the listener is not looked for among those there, so twice
    /// registered it is listed twice.
    #[test]
    fn register_event_listener_0x00601d00_keeps_a_listener_registered_twice_twice() {
        let mut w = World::default();
        let module = w.module();
        w.listen(module, 10, 5);
        w.listen(module, 10, 5);
        assert_eq!(w.listeners_of(module, 5), vec![10, 10]);
    }

    /// `CCModule::RegisterEventListener` (0x00601D00): the record is the type's own (`FindEventListener` 0x005FE8A0), and a
    /// new type's record goes in among the others by type (0x00601DAB) without touching theirs.
    #[test]
    fn register_event_listener_0x00601d00_adds_to_the_given_type_alone() {
        let mut w = World::default();
        let module = w.module();
        w.listen(module, 10, 9);
        w.listen(module, 20, 2);
        w.listen(module, 30, 5);
        w.listen(module, 40, 9);
        assert_eq!(w.listeners_of(module, 9), vec![10, 40]);
        assert_eq!(w.listeners_of(module, 2), vec![20]);
        assert_eq!(w.listeners_of(module, 5), vec![30]);
        assert!(w.listeners_of(module, 7).is_empty());
    }

    /// `CCModule::RegisterEventListener` (0x00601D00): the records are the module's own (+0x184); another object's
    /// listeners of the type are not added to.
    #[test]
    fn register_event_listener_0x00601d00_changes_the_modules_records_alone() {
        let mut w = World::default();
        let module = w.module();
        let other = module + 1;
        w.listen(module, 10, 5);
        assert!(w.listeners_of(other, 5).is_empty());
        assert_eq!(w.listeners_of(module, 5), vec![10]);
    }

    /// `CCModule::UnregisterEventListener` (0x005FFD50) removes from the record `FindEventListener` (0x005FE8A0) finds for
    /// the type: that type's listener goes, the same listener on another type of the module stays.
    #[test]
    fn find_event_listener_0x005fe8a0_record_found_by_unregister() {
        let mut w = World::default();
        let module = w.module();
        w.listen(module, 10, 5);
        w.listen(module, 20, 5);
        w.listen(module, 10, 6);
        w.unlisten(module, 10, 5);
        assert_eq!(w.listeners_of(module, 5), vec![20]);
        assert_eq!(w.listeners_of(module, 6), vec![10]);
    }

    /// `ClientAIMaster::Update` (0x0064A2D0) updates the projectile manager with the world timer's frame delta only when it
    /// is above 0 (`FCOM` against 0, `TEST AH, 0x41` / `JNZ` at 0x0064A4D2-0x0064A4DB): the delta itself is handed on, and a
    /// delta of 0, a negative one or a NaN gives no update.
    #[test]
    fn client_update_0x0064a2d0_updates_the_projectile_manager_only_with_game_time_above_0() {
        let world = World::default();
        assert!(world.interface.game_mode.runs_world());
        assert_eq!(world.projectile_update_secs(0.05), Some(0.05));
        assert_eq!(world.projectile_update_secs(f32::MIN_POSITIVE), Some(f32::MIN_POSITIVE));
        assert_eq!(world.projectile_update_secs(0.0), None);
        assert_eq!(world.projectile_update_secs(-0.05), None);
        assert_eq!(world.projectile_update_secs(f32::NAN), None);
    }

    /// `ClientAIMaster::Update` (0x0064A2D0) does not come to the projectile manager in a pause (the paused branch returns at
    /// 0x0064A314, before 0x0064A4AD), and `GameModeController::Update` (0x00641F90) runs none of it in a mode that does not
    /// run the world or while the world is held: no update then, whatever the frame's time, and one again after.
    #[test]
    fn client_update_0x0064a2d0_updates_no_projectile_manager_paused_held_or_in_a_mode_without_the_world() {
        let mut world = World::default();
        assert!(world.set_paused(true));
        assert_eq!(world.projectile_update_secs(0.05), None, "paused");
        assert!(world.set_paused(false));
        assert_eq!(world.projectile_update_secs(0.05), Some(0.05));
        world.set_held(true);
        assert_eq!(world.projectile_update_secs(0.05), None, "held");
        world.set_held(false);
        assert_eq!(world.projectile_update_secs(0.05), Some(0.05));
        world.interface.game_mode = crate::gui::GameMode::Cutscene;
        assert!(!world.interface.game_mode.runs_world());
        assert_eq!(
            world.projectile_update_secs(0.05),
            None,
            "a mode that does not run the world"
        );
    }

    /// `CCModule::CCModule` (0x00604410): a loaded game's module takes the save's campaign ObjectID as its id (0x0060478C),
    /// and the world's module handle and the object under it follow.
    #[test]
    fn module_constructor_0x00604410_takes_the_saves_campaign_id() {
        /// Fixture: a campaign ObjectID a save kept, not one the new world has given out.
        const SAVED_MODULE_ID: u32 = 4321;
        let mut world = World::default();
        let before = world.module();
        world.restore_module_id(SAVED_MODULE_ID);
        assert_eq!(world.module(), SAVED_MODULE_ID);
        assert!(world.get(SAVED_MODULE_ID).is_some_and(|o| o.kind == ObjectType::Module));
        assert!(world.get(before).is_none());
    }

    /// `CCModule::CCModule` (0x00604410): the module registers under the saved id (`AddObject` 0x0060477E after the set at
    /// 0x00604758), so an object made after the load is never given the module's id, even one the new world would have
    /// given out next.
    #[test]
    fn module_constructor_0x00604410_keeps_the_saved_id_from_later_objects() {
        let mut world = World::default();
        let probe = world.add(ObjectType::Placeable, "probe", "probe", OBJECT_INVALID, Vec3::ZERO);
        let saved = probe + 1;
        world.restore_module_id(saved);
        for _ in 0..4 {
            let id = world.add(ObjectType::Placeable, "later", "later", OBJECT_INVALID, Vec3::ZERO);
            assert_ne!(id, saved);
        }
        assert_eq!(world.module(), saved);
        assert!(world.get(saved).is_some_and(|o| o.kind == ObjectType::Module));
    }

    /// `CCModule::CCModule` (0x00604410) with no campaign struct (the jump to 0x0060475A): the module keeps the id
    /// `AddObject` gave it (0x0060477E), and that id holds the module.
    #[test]
    fn module_constructor_0x00604410_without_a_save_keeps_its_own_id() {
        let world = World::default();
        let module = world.module();
        assert!(world.get(module).is_some_and(|o| o.kind == ObjectType::Module));
    }

    /// `CCModule::CCModule` (0x00604410) makes the module empty: no event switched off (+0x178, size 0 at 0x006044D0), no
    /// listener (+0x184), no stage (+0x388 at 0x0060479E) and a fresh tutorial control (0x00604873: no entries, off,
    /// nothing waited for). The shared character area and table names (+0x350, +0x36C) the constructor leaves empty are
    /// not asked here: `CCModule::Load` (0x00605430) fills them with their defaults (0x006057F3, 0x00605803) before anything
    /// reads them, and the world stands for the module as its load leaves them.
    #[test]
    fn module_constructor_0x00604410_starts_the_module_empty() {
        let world = World::default();
        let module = world.module();
        assert!(world.get(module).is_some_and(|o| o.disabled_events.is_empty()));
        assert!((0..64).all(|kind| world.listeners_of(module, kind).is_empty()));
        assert_eq!(world.stage_area, None);
        let tutorials = &world.interface.tutorials;
        assert!(tutorials.entries.is_empty());
        assert!(!tutorials.enabled);
        assert_eq!(tutorials.waiting, None);
        assert_eq!(tutorials.training_step(), 0);
    }

    /// `CCObject::Area` (0x00695180): an object whose area id (+0x254) names an area is in that area (GetArea 0x00695CD0
    /// finds it, its slot 8 answers it).
    #[test]
    fn area_0x00695180_answers_the_area_an_object_names() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let other = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", other, Vec3::ZERO);
        assert_eq!(w.area(c), Some(area));
        assert_eq!(w.area(p), Some(other));
    }

    /// `CCObject::Area` (0x00695180): an area id naming no object gives none (GetArea's `JZ` at 0x00695CFE, then Area's at
    /// 0x0069518C to `XOR EAX, EAX`), whether it is the invalid id or the id of an object since destroyed; an object that
    /// is gone has no area either.
    #[test]
    fn area_0x00695180_of_an_area_id_naming_nothing_is_none() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        let gone = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.destroy(gone);
        w.get_mut(c).unwrap().area = OBJECT_INVALID;
        assert_eq!(w.area(c), None);
        w.get_mut(c).unwrap().area = gone;
        assert_eq!(w.area(c), None);
        assert_eq!(w.area(gone), None);
        assert_eq!(w.area(OBJECT_INVALID), None);
    }

    /// `CCObject::Area` (0x00695180): an area id naming an object that is not an area gives none (that object's slot 8,
    /// called by GetArea at 0x00695D05, is `Stub::ReturnZero` 0x004137B0), a placeable or a creature alike.
    #[test]
    fn area_0x00695180_of_an_area_id_naming_no_area_is_none() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let other = w.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.get_mut(c).unwrap().area = p;
        assert_eq!(w.area(c), None);
        w.get_mut(c).unwrap().area = other;
        assert_eq!(w.area(c), None);
        w.get_mut(c).unwrap().area = area;
        assert_eq!(w.area(c), Some(area));
    }

    /// `GroupHostility::Save` (0x0064C260): a row per group of the first three and every group set, each listing the lower groups it
    /// is hostile to (#186: the Wilds' darkspawn, group 18, hostile to 0 and 4); a group set only as the lower of its pairs has no row.
    #[test]
    fn the_saved_hostility_rows_list_the_lower_groups_of_each_group_set() {
        let mut world = World::default();
        world.set_hostile(18, 0, true);
        world.set_hostile(4, 18, true);
        world.set_hostile(18, 7, false);
        let rows = world.saved_hostility_rows();
        assert_eq!(rows.iter().map(|(g, _)| *g).collect::<Vec<_>>(), vec![0, 1, 2, 18]);
        let hostile_to = |a: i32| rows.iter().find(|(g, _)| *g == a).map(|(_, h)| h.clone()).unwrap();
        assert_eq!(hostile_to(18), vec![0, 4]);
        assert!(!hostile_to(0).contains(&18));
    }

    /// `AIMaster::InitHostilityTable` (0x0064BDE0) makes a table whose one row is group 0's (0x0064BE4E, pushed at 0x0064BE5F):
    /// a new world's saved rows begin with group 0's.
    #[test]
    fn init_hostility_table_0x0064bde0_makes_group_0s_row() {
        let rows = World::default().saved_hostility_rows();
        assert_eq!(rows.first().map(|(g, _)| *g), Some(0));
    }

    /// `AIMaster::InitHostilityTable` (0x0064BDE0): group 0's new row holds no group (`HostilityRow::HostilityRow` 0x0064B570),
    /// so the table makes no pair hostile; the pairs a new world has hostile, (0, 1) and (1, 2), are module_core's MODULE_LOAD
    /// script's, filed in the rows of groups 1 and 2, not in group 0's.
    #[test]
    fn init_hostility_table_0x0064bde0_makes_group_0s_row_empty() {
        let world = World::default();
        let rows = world.saved_hostility_rows();
        assert_eq!(rows[0], (0, vec![]));
        for a in 0..10 {
            for b in 0..10 {
                let key = (a.min(b), a.max(b));
                if key != (0, 1) && key != (1, 2) {
                    assert!(!world.hostile(a, b), "{a} {b}");
                }
            }
        }
    }

    /// `HostilityRow::Save` (0x0064B690) writes the row's own group id (this+0) as 0x4043, unchanged (0x0064B6A4).
    #[test]
    fn hostility_row_save_0x0064b690_writes_the_rows_group_as_it_is() {
        let mut world = World::default();
        world.set_hostile(0, 250, true);
        let rows = world.saved_hostility_rows();
        assert!(rows.iter().any(|(g, h)| *g == 250 && *h == vec![0]));
    }

    /// `HostilityRow::Save` (0x0064B690) sizes the list 0x4044 to the row's hostile groups (0x0064B6E3 to 0x0064B6F4): one
    /// element for each, and none for group 0's row, which has no lower group.
    #[test]
    fn hostility_row_save_0x0064b690_lists_as_many_as_the_row_holds() {
        let mut world = World::default();
        world.set_hostile(20, 3, true);
        world.set_hostile(20, 5, true);
        world.set_hostile(20, 11, true);
        let rows = world.saved_hostility_rows();
        let hostile_to = |a: i32| rows.iter().find(|(g, _)| *g == a).map(|(_, h)| h.clone()).unwrap();
        assert_eq!(hostile_to(20).len(), 3);
        assert!(hostile_to(0).is_empty());
    }

    /// `HostilityRow::Save` (0x0064B690) writes element i of 0x4044 as the row's group at i (0x0064B718), in the row's own
    /// order: sorted ascending (`HostilityRow::FindGroupIndex` 0x0064B5B0), whatever order the pairs were set in.
    #[test]
    fn hostility_row_save_0x0064b690_writes_the_groups_in_the_rows_order() {
        let mut world = World::default();
        world.set_hostile(30, 12, true);
        world.set_hostile(4, 30, true);
        world.set_hostile(30, 7, true);
        let rows = world.saved_hostility_rows();
        let hostile_to = |a: i32| rows.iter().find(|(g, _)| *g == a).map(|(_, h)| h.clone()).unwrap();
        assert_eq!(hostile_to(30), vec![4, 7, 12]);
    }

    /// `HostilityRow::Save` (0x0064B690) writes a row that holds nothing too: its group as 0x4043 and an empty list (0x0064B6FD
    /// skips only the loop). A group set not hostile (`SetGroupHostility` 0x0064C060 makes its row anyway) is saved so.
    #[test]
    fn hostility_row_save_0x0064b690_writes_an_empty_row() {
        let mut world = World::default();
        world.set_hostile(9, 3, false);
        let rows = world.saved_hostility_rows();
        assert!(rows.contains(&(9, vec![])));
    }

    /// What `HostilityRow::Save` (0x0064B690) writes, `HostilityRow::Load` (0x0064BD20) reads back: the saved rows make the
    /// same matrix again, the pairs set not hostile included.
    #[test]
    fn hostility_row_save_0x0064b690_is_read_back_by_the_load() {
        let mut world = World::default();
        world.set_hostile(18, 0, true);
        world.set_hostile(4, 18, true);
        world.set_hostile(1, 2, false);
        world.set_hostile(9, 3, false);
        let rows = world.saved_hostility_rows();
        let mut loaded = World::default();
        loaded.restore_hostility(&rows);
        for a in 0..20 {
            for b in 0..20 {
                assert_eq!(loaded.hostile(a, b), world.hostile(a, b), "{a} {b}");
            }
        }
    }

    /// `SetMinutesPerHour` (0x00A35E50) keeps a nonzero count as the hour's minutes (+0x48).
    #[test]
    fn set_minutes_per_hour_0x00a35e50_keeps_a_nonzero_count() {
        assert_eq!(set_minutes_per_hour(5).minutes_per_hour, 5);
        assert_eq!(set_minutes_per_hour(1).minutes_per_hour, 1);
        assert_eq!(set_minutes_per_hour(255).minutes_per_hour, 255);
    }

    /// `SetMinutesPerHour` (0x00A35E50) keeps 0 as 1 (0x00A35E5E), and the day's lengths are one minute's.
    #[test]
    fn set_minutes_per_hour_0x00a35e50_counts_zero_as_one() {
        assert_eq!(set_minutes_per_hour(0), set_minutes_per_hour(1));
        assert_eq!(set_minutes_per_hour(0).minutes_per_hour, MINUTES_PER_HOUR_AT_LEAST);
        assert_eq!(set_minutes_per_hour(0).day_ms, 1_440_000);
        assert_eq!(set_minutes_per_hour(0).day_seconds, 1_440);
    }

    /// `SetMinutesPerHour` (0x00A35E50): a day in milliseconds (+0x4C) is the minutes times 1,440,000.
    #[test]
    fn set_minutes_per_hour_0x00a35e50_day_ms_is_minutes_times_1440000() {
        assert_eq!(set_minutes_per_hour(1).day_ms, DAY_MS_PER_HOUR_MINUTE);
        assert_eq!(set_minutes_per_hour(3).day_ms, 4_320_000);
        assert_eq!(set_minutes_per_hour(255).day_ms, 367_200_000);
    }

    /// `SetMinutesPerHour` (0x00A35E50): a day in seconds (+0x50) is the minutes times 1,440.
    #[test]
    fn set_minutes_per_hour_0x00a35e50_day_seconds_is_minutes_times_1440() {
        assert_eq!(set_minutes_per_hour(1).day_seconds, DAY_SECONDS_PER_HOUR_MINUTE);
        assert_eq!(set_minutes_per_hour(3).day_seconds, 4_320);
        assert_eq!(set_minutes_per_hour(255).day_seconds, 367_200);
    }

    /// The constructor (0x00A35F30) calls `SetMinutesPerHour` with 5: a day of 7,200,000 ms and 7,200 s, the lengths
    /// every world-timer conversion uses.
    #[test]
    fn set_minutes_per_hour_0x00a35e50_from_the_constructor_gives_the_timers_day() {
        assert_eq!(MINUTES_PER_HOUR, 5);
        assert_eq!(HOUR_LENGTH, set_minutes_per_hour(MINUTES_PER_HOUR));
        assert_eq!(HOUR_LENGTH.day_ms, 7_200_000);
        assert_eq!(HOUR_LENGTH.day_seconds, 7_200);
        assert_eq!(DAY_MS, 7_200_000);
        assert_eq!(DAY_SECONDS, 7_200.0);
        // One day's seconds and a second more: a day is taken off, a second's milliseconds remain.
        assert_eq!(seconds_to_days(7_201.0), 1);
        assert_eq!(seconds_to_day_milliseconds(7_201.0), 1_000);
    }

    /// The world timer `World::set_date_time` leaves, read at `now` 0.
    fn timer_at_date(year: u32, month: u32, day: u32, hour: u32, minute: u32, second: u32, ms: i32) -> (i32, i32) {
        let mut w = World {
            now: 0.0,
            ..World::default()
        };
        w.set_date_time(year, month, day, hour, minute, second, ms);
        w.world_timer()
    }

    /// `SetDateTime` (0x00A35E80) sets the timer to `DayNumber`'s day: year x 336 + (month - 1) x 28 + day - 1.
    #[test]
    fn set_date_time_0x00a35e80_sets_the_dates_day_number() {
        assert_eq!(day_number(0, 1, 1), 0);
        assert_eq!(day_number(2, 3, 4), 2 * DAYS_PER_YEAR + 2 * DAYS_PER_MONTH + 3);
        assert_eq!(day_number(2, 3, 4), 731);
        assert_eq!(day_number(10, 12, 28), 3_695);
        assert_eq!(timer_at_date(2, 3, 4, 0, 0, 0, 0), (731, 0));
        assert_eq!(timer_at_date(1340, 6, 1, 0, 0, 0, 0), (450_380, 0));
    }

    /// `DayNumber` (0x00A35C40): a year above 32,000 counts as 1340, a month outside 1..12 (0 too) as 6, a day outside 1..28
    /// adds nothing.
    #[test]
    fn set_date_time_0x00a35e80_counts_a_date_out_of_range_as_the_exe_does() {
        assert_eq!(day_number(32_000, 1, 1), 32_000 * 336);
        assert_eq!(day_number(32_001, 1, 1), 1340 * 336);
        assert_eq!(day_number(u32::MAX, 1, 1), DAYS_OF_A_YEAR_PAST_THE_LAST);
        assert_eq!(day_number(0, 0, 1), 5 * 28);
        assert_eq!(day_number(0, 13, 1), 5 * 28);
        assert_eq!(day_number(0, 12, 1), 11 * 28);
        assert_eq!(day_number(0, 1, 0), 0);
        assert_eq!(day_number(0, 1, 29), 0);
        assert_eq!(day_number(0, 1, 28), 27);
        assert_eq!(timer_at_date(40_000, 13, 30, 0, 0, 0, 0), (450_380, 0));
    }

    /// `MillisecondsOfDay` (0x00A35C90): hour x minutes-per-hour x 60,000 + minute x 60,000 + second x 1,000 + ms; at 5
    /// minutes an hour is 300,000 ms and 24 of them a day.
    #[test]
    fn set_date_time_0x00a35e80_sets_the_times_milliseconds_of_day() {
        assert_eq!(milliseconds_of_day(0, 0, 0, 0), 0);
        assert_eq!(milliseconds_of_day(1, 0, 0, 0), 300_000);
        assert_eq!(
            milliseconds_of_day(2, 3, 4, 5),
            2 * 300_000 + 3 * MINUTE_MS + 4 * SECOND_MS + 5
        );
        assert_eq!(milliseconds_of_day(2, 3, 4, 5), 784_005);
        assert_eq!(i64::from(milliseconds_of_day(1, 0, 0, 0)) * 24, DAY_MS);
        assert_eq!(timer_at_date(0, 1, 1, 2, 3, 4, 5), (0, 784_005));
        assert_eq!(timer_at_date(0, 1, 2, 0, 0, 0, 0), (1, 0));
    }

    /// `MillisecondsOfDay` (0x00A35C90): an hour above 23 counts as 23, a minute above 59 as 59, a second above 59 as 56 s,
    /// and the ms are added either way.
    #[test]
    fn set_date_time_0x00a35e80_counts_a_time_out_of_range_as_the_exe_does() {
        assert_eq!(milliseconds_of_day(24, 0, 0, 0), milliseconds_of_day(23, 0, 0, 0));
        assert_eq!(milliseconds_of_day(24, 0, 0, 0), 6_900_000);
        assert_eq!(milliseconds_of_day(0, 60, 0, 0), 59 * 60_000);
        assert_eq!(milliseconds_of_day(0, 0, 60, 0), 56_000);
        assert_eq!(milliseconds_of_day(0, 0, 59, 0), 59_000);
        assert_eq!(milliseconds_of_day(0, 0, 60, 7), 56_007);
        assert_eq!(milliseconds_of_day(0, 0, 1, -7), 993);
    }

    /// `SetDateTime` (0x00A35E80) passes the day and the milliseconds as they come: a time past the day's length runs into
    /// the next day, and a frozen timer let go reads the same.
    #[test]
    fn set_date_time_0x00a35e80_does_not_reduce_the_milliseconds_to_a_day() {
        assert_eq!(milliseconds_of_day(23, 59, 59, 0), 10_499_000);
        assert_eq!(timer_at_date(0, 1, 1, 23, 59, 59, 0), (1, 3_299_000));
        let mut w = World {
            now: 0.0,
            ..World::default()
        };
        w.set_held(true);
        w.set_date_time(0, 1, 1, 23, 59, 59, 0);
        w.set_held(false);
        assert_eq!(
            w.world_timer(),
            (1, 3_299_000),
            "set while frozen, let go at the date's time"
        );
    }

    /// The constructor (0x00A35F30) sets 1340, month 6, day 1, 23:59:56: day 450,380 and 10,496,000 ms, read as day
    /// 450,381 and 3,296,000 ms, less the machine's clock.
    #[test]
    fn set_date_time_0x00a35e80_from_the_constructor_starts_the_new_game_date() {
        assert_eq!(day_number(NEW_GAME_DATE.0, NEW_GAME_DATE.1, NEW_GAME_DATE.2), 450_380);
        let (hour, minute, second, ms) = NEW_GAME_TIME;
        assert_eq!(milliseconds_of_day(hour, minute, second, ms), 10_496_000);
        let mut w = World {
            now: 0.0,
            ..World::default()
        };
        world_timer(&mut w, 0);
        assert_eq!(w.world_timer(), (450_381, 3_296_000));
        world_timer(&mut w, 1_000_000);
        assert_eq!(w.world_timer(), (450_381, 3_295_000), "less the machine's clock");
    }

    /// The constructor (0x00A35F30) reads the date right after it is made, whatever the host's clock stands at: the
    /// running total it subtracts is the one it starts with (+0x28 from ITimer's +8, 0x00A35F8C), not a later one.
    #[test]
    fn world_timer_0x00a35f30_reads_the_date_whatever_the_hosts_clock_stands_at() {
        for now in [0.0, 10.0, 1_234.5] {
            let mut w = World {
                now,
                ..World::default()
            };
            world_timer(&mut w, 0);
            assert_eq!(w.world_timer(), (450_381, 3_296_000), "now {now}");
        }
    }

    /// The constructor (0x00A35F30) takes the clock off in whole milliseconds (`SetWorldTime` 0x00A35A80, `__alldiv` by
    /// 1,000): the microseconds below a millisecond are dropped, and a clock past a day takes days off.
    #[test]
    fn world_timer_0x00a35f30_takes_the_clock_off_in_whole_milliseconds() {
        let mut w = World {
            now: 0.0,
            ..World::default()
        };
        world_timer(&mut w, 999);
        assert_eq!(w.world_timer(), (450_381, 3_296_000), "under a millisecond");
        world_timer(&mut w, 1_999_999);
        assert_eq!(w.world_timer(), (450_381, 3_294_001));
        world_timer(&mut w, DAY_MS * TIMER_US_PER_MS);
        assert_eq!(w.world_timer(), (450_380, 3_296_000), "a day's clock, a day before");
        world_timer(&mut w, 3_296_001_000);
        assert_eq!(w.world_timer(), (450_380, DAY_MS as i32 - 1), "borrowing a day");
    }

    /// After the constructor (0x00A35F30) the timer counts on with the host's clock (`Advance` 0x00A35A10): the
    /// constructed reading plus the milliseconds run since.
    #[test]
    fn world_timer_0x00a35f30_runs_on_from_the_constructed_reading() {
        let mut w = World {
            now: 0.0,
            ..World::default()
        };
        world_timer(&mut w, 5_000_000);
        assert_eq!(w.world_timer(), (450_381, 3_291_000));
        w.now = 2.5;
        assert_eq!(w.world_timer(), (450_381, 3_293_500));
        w.now = 3_610.0;
        assert_eq!(w.world_timer(), (450_381, 6_901_000));
        w.now = 3_910.0;
        assert_eq!(w.world_timer(), (450_382, 1_000), "into the next day");
    }

    /// `WorldTimer::Load` (0x00A36010) sets the saved day (16701) and milliseconds (16702) through `SetWorldTime(day, ms,
    /// false)` (0x00A36054): the timer reads the saved pair at once, whatever the host's clock stands at.
    #[test]
    fn load_0x00a36010_reads_the_saved_pair_at_once() {
        for now in [0.0, 120.0, 987.654_3] {
            let mut w = World {
                now,
                ..World::default()
            };
            w.set_clocks(450_280, 5_610_030, 0.0);
            assert_eq!(w.world_timer(), (450_280, 5_610_030), "now {now}");
        }
    }

    /// `WorldTimer::Load` (0x00A36010) passes the milliseconds as read (0x00A36050): a day's worth or more carries into the
    /// day, a negative count borrows from the day before.
    #[test]
    fn load_0x00a36010_does_not_reduce_the_saved_milliseconds() {
        let mut w = World {
            now: 50.0,
            ..World::default()
        };
        w.set_clocks(450_280, DAY_MS as i32 + 7, 0.0);
        assert_eq!(w.world_timer(), (450_281, 7));
        w.set_clocks(450_280, -5, 0.0);
        assert_eq!(w.world_timer(), (450_279, DAY_MS as i32 - 5));
    }

    /// After `WorldTimer::Load` (0x00A36010) the timer runs on from the saved pair with the host's clock: N seconds later it
    /// reads the pair plus N x 1,000 ms.
    #[test]
    fn load_0x00a36010_runs_on_from_the_saved_pair() {
        let mut w = World {
            now: 120.0,
            ..World::default()
        };
        w.set_clocks(450_280, 5_610_030, 0.0);
        w.tick(123.0);
        assert_eq!(w.world_timer(), (450_280, 5_613_030));
        w.tick(130.5);
        assert_eq!(w.world_timer(), (450_280, 5_620_530));
    }

    /// The load runs under `UpdateGameLoad`'s `SetPaused(1)` (0x006C76F0), so `WorldTimer::Load` (0x00A36010) sets a frozen
    /// timer: the pair is kept as its reading (0x00A35AE0), its two `Advance`s add nothing, and the unpause at the load's end
    /// lets it go at the saved pair, from which it runs on.
    #[test]
    fn load_0x00a36010_under_the_loads_pause_keeps_the_pair_until_let_go() {
        let mut w = World {
            now: 100.0,
            ..World::default()
        };
        assert!(w.set_paused(true));
        w.set_clocks(450_280, 5_610_030, 0.0);
        assert_eq!(w.world_timer(), (450_280, 5_610_030));
        w.tick(160.0);
        assert_eq!(
            w.world_timer(),
            (450_280, 5_610_030),
            "the clock moved, the timer stood"
        );
        assert!(w.set_paused(false));
        assert_eq!(w.world_timer(), (450_280, 5_610_030), "let go at the saved pair");
        w.tick(161.0);
        assert_eq!(w.world_timer(), (450_280, 5_611_030));
    }

    /// What `WorldTimer::Save` (0x00A35FD0) writes is `WorldTime`, [`World::world_timer`]: right after
    /// `WorldTimer::Load` (0x00A36010) it is the pair loaded, and loaded again at another clock, the same pair again.
    #[test]
    fn load_0x00a36010_then_save_writes_the_pair_loaded() {
        let mut w = World {
            now: 40.0,
            ..World::default()
        };
        w.set_clocks(450_280, 5_610_030, 0.0);
        let saved = w.world_timer();
        assert_eq!(saved, (450_280, 5_610_030));
        let mut again = World {
            now: 900.0,
            ..World::default()
        };
        again.set_clocks(saved.0, saved.1, 0.0);
        assert_eq!(again.world_timer(), saved);
        again.tick(905.0);
        assert_eq!(
            again.world_timer(),
            (450_280, 5_615_030),
            "a later save, the clock run since"
        );
    }

    /// The constructor (0x00A35F30) leaves the timer unfrozen (+0x58 cleared at 0x00A35FAD): its reading moves with the
    /// clock, and a freeze afterwards stands it where it has come to.
    #[test]
    fn world_timer_0x00a35f30_starts_the_timer_unfrozen() {
        let mut w = World {
            now: 0.0,
            ..World::default()
        };
        world_timer(&mut w, 0);
        w.now = 1.0;
        assert_eq!(w.world_timer(), (450_381, 3_297_000), "not frozen at the date");
        w.set_held(true);
        w.now = 5.0;
        assert_eq!(w.world_timer(), (450_381, 3_297_000), "frozen where it came to");
        w.set_held(false);
        assert_eq!(w.world_timer(), (450_381, 3_297_000));
    }

    /// `SetDateTime` (0x00A35E80) counts an hour as the minutes per hour the constructor set: 24 hours make the day.
    #[test]
    fn set_minutes_per_hour_0x00a35e50_sets_the_hour_set_date_time_counts() {
        let midnight = date_time_ms(0, 1, 1, 0, 0, 0, 0);
        assert_eq!(date_time_ms(0, 1, 1, 1, 0, 0, 0) - midnight, 300_000);
        assert_eq!((date_time_ms(0, 1, 1, 1, 0, 0, 0) - midnight) * 24, DAY_MS);
        assert_eq!(date_time_ms(0, 1, 2, 0, 0, 0, 0) - midnight, DAY_MS);
    }

    /// The kinds of the events waiting, front first.
    fn kinds(w: &World) -> Vec<i32> {
        w.pending_events().iter().map(|(_, q)| q.event.kind).collect()
    }

    /// The due time of the waiting event of `kind`.
    fn due(w: &World, kind: i32) -> f64 {
        w.pending_events()
            .iter()
            .find(|(_, q)| q.event.kind == kind)
            .map(|(_, q)| q.at)
            .unwrap()
    }

    fn with_packages(list: &[&str]) -> World {
        let mut w = World::default();
        w.set_packages(list.iter().map(|p| (*p).to_owned()));
        w
    }

    /// `IsPackageLoaded` (0x005FBC10): an empty list answers false (0x005FBC68 / 0x005FBC8B to 0x005FBD27).
    #[test]
    fn is_package_loaded_0x005fbc10_empty_list_answers_false() {
        let w = World::default();
        assert!(!w.is_package_loaded("core_ep1"));
        assert!(!w.is_package_loaded(""));
    }

    /// An exact match answers true (0x005FBD12).
    #[test]
    fn is_package_loaded_0x005fbc10_exact_name_answers_true() {
        let w = with_packages(&["core_ep1"]);
        assert!(w.is_package_loaded("core_ep1"));
    }

    /// Both sides are lowercased (0x005FBC4D, 0x005FBCCE) before the compare: any ASCII case matches.
    #[test]
    fn is_package_loaded_0x005fbc10_ignores_ascii_case_on_both_sides() {
        let w = with_packages(&["Core_EP1"]);
        assert!(w.is_package_loaded("core_ep1"));
        assert!(w.is_package_loaded("CORE_ep1"));
        assert!(w.is_package_loaded("Core_EP1"));
    }

    /// `String::ToLowerAscii` (0x004C3970) folds A to Z alone: other letters differing in case do not match.
    #[test]
    fn is_package_loaded_0x005fbc10_folds_ascii_letters_only() {
        let w = with_packages(&["\u{c9}t\u{c9}"]);
        assert!(!w.is_package_loaded("\u{e9}t\u{e9}"));
        assert!(w.is_package_loaded("\u{c9}T\u{c9}"));
    }

    /// `operator==` (0x004C0DE0) compares the whole strings: no prefix, suffix or substring match.
    #[test]
    fn is_package_loaded_0x005fbc10_compares_whole_strings() {
        let w = with_packages(&["core_ep1"]);
        assert!(!w.is_package_loaded("core"));
        assert!(!w.is_package_loaded("ep1"));
        assert!(!w.is_package_loaded("core_ep1x"));
        assert!(!w.is_package_loaded("core_ep1 "));
        assert!(!w.is_package_loaded(""));
    }

    /// Every entry is tried in turn (0x005FBCF6 to 0x005FBCFC): a match at any place answers true.
    #[test]
    fn is_package_loaded_0x005fbc10_matches_any_entry() {
        let w = with_packages(&["alpha", "beta", "Gamma"]);
        assert!(w.is_package_loaded("alpha"));
        assert!(w.is_package_loaded("beta"));
        assert!(w.is_package_loaded("gamma"));
    }

    /// A name no entry equals answers false (0x005FBD27).
    #[test]
    fn is_package_loaded_0x005fbc10_no_match_answers_false() {
        let w = with_packages(&["alpha", "beta"]);
        assert!(!w.is_package_loaded("delta"));
    }

    /// `WorldTimer::AddTime` (0x00A35B90) answers -2 for milliseconds not below the day (`CMP EAX,ECX / JGE` at 0x00A35BA2,
    /// a signed compare with +0x4C), and `AddEventDeltaTime` then answers 0 with nothing queued (0x0064AD32). One below the
    /// day, and a negative count, pass.
    #[test]
    fn add_event_delta_time_0x0064ace0_refuses_a_day_of_milliseconds() {
        let mut w = World::default();
        let to = w.hero();
        assert!(!w.add_event_delta_time(to, 0, DAY_MS as i32, EventData::new(1), None));
        assert!(!w.add_event_delta_time(to, 3, DAY_MS as i32 + 1, EventData::new(2), None));
        assert_eq!(w.queue_len(), 0, "a refused event is not queued");
        assert!(w.add_event_delta_time(to, 0, DAY_MS as i32 - 1, EventData::new(3), None));
        assert!(w.add_event_delta_time(to, 0, -1, EventData::new(4), None));
        assert_eq!(w.queue_len(), 2);
    }

    /// The event is due the days and milliseconds after the world's time (`WorldTime` 0x00A35AF0, then AddTime's sum,
    /// 0x00A35BAD..0x00A35BB9, carrying a day where the milliseconds reach one).
    #[test]
    fn add_event_delta_time_0x0064ace0_is_due_the_delay_after_now() {
        let mut w = World::default();
        let to = w.hero();
        w.now = 10.0;
        w.add_event_delta_time(to, 1, 500, EventData::new(1), None);
        w.add_event_delta_time(to, 0, 0, EventData::new(2), None);
        w.add_event_delta_time(to, 0, -500, EventData::new(3), None);
        assert_eq!(due(&w, 1), 10.0 + f64::from(DAY_SECONDS) + 0.5);
        assert_eq!(due(&w, 2), 10.0);
        assert_eq!(due(&w, 3), 9.5);
    }

    /// A count of 0 (`TEST EDI,EDI / JBE` at 0x0064AD56) goes through `AddEventNow` (0x0064A630) whatever the days: behind
    /// every event of its time, so events due together come out in the order queued.
    #[test]
    fn add_event_delta_time_0x0064ace0_puts_no_milliseconds_behind_its_time() {
        let mut w = World::default();
        let to = w.hero();
        w.add_event_delta_time(to, 1, 0, EventData::new(1), None);
        w.add_event_delta_time(to, 1, 0, EventData::new(2), None);
        w.add_event_delta_time(to, 1, 0, EventData::new(3), None);
        w.add_event_delta_time(to, 0, 0, EventData::new(4), None);
        w.add_event_delta_time(to, 0, 0, EventData::new(5), None);
        assert_eq!(kinds(&w), [4, 5, 1, 2, 3]);
    }

    /// Any other count, a negative one included (JBE jumps on zero alone after TEST), goes through `AddEventLater`
    /// (0x0064A740): in front of every event of its time, so events due together come out newest first.
    #[test]
    fn add_event_delta_time_0x0064ace0_puts_other_milliseconds_before_its_time() {
        let mut w = World::default();
        let to = w.hero();
        w.now = 1.0;
        w.add_event_delta_time(to, 0, 500, EventData::new(1), None);
        w.add_event_delta_time(to, 0, 500, EventData::new(2), None);
        w.add_event_delta_time(to, 0, -100, EventData::new(3), None);
        w.add_event_delta_time(to, 0, -100, EventData::new(4), None);
        assert_eq!(kinds(&w), [4, 3, 2, 1]);
    }

    /// The two ends meet: an event queued with milliseconds goes in front of one queued with none for the same time, and
    /// one queued with none goes behind both (0x0064AD58 AddEventLater, 0x0064AD65 AddEventNow).
    #[test]
    fn add_event_delta_time_0x0064ace0_orders_both_ends_of_one_time() {
        let mut w = World::default();
        let to = w.hero();
        w.now = 1.0;
        w.add_event_delta_time(to, 0, 0, EventData::new(1), None);
        w.now = 0.5;
        w.add_event_delta_time(to, 0, 500, EventData::new(2), None);
        w.now = 1.0;
        w.add_event_delta_time(to, 0, 0, EventData::new(3), None);
        assert_eq!(kinds(&w), [2, 1, 3]);
    }

    /// The event is queued as given (AddEventLater writes the addressee, creator, kind and data to node +0xC..+0x18) and is
    /// delivered to the object it was queued to, whatever its target field, once due and not before.
    #[test]
    fn add_event_delta_time_0x0064ace0_delivers_the_event_as_given_to_its_object() {
        let mut w = World::default();
        let to = w.hero();
        let mut e = EventData::new(1001);
        e.creator = 7;
        e.target = 8;
        e.ints = vec![1, 2];
        assert!(w.add_event_delta_time(to, 0, 2000, e, Some("s".into())));
        assert!(w.next_due_to().is_none(), "not due yet");
        w.now = 2.0;
        let (at, q) = w.next_due_to().expect("due");
        assert_eq!(at, to);
        assert_eq!((q.event.kind, q.event.creator, q.event.target), (1001, 7, 8));
        assert_eq!(q.event.ints, [1, 2]);
        assert_eq!(q.script.as_deref(), Some("s"));
    }

    /// An event queued through AddEventDeltaTime, one due now included, is delivered only by `AIMaster::Update` (0x0064AF00),
    /// so it waits while the world is held and comes once it is let go.
    #[test]
    fn add_event_delta_time_0x0064ace0_waits_while_the_world_is_held() {
        let mut w = World::default();
        let to = w.hero();
        w.set_held(true);
        w.add_event_delta_time(to, 0, 0, EventData::new(1), None);
        assert!(w.next_due_to().is_none());
        w.set_held(false);
        assert_eq!(w.next_due_to().map(|(_, q)| q.event.kind), Some(1));
    }

    /// `WorldTimer::AddTime` (0x00A35B90): milliseconds one below the day pass its signed check (0x00A35BA2) whatever the
    /// days, and are due that long after now.
    #[test]
    fn add_time_0x00a35b90_accepts_a_day_less_one_millisecond() {
        let mut w = World::default();
        let to = w.hero();
        w.now = 2.0;
        assert!(w.add_event_delta_time(to, 0, DAY_MS as i32 - 1, EventData::new(1), None));
        assert!(w.add_event_delta_time(to, 4, DAY_MS as i32 - 1, EventData::new(2), None));
        assert_eq!(due(&w, 1), 2.0 + (DAY_MS - 1) as f64 / 1000.0);
        assert_eq!(due(&w, 2), 2.0 + (5 * DAY_MS - 1) as f64 / 1000.0);
    }

    /// `WorldTimer::AddTime` (0x00A35B90): a time of day plus milliseconds reaching a day carries a day and takes a day off
    /// the milliseconds (0x00A35BB6..0x00A35BB9): the event is due at the next day's remainder, the delay after now, and
    /// sits after an event due before midnight and before one due later the next day.
    #[test]
    fn add_time_0x00a35b90_carries_a_day_across_midnight() {
        let mut w = World::default();
        let to = w.hero();
        w.set_clocks(10, DAY_MS as i32 - 100, 0.0);
        w.add_event_delta_time(to, 0, 900, EventData::new(3), None);
        w.add_event_delta_time(to, 0, 50, EventData::new(1), None);
        w.add_event_delta_time(to, 0, 500, EventData::new(2), None);
        assert_eq!(kinds(&w), [1, 2, 3]);
        assert_eq!(w.timer_after(due(&w, 2) - w.now), (11, 400));
        assert_eq!(w.timer_after(due(&w, 1) - w.now), (10, DAY_MS as i32 - 50));
        assert_eq!(w.timer_after(due(&w, 3) - w.now), (11, 800));
        // Days and milliseconds both: one day and the carry.
        w.add_event_delta_time(to, 1, 500, EventData::new(4), None);
        assert_eq!(w.timer_after(due(&w, 4) - w.now), (12, 400));
    }

    /// `WorldTimer::AddTime` (0x00A35B90): a negative count passes the signed check (0x00A35BA2); with the time of day plus it
    /// still at or above 0 there is no carry (`JC` at 0x00A35BB4), so the event is due that far in the past and is the
    /// next delivered.
    #[test]
    fn add_time_0x00a35b90_a_negative_delay_within_the_day_is_due_in_the_past() {
        let mut w = World::default();
        let to = w.hero();
        w.now = 5.0;
        w.set_clocks(10, 1000, 0.0);
        assert!(w.add_event_delta_time(to, 0, -1000, EventData::new(1), None));
        assert_eq!(due(&w, 1), 4.0);
        assert_eq!(w.timer_after(due(&w, 1) - w.now), (10, 0));
        assert_eq!(w.next_due_to().map(|(_, q)| q.event.kind), Some(1));
    }

    /// An accepted event answers 1 (AddEventLater and AddEventNow return 1, passed back at 0x0064AD58/0x0064AD65).
    #[test]
    fn add_event_delta_time_0x0064ace0_answers_true_when_queued() {
        let mut w = World::default();
        let to = w.hero();
        assert!(w.add_event_delta_time(to, 0, 0, EventData::new(1), None));
        assert!(w.add_event_delta_time(to, 2, 10, EventData::new(2), None));
    }

    /// `ClientAIMaster::AddEventDeltaTime` (0x0064A230) has the AI master's rule, run on the one queue: a failed
    /// `AddTime` (milliseconds not below a day, -2) is tested at 0x0064A280 and answers 0 with nothing queued
    /// (0x0064A2C3), whatever the days, while the queue already there stays as it was.
    #[test]
    fn client_add_event_delta_time_0x0064a230_refuses_milliseconds_not_below_a_day() {
        let mut w = World::default();
        let to = w.hero();
        assert!(w.add_event_delta_time(to, 0, 100, EventData::new(1), None));
        assert!(!w.add_event_delta_time(to, 0, DAY_MS as i32, EventData::new(2), None));
        assert!(!w.add_event_delta_time(to, 2, DAY_MS as i32 + 5, EventData::new(3), None));
        assert!(!w.add_event_delta_time(to, -1, i32::MAX, EventData::new(4), None));
        assert_eq!(kinds(&w), [1]);
    }

    /// No milliseconds (`TEST EDI,EDI / JBE` at 0x0064A284/0x0064A2A6) go through `AddEventNow` (0x00649E40, CALL at
    /// 0x0064A2B5) whatever the days: behind each event already due at the same time, those queued with milliseconds
    /// included.
    #[test]
    fn client_add_event_delta_time_0x0064a230_no_milliseconds_go_behind_their_time() {
        let mut w = World::default();
        let to = w.hero();
        let day = f64::from(DAY_SECONDS);
        w.now = day - 1.0;
        w.add_event_delta_time(to, 0, 1000, EventData::new(1), None);
        w.now = 0.0;
        w.add_event_delta_time(to, 1, 0, EventData::new(2), None);
        w.add_event_delta_time(to, 1, 0, EventData::new(3), None);
        assert_eq!(kinds(&w), [1, 2, 3]);
        assert_eq!(due(&w, 2), day);
    }

    /// Any other count, a negative one included (JBE after TEST takes zero alone), goes through `AddEventLater`
    /// (0x00649FA0, CALL at 0x0064A2A8): in front of each event already due at the same time.
    #[test]
    fn client_add_event_delta_time_0x0064a230_other_milliseconds_go_before_their_time() {
        let mut w = World::default();
        let to = w.hero();
        w.now = 3.0;
        w.add_event_delta_time(to, 0, 0, EventData::new(1), None);
        w.now = 2.0;
        w.add_event_delta_time(to, 0, 1000, EventData::new(2), None);
        w.now = 4.0;
        w.add_event_delta_time(to, 0, -1000, EventData::new(3), None);
        assert_eq!(kinds(&w), [3, 2, 1]);
        assert_eq!(due(&w, 3), 3.0);
    }

    /// The event is due the world's time (`WorldTime` 0x00A35AF0, CALL at 0x0064A24D) plus the days and milliseconds, as
    /// `AddTime` (0x00A35B90, CALL at 0x0064A27B) sums them, carrying a day where the time of day reaches one.
    #[test]
    fn client_add_event_delta_time_0x0064a230_is_due_the_delay_after_now() {
        let mut w = World::default();
        let to = w.hero();
        w.set_clocks(3, DAY_MS as i32 - 200, 0.0);
        w.add_event_delta_time(to, 2, 700, EventData::new(1), None);
        w.add_event_delta_time(to, 0, 100, EventData::new(2), None);
        assert_eq!(w.timer_after(due(&w, 1) - w.now), (6, 500));
        assert_eq!(w.timer_after(due(&w, 2) - w.now), (3, DAY_MS as i32 - 100));
        assert_eq!(due(&w, 1), w.now + (2 * DAY_MS + 700) as f64 / 1000.0);
    }

    /// `AIMaster::AddEventNow` (0x0064A630) walks the list from the front (`GetFrontNode` 0x00A3BB80, `StepForward`
    /// 0x00A3BB90) and puts the new event before the first node `CompareTimes` (0x00A35BE0) finds strictly later (answer 1
    /// at 0x0064A6EC, `InsertBefore` at 0x0064A6F9): in a list a save left out of order, the first later one from the
    /// front, with an earlier one behind it passed by.
    #[test]
    fn add_event_now_0x0064a630_goes_before_the_first_later_node_from_the_front() {
        let mut w = World::default();
        let to = w.hero();
        w.queue_restored(to, restored(1, 2.0));
        w.queue_restored(to, restored(2, 6.0));
        w.queue_restored(to, restored(3, 1.0));
        w.queue_restored(to, restored(4, 8.0));
        w.now = 4.0;
        assert!(w.add_event_delta_time(to, 0, 0, EventData::new(5), None));
        assert_eq!(kinds(&w), [1, 5, 2, 3, 4]);
    }

    /// A node due at the new event's time is not later (`CompareTimes` answers 0, `JNZ` 0x0064A6F1 to the step at
    /// 0x0064A70A): the walk goes on past every one due with it, an `AddEventLater` one included, so events due together
    /// come out oldest first.
    #[test]
    fn add_event_now_0x0064a630_goes_behind_the_events_due_with_it() {
        let mut w = World::default();
        let to = w.hero();
        w.now = 1.0;
        w.add_event_delta_time(to, 0, 1000, EventData::new(1), None);
        w.now = 2.0;
        w.add_event_delta_time(to, 0, 0, EventData::new(2), None);
        w.now = 1.5;
        w.add_event_delta_time(to, 0, 500, EventData::new(3), None);
        w.now = 3.0;
        w.add_event_delta_time(to, 0, 0, EventData::new(4), None);
        w.now = 2.0;
        w.add_event_delta_time(to, 0, 0, EventData::new(5), None);
        assert_eq!(kinds(&w), [3, 1, 2, 5, 4]);
    }

    /// With no node later, an empty list (`JZ` at 0x0064A6C0) or a walk to the end with none found (0x0064A717), the new
    /// event is appended (`PushBack` 0x0064A590 at 0x0064A71E), behind earlier ones out of order too.
    #[test]
    fn add_event_now_0x0064a630_appends_where_no_node_is_later() {
        let mut w = World::default();
        let to = w.hero();
        w.now = 7.0;
        assert!(w.add_event_delta_time(to, 0, 0, EventData::new(1), None));
        assert_eq!(kinds(&w), [1]);
        w.queue_restored(to, restored(2, 6.0));
        w.queue_restored(to, restored(3, 2.0));
        assert!(w.add_event_delta_time(to, 0, 0, EventData::new(4), None));
        assert_eq!(kinds(&w), [1, 2, 3, 4]);
    }

    /// The node holds the event as given (due time +4/+8, creator +0xC, target +0x10, kind +0x14, data +0x18, written at
    /// 0x0064A68E..0x0064A6B2) and the call answers 1 (0x0064A723), passed back by `AddEventDeltaTime` as true.
    #[test]
    fn add_event_now_0x0064a630_queues_the_event_as_given_and_answers_1() {
        let mut w = World::default();
        let to = w.hero();
        w.now = 3.0;
        let mut e = EventData::new(1002);
        e.creator = 5;
        e.target = 6;
        e.ints = vec![9];
        assert!(w.add_event_delta_time(to, 0, 0, e, Some("t".into())));
        let pending = w.pending_events();
        let (at, q) = pending[0];
        assert_eq!(at, to);
        assert_eq!(q.at, 3.0);
        assert_eq!((q.event.kind, q.event.creator, q.event.target), (1002, 5, 6));
        assert_eq!(q.event.ints, [9]);
        assert_eq!(q.script.as_deref(), Some("t"));
    }

    /// `AIMaster::AddEventLater` (0x0064A740) walks the list from the back (`GetBackNode` 0x0064A600, `StepBack`
    /// 0x0064A5F0) and puts the new event right after the first node `CompareTimes` (0x00A35BE0) finds strictly earlier
    /// (answer -1 at 0x0064A7FC, `InsertAfter` at 0x0064A809): in a list a save left out of order, the first earlier one
    /// from the back, with a later one before it passed by.
    #[test]
    fn add_event_later_0x0064a740_goes_after_the_first_earlier_node_from_the_back() {
        let mut w = World::default();
        let to = w.hero();
        w.queue_restored(to, restored(1, 7.0));
        w.queue_restored(to, restored(2, 1.0));
        w.queue_restored(to, restored(3, 6.0));
        w.queue_restored(to, restored(4, 9.0));
        w.now = 3.0;
        assert!(w.add_event_delta_time(to, 0, 1000, EventData::new(5), None));
        assert_eq!(kinds(&w), [1, 2, 5, 3, 4]);
    }

    /// A node due at the new event's time is not earlier (`CompareTimes` answers 0, `JNZ` 0x0064A801 to the step at
    /// 0x0064A81A): the walk goes on past every one due with it, an `AddEventNow` one included, so events due together
    /// come out newest first, behind the earlier ones.
    #[test]
    fn add_event_later_0x0064a740_goes_in_front_of_the_events_due_with_it() {
        let mut w = World::default();
        let to = w.hero();
        w.now = 1.0;
        w.add_event_delta_time(to, 0, 0, EventData::new(1), None);
        w.now = 2.0;
        w.add_event_delta_time(to, 0, 0, EventData::new(2), None);
        w.now = 1.0;
        w.add_event_delta_time(to, 0, 1000, EventData::new(3), None);
        w.add_event_delta_time(to, 0, 1000, EventData::new(4), None);
        w.now = 3.0;
        w.add_event_delta_time(to, 0, 0, EventData::new(5), None);
        assert_eq!(kinds(&w), [1, 4, 3, 2, 5]);
    }

    /// With no node earlier, an empty list (`JZ` at 0x0064A7D0) or a walk to the front with none found (0x0064A827), the
    /// new event goes at the front (`PushFront` 0x0064A580 at 0x0064A82E), before later ones out of order too.
    #[test]
    fn add_event_later_0x0064a740_goes_to_the_front_where_no_node_is_earlier() {
        let mut w = World::default();
        let to = w.hero();
        assert!(w.add_event_delta_time(to, 0, 500, EventData::new(1), None));
        assert_eq!(kinds(&w), [1]);
        w.queue_restored(to, restored(2, 4.0));
        w.queue_restored(to, restored(3, 8.0));
        assert!(w.add_event_delta_time(to, 0, 200, EventData::new(4), None));
        assert_eq!(kinds(&w), [4, 1, 2, 3]);
    }

    /// The node holds the event as given (due time +4/+8, creator +0xC, target +0x10, kind +0x14, data +0x18, written at
    /// 0x0064A79E..0x0064A7C2) and the call answers 1 (0x0064A833), passed back by `AddEventDeltaTime` as true.
    #[test]
    fn add_event_later_0x0064a740_queues_the_event_as_given_and_answers_1() {
        let mut w = World::default();
        let to = w.hero();
        w.now = 3.0;
        let mut e = EventData::new(1003);
        e.creator = 11;
        e.target = 12;
        e.ints = vec![4, 5];
        assert!(w.add_event_delta_time(to, 0, 2000, e, Some("u".into())));
        let pending = w.pending_events();
        let (at, q) = pending[0];
        assert_eq!(at, to);
        assert_eq!(q.at, 5.0);
        assert_eq!((q.event.kind, q.event.creator, q.event.target), (1003, 11, 12));
        assert_eq!(q.event.ints, [4, 5]);
        assert_eq!(q.script.as_deref(), Some("u"));
    }

    /// A save's script-event record (id 24) queued to `to` due `at`, with an int of data.
    fn location_event(w: &mut World, to: u32, at: f64) {
        let mut event = EventData::new(1004);
        event.ints = vec![3];
        w.restore_location_event(
            to,
            Queued {
                at,
                event,
                script: None,
            },
        );
    }

    /// `AIMaster::WriteEventQueue` (0x0064A9D0) writes every queued event, whatever its id, one record each (the list
    /// resized to `GetCount`, 0x0064AA11, and the loop to the last node, 0x0064AAB5): a script's, a plain one of a kept
    /// id, a 24 and a pending destroy all at once; an empty queue writes none (0x0064AA2D).
    #[test]
    fn write_event_queue_0x0064a9d0_writes_every_event_whatever_its_id() {
        let mut w = World::default();
        assert!(w.write_event_queue().is_empty());
        let to = w.hero();
        assert!(w.add_event_delta_time(to, 0, 0, EventData::new(1001), None));
        assert!(w.restore_plain_event(SAVED_PLAIN_EVENTS[0], to, to, 1.0));
        location_event(&mut w, to, 2.0);
        assert!(w.restore_plain_event(destroy::DESTROY_EVENT, to, to, 3.0));
        assert!(w.restore_plain_event(SAVED_PLAIN_EVENTS[0], to, to, 4.0));
        let mut ids: Vec<i32> = w.write_event_queue().iter().map(|e| e.id).collect();
        assert_eq!(ids.len(), 5, "one record an event, two of one id included");
        ids.sort_unstable();
        let mut all = [
            SCRIPT_EVENT,
            SAVED_PLAIN_EVENTS[0],
            LOCATION_EVENT,
            destroy::DESTROY_EVENT,
            SAVED_PLAIN_EVENTS[0],
        ];
        all.sort_unstable();
        assert_eq!(ids, all);
    }

    /// The records are in the list's order from the front (`GetFrontNode` 0x00A3BB80 at 0x0064AA22, `StepForward`
    /// 0x00A3BB90 at 0x0064AAA7): a queue read back out of time order is written as it stands, not sorted, and an event
    /// queued since sits where the queue put it.
    #[test]
    fn write_event_queue_0x0064a9d0_writes_in_the_lists_order_from_the_front() {
        let mut w = World::default();
        let to = w.hero();
        assert!(w.restore_plain_event(SAVED_PLAIN_EVENTS[0], to, to, 9.0));
        location_event(&mut w, to, 4.0);
        assert!(w.restore_plain_event(destroy::DESTROY_EVENT, to, to, 1.0));
        assert!(w.add_event_delta_time(to, 0, 500, EventData::new(1001), None));
        let ids: Vec<i32> = w.write_event_queue().iter().map(|e| e.id).collect();
        assert_eq!(
            ids,
            [
                SCRIPT_EVENT,
                SAVED_PLAIN_EVENTS[0],
                LOCATION_EVENT,
                destroy::DESTROY_EVENT
            ]
        );
    }

    /// Each record's template is the event's id's (`CAIEvent::GetSaveStructType` 0x0079BDF0, CALL at 0x0064AA5F): the script
    /// one for id 10 alone, the base one for every other, 24 with its data included.
    #[test]
    fn write_event_queue_0x0064a9d0_takes_the_script_template_for_id_10_alone() {
        let mut w = World::default();
        let to = w.hero();
        assert!(w.add_event_delta_time(to, 0, 0, EventData::new(1001), None));
        assert!(w.restore_plain_event(SAVED_PLAIN_EVENTS[1], to, to, 2.0));
        location_event(&mut w, to, 3.0);
        let written: Vec<(i32, bool)> = w
            .write_event_queue()
            .iter()
            .map(|e| (e.id, e.script_template))
            .collect();
        assert_eq!(
            written,
            [
                (SCRIPT_EVENT, true),
                (SAVED_PLAIN_EVENTS[1], false),
                (LOCATION_EVENT, false)
            ]
        );
    }

    /// Each record holds the node's due day and milliseconds as they stand (`WriteBaseToSave` 0x0079BE40, fields 0x40F7 and
    /// 0x40F8): one already due and not delivered keeps its past time, one days on its day.
    #[test]
    fn write_event_queue_0x0064a9d0_writes_the_due_time_as_it_stands() {
        let mut w = World::default();
        let to = w.hero();
        w.set_clocks(3, 1000, 0.0);
        assert!(w.restore_plain_event(SAVED_PLAIN_EVENTS[0], to, to, w.now - 0.5));
        assert!(w.add_event_delta_time(to, 2, 250, EventData::new(1001), None));
        let times: Vec<(i32, i32)> = w.write_event_queue().iter().map(|e| (e.day, e.time)).collect();
        assert_eq!(times, [(3, 500), (5, 1250)]);
    }

    /// A save's record as `CAIEvent::ReadFromSave` (0x0079C0C0) reads it, for `World::load`'s tests.
    fn read_event(day: i32, time: i32, caller: u32, target: u32, id: i32, data: Option<ReadScriptEvent>) -> ReadEvent {
        ReadEvent {
            day,
            time,
            caller,
            target,
            id,
            data,
        }
    }

    /// A script event's struct (field 0x410A): type 81 from 7 to 9, its script and a float.
    fn script_struct() -> ReadScriptEvent {
        let mut event = EventData::new(81);
        event.creator = 7;
        event.target = 9;
        event.floats = vec![1.5];
        ReadScriptEvent {
            event,
            script: Some("gen00pt_test".into()),
        }
    }

    /// `AIMaster::Load` (0x0064AAD0) reads the list element by element in file order and `PushBack`s each event it keeps
    /// (0x0064ABD9): a file out of time order stays as it is, behind whatever the queue already held, earlier or not.
    #[test]
    fn load_0x0064aad0_appends_each_record_in_file_order() {
        let mut w = World::default();
        let to = w.hero();
        w.set_clocks(3, 1000, 0.0);
        assert!(w.add_event_delta_time(to, 0, 20_000, EventData::new(1001), None));
        let id = SAVED_PLAIN_EVENTS[0];
        let kept = w.load([
            read_event(3, 9000, to, to, id, None),
            read_event(3, 2000, to, to, id, None),
            read_event(3, 5000, to, to, id, None),
        ]);
        assert_eq!(kept, 3);
        let times: Vec<(i32, i32)> = w.write_event_queue().iter().map(|e| (e.day, e.time)).collect();
        assert_eq!(times, [(3, 21_000), (3, 9000), (3, 2000), (3, 5000)]);
    }

    /// A plain id (`ReadFromSave`'s cases 6, 7, 0xB, 0xC, 0xD, 0x10 and 0x1B at 0x0079C0F0) is read as its five base fields
    /// (`ReadBaseFromSave` 0x0079BF60) whatever else the record holds: the next save writes it back with its caller, its
    /// object and its id, as a base record without data.
    #[test]
    fn load_0x0064aad0_keeps_a_plain_id_as_its_five_fields() {
        for id in SAVED_PLAIN_EVENTS {
            let mut w = World::default();
            w.set_clocks(3, 1000, 0.0);
            assert_eq!(
                w.load([read_event(3, 4000, 5, 6, id, Some(script_struct()))]),
                1,
                "id {id}"
            );
            let written = w.write_event_queue();
            assert_eq!(written.len(), 1);
            let e = written[0];
            assert_eq!((e.day, e.time, e.caller, e.target, e.id), (3, 4000, 5, 6, id));
            assert!(!e.script_template);
            assert!(e.data.is_none(), "id {id}: no data kept");
            let pending = w.pending_events();
            assert_eq!(pending[0].0, 6);
            assert_eq!(pending[0].1.event.plain, Some(id));
            assert!(pending[0].1.script.is_none());
        }
    }

    /// Ids 10 and 0x18 are read with their script event (`ReadFromSaveWithData` 0x0079C000, field 0x410A): its type,
    /// creator, target, script and data, delivered to the record's object. 10 is a script event; 0x18 the creature
    /// handler's own, written back with its data.
    #[test]
    fn load_0x0064aad0_keeps_ids_10_and_24_with_their_script_event() {
        let mut w = World::default();
        w.set_clocks(3, 1000, 0.0);
        let kept = w.load([
            read_event(3, 2000, 7, 4, SCRIPT_EVENT, Some(script_struct())),
            read_event(3, 3000, 7, 4, LOCATION_EVENT, Some(script_struct())),
        ]);
        assert_eq!(kept, 2);
        let pending = w.pending_events();
        assert_eq!(pending.len(), 2);
        for (i, plain) in [(0, None), (1, Some(LOCATION_EVENT))] {
            let (to, q) = pending[i];
            assert_eq!(to, 4);
            assert_eq!(q.event.plain, plain);
            assert_eq!((q.event.kind, q.event.creator, q.event.target), (81, 7, 9));
            assert_eq!(q.event.floats, vec![1.5]);
            assert_eq!(q.script.as_deref(), Some("gen00pt_test"));
        }
        let written: Vec<(i32, bool, bool)> = w
            .write_event_queue()
            .iter()
            .map(|e| (e.id, e.script_template, e.data.is_some()))
            .collect();
        assert_eq!(written, [(SCRIPT_EVENT, true, true), (LOCATION_EVENT, false, true)]);
    }

    /// Ids 10 and 0x18 are kept even without a script struct: `ReadBaseFromSave` and `CScriptEvent::ReadFromSave`
    /// (0x0069CDC0) both answer true, so the event is the constructor's (`CScriptEvent::CScriptEvent` 0x0069BAC0): type 0, no
    /// creator, no script, no data, for the record's object.
    #[test]
    fn load_0x0064aad0_keeps_ids_10_and_24_without_a_struct_as_the_constructors_event() {
        for id in SAVED_DATA_EVENTS {
            let mut w = World::default();
            w.set_clocks(3, 1000, 0.0);
            assert_eq!(w.load([read_event(3, 2000, 7, 4, id, None)]), 1, "id {id}");
            let pending = w.pending_events();
            let (to, q) = pending[0];
            assert_eq!(to, 4);
            assert_eq!(q.event.kind, 0);
            assert_eq!(q.event.creator, crate::scripting::value::OBJECT_INVALID);
            assert!(q.event.ints.is_empty() && q.event.floats.is_empty() && q.event.objects.is_empty());
            assert!(q.script.is_none());
            assert_eq!(w.write_event_queue()[0].id, id);
        }
    }

    /// `CAIEvent::ReadFromSaveWithData` (0x0079C000) answers `ReadBaseFromSave` AND `CScriptEvent::ReadFromSave`
    /// (`AND EDI, EAX` at 0x0079C07F), both of which always answer true (0x0079BFE8, 0x0069CF6B): every record of id 10 or
    /// 0x18 is kept with its event, whatever its fields, with or without its struct.
    #[test]
    fn read_from_save_with_data_0x0079c000_always_keeps_the_record() {
        let invalid = crate::scripting::value::OBJECT_INVALID;
        for id in SAVED_DATA_EVENTS {
            let mut w = World::default();
            w.set_clocks(3, 1000, 0.0);
            let kept = w.load([
                read_event(0, 0, invalid, invalid, id, Some(script_struct())),
                read_event(-1, -5, 0, 0, id, None),
                read_event(3, 2000, 7, 4, id, Some(script_struct())),
            ]);
            assert_eq!(kept, 3, "id {id}");
            assert_eq!(w.queue_len(), 3);
            assert!(w.write_event_queue().iter().all(|e| e.id == id && e.data.is_some()));
        }
    }

    /// `CAIEvent::ReadFromSaveWithData` (0x0079C000) reads the base fields first (`ReadBaseFromSave` 0x0079BF60, CALL at
    /// 0x0079C02E): the event with its data is queued for the record's object at the record's due day and milliseconds,
    /// and the next save writes both back as read, beside the event's own data.
    #[test]
    fn read_from_save_with_data_0x0079c000_queues_the_event_for_the_records_object_at_its_time() {
        for id in SAVED_DATA_EVENTS {
            let mut w = World {
                now: 10.0,
                ..World::default()
            };
            w.set_clocks(3, 1000, 0.0);
            assert_eq!(w.load([read_event(3, 2500, 7, 42, id, Some(script_struct()))]), 1);
            let pending = w.pending_events();
            let (to, q) = pending[0];
            assert_eq!(to, 42, "id {id}");
            assert_eq!(q.at, 11.5);
            assert_eq!(q.event.kind, 81);
            let written = w.write_event_queue();
            assert_eq!((written[0].day, written[0].time, written[0].target), (3, 2500, 42));
            assert!(written[0].data.is_some());
        }
    }

    /// `CAIEvent::ReadFromSave` (0x0079C0C0) answers false for every id outside its switch's cases (the bounds check at
    /// 0x0079C0E4 and the table's default both reach 0x0079C112 with ESI = 0): the ids between the cases, those below 6
    /// (0, a missing 0x40FB field's default at 0x0079C0D8, included) and those above 0x1B are deleted, with or without a
    /// struct.
    #[test]
    fn read_from_save_0x0079c0c0_deletes_every_id_outside_its_cases() {
        let ids = (-3..=0x30).chain([i32::MIN, i32::MAX]);
        for id in ids.filter(|id| !SAVED_PLAIN_EVENTS.contains(id) && !SAVED_DATA_EVENTS.contains(id)) {
            let mut w = World::default();
            w.set_clocks(3, 1000, 0.0);
            let kept = w.load([
                read_event(3, 2000, 1, 2, id, None),
                read_event(3, 2000, 1, 2, id, Some(script_struct())),
            ]);
            assert_eq!(kept, 0, "id {id}");
            assert_eq!(w.queue_len(), 0, "id {id}");
            assert!(w.write_event_queue().is_empty());
        }
    }

    /// `CAIEvent::ReadFromSave` (0x0079C0C0) reads a record by its id alone: a plain id goes to `ReadBaseFromSave`
    /// (0x0079C0FA), which ignores the struct the record holds, so it is kept with no data; a data id goes to
    /// `ReadFromSaveWithData` (0x0079C10B), which reads the struct field, there or not, so it is kept with its event.
    #[test]
    fn read_from_save_0x0079c0c0_the_id_alone_decides_how_a_record_is_read() {
        let mut w = World::default();
        w.set_clocks(3, 1000, 0.0);
        let plain = SAVED_PLAIN_EVENTS[0];
        let kept = w.load([
            read_event(3, 2000, 1, 2, plain, Some(script_struct())),
            read_event(3, 2000, 1, 2, SCRIPT_EVENT, None),
            read_event(3, 2000, 1, 2, LOCATION_EVENT, Some(script_struct())),
        ]);
        assert_eq!(kept, 3);
        let written: Vec<(i32, bool)> = w.write_event_queue().iter().map(|e| (e.id, e.data.is_some())).collect();
        assert_eq!(written, [(plain, false), (SCRIPT_EVENT, true), (LOCATION_EVENT, true)]);
        let pending = w.pending_events();
        assert_eq!(pending[0].1.event.plain, Some(plain));
        assert!(pending[0].1.script.is_none() && pending[0].1.event.floats.is_empty());
        assert_eq!(pending[1].1.event.kind, 0);
        assert_eq!(pending[2].1.event.kind, 81);
    }

    /// Any other id is deleted (`ReadFromSave` answers false; slot 0 called at 0x0064ABCD): not queued, so the next save
    /// does not write it, and the records after it are still read.
    #[test]
    fn load_0x0064aad0_deletes_any_other_id_and_reads_on() {
        let mut w = World::default();
        w.set_clocks(3, 1000, 0.0);
        let kept = w.load([
            read_event(3, 2000, 1, 2, 99, Some(script_struct())),
            read_event(3, 2000, 1, 2, 0, None),
            read_event(3, 3000, 1, 2, SAVED_PLAIN_EVENTS[1], None),
            read_event(3, 4000, 1, 2, 1, None),
            read_event(3, 5000, 1, 2, SCRIPT_EVENT, Some(script_struct())),
        ]);
        assert_eq!(kept, 2);
        let ids: Vec<i32> = w.write_event_queue().iter().map(|e| e.id).collect();
        assert_eq!(ids, [SAVED_PLAIN_EVENTS[1], SCRIPT_EVENT]);
    }

    /// The due day and milliseconds are read raw (`ReadBaseFromSave` 0x0079BF60, fields 0x40F7 and 0x40F8) against the
    /// world timer the load set: one already past when saved keeps its own moment, not the load's, and the next save
    /// writes it as read; one days on is due that far on.
    #[test]
    fn load_0x0064aad0_keeps_each_due_time_as_read_a_past_one_included() {
        let mut w = World::default();
        let to = w.hero();
        w.now = 50.0;
        w.set_clocks(3, 1000, 0.0);
        let id = SAVED_PLAIN_EVENTS[0];
        w.load([
            read_event(3, 500, to, to, id, None),
            read_event(2, 0, to, to, id, None),
            read_event(5, 1250, to, to, id, None),
        ]);
        let times: Vec<(i32, i32)> = w.write_event_queue().iter().map(|e| (e.day, e.time)).collect();
        assert_eq!(times, [(3, 500), (2, 0), (5, 1250)]);
        let at: Vec<f64> = w.pending_events().iter().map(|(_, q)| q.at).collect();
        assert_eq!(at[0], 49.5);
        assert!(at[1] < at[0], "a day earlier");
        assert!((at[2] - (50.0 + (2 * DAY_MS + 250) as f64 / 1000.0)).abs() < 1e-6);
    }

    /// `CAIEvent::ReadBaseFromSave` (0x0079BF60) reads the day (0x40F7) and milliseconds (0x40F8) raw: a record due before
    /// the load's timer keeps its own moment, and the next save writes both back as read.
    #[test]
    fn read_base_from_save_0x0079bf60_keeps_the_day_and_milliseconds_raw() {
        let mut w = World::default();
        let to = w.hero();
        w.now = 100.0;
        w.set_clocks(4, 3000, 0.0);
        let id = SAVED_PLAIN_EVENTS[1];
        assert_eq!(
            w.load([
                read_event(1, 7, to, to, id, None),
                read_event(4, 2500, to, to, id, None)
            ]),
            2
        );
        let times: Vec<(i32, i32)> = w.write_event_queue().iter().map(|e| (e.day, e.time)).collect();
        assert_eq!(times, [(1, 7), (4, 2500)]);
        let at: Vec<f64> = w.pending_events().iter().map(|(_, q)| q.at).collect();
        assert_eq!(at[1], 99.5);
        assert!((at[0] - (100.0 - (3 * DAY_MS + 2993) as f64 / 1000.0)).abs() < 1e-6);
    }

    /// `CAIEvent::ReadBaseFromSave` (0x0079BF60) keeps the caller (0x40F9, +0xC) as read: the next save writes it back.
    #[test]
    fn read_base_from_save_0x0079bf60_keeps_the_caller() {
        for id in SAVED_PLAIN_EVENTS {
            let mut w = World::default();
            w.set_clocks(3, 1000, 0.0);
            assert_eq!(w.load([read_event(3, 2000, 41, 42, id, None)]), 1);
            assert_eq!(w.write_event_queue()[0].caller, 41, "id {id}");
            assert_eq!(w.pending_events()[0].1.event.creator, 41);
        }
    }

    /// `CAIEvent::ReadBaseFromSave` (0x0079BF60) keeps the target (0x40FA, +0x10) as read: the event is queued for that
    /// object, whether a plain record or one with its script event, and the next save writes it back.
    #[test]
    fn read_base_from_save_0x0079bf60_keeps_the_target() {
        let mut w = World::default();
        w.set_clocks(3, 1000, 0.0);
        let kept = w.load([
            read_event(3, 2000, 41, 42, SAVED_PLAIN_EVENTS[0], None),
            read_event(3, 3000, 41, 43, SCRIPT_EVENT, Some(script_struct())),
        ]);
        assert_eq!(kept, 2);
        let to: Vec<u32> = w.pending_events().iter().map(|(to, _)| *to).collect();
        assert_eq!(to, [42, 43]);
        let written: Vec<u32> = w.write_event_queue().iter().map(|e| e.target).collect();
        assert_eq!(written, [42, 43]);
    }

    /// `CAIEvent::ReadBaseFromSave` (0x0079BF60) keeps the id (0x40FB, +0x14) as read: the next save writes each kept id
    /// back unchanged.
    #[test]
    fn read_base_from_save_0x0079bf60_keeps_the_id() {
        let mut w = World::default();
        w.set_clocks(3, 1000, 0.0);
        let ids: Vec<i32> = SAVED_PLAIN_EVENTS
            .iter()
            .chain(SAVED_DATA_EVENTS.iter())
            .copied()
            .collect();
        let records: Vec<ReadEvent> = ids.iter().map(|&id| read_event(3, 2000, 1, 2, id, None)).collect();
        assert_eq!(w.load(records), ids.len());
        let written: Vec<i32> = w.write_event_queue().iter().map(|e| e.id).collect();
        assert_eq!(written, ids);
    }

    /// `CAIEvent::ReadBaseFromSave` (0x0079BF60) always answers true (`MOV EAX, 0x1` at 0x0079BFE8): every record
    /// `ReadFromSave` sends to it is kept, whatever its day, time, caller or target, an invalid object included.
    #[test]
    fn read_base_from_save_0x0079bf60_always_keeps_the_record() {
        let invalid = crate::scripting::value::OBJECT_INVALID;
        for id in SAVED_PLAIN_EVENTS.iter().chain(SAVED_DATA_EVENTS.iter()).copied() {
            let mut w = World::default();
            w.set_clocks(3, 1000, 0.0);
            assert_eq!(
                w.load([
                    read_event(0, 0, invalid, invalid, id, None),
                    read_event(-1, -5, 0, 0, id, None)
                ]),
                2,
                "id {id}"
            );
            assert_eq!(w.queue_len(), 2);
        }
    }

    /// The load reads an empty list without failing (0x0064AB35 skips the loop, and it returns true at 0x0064ABEB): nothing
    /// is queued and what the queue held stays.
    #[test]
    fn load_0x0064aad0_reads_an_empty_list_and_answers_the_kept_count() {
        let mut w = World::default();
        let to = w.hero();
        assert!(w.add_event_delta_time(to, 0, 500, EventData::new(1001), None));
        assert_eq!(w.load(Vec::<ReadEvent>::new()), 0);
        assert_eq!(w.queue_len(), 1);
        assert_eq!(w.load([read_event(0, 0, to, to, 99, None)]), 0);
        assert_eq!(w.queue_len(), 1);
    }

    /// `CAIEvent::ReadBaseFromSave` (0x0079BF60) reads the caller (field 0x40F9) into the node's +0xC for every id it reads,
    /// the script events' with the rest (`ReadFromSaveWithData` 0x0079C000 calls it first), and `WriteBaseToSave`
    /// (0x0079BE40) writes +0xC back: a script event read with a caller that is not its creator is written with that caller.
    #[test]
    fn read_base_from_save_0x0079bf60_keeps_the_caller_of_a_script_event() {
        let mut w = World::default();
        let to = w.hero();
        w.set_clocks(3, 0, 0.0);
        let record = script_struct();
        let creator = record.event.creator;
        let caller = creator + 34;
        assert_eq!(w.load([read_event(3, 9000, caller, to, SCRIPT_EVENT, Some(record))]), 1);
        let written = w.write_event_queue();
        assert_eq!(written[0].caller, caller, "the caller read, not the creator");
        assert_eq!(written[0].data.unwrap().event.creator, creator);
    }

    /// Events read back out of time order are walked as they stand by the next queued one (`AddEventLater` 0x0064A740 from
    /// the back, stopping after the first strictly earlier): one due between them goes behind the last read, not into a
    /// sorted place.
    #[test]
    fn load_0x0064aad0_leaves_the_order_add_event_later_walks() {
        let mut w = World::default();
        let to = w.hero();
        w.set_clocks(3, 0, 0.0);
        let id = SAVED_PLAIN_EVENTS[0];
        w.load([
            read_event(3, 9000, to, to, id, None),
            read_event(3, 2000, to, to, id, None),
        ]);
        assert!(w.add_event_delta_time(to, 0, 5000, EventData::new(1001), None));
        let times: Vec<(i32, i32)> = w.write_event_queue().iter().map(|e| (e.day, e.time)).collect();
        assert_eq!(times, [(3, 9000), (3, 2000), (3, 5000)]);
    }

    /// Each record holds the object the event goes to (+0x10, field 0x40FA) and the id (+0x14, field 0x40FB): a script's
    /// event's id is 10, whatever its own type, and its object is the one it was queued to, not its target field. A plain
    /// event read from a save is written with the caller it was read with (+0xC, field 0x40F9).
    #[test]
    fn write_event_queue_0x0064a9d0_writes_the_object_and_the_id() {
        let mut w = World::default();
        let to = w.hero();
        assert!(w.restore_plain_event(SAVED_PLAIN_EVENTS[2], 7, 8, 1.0));
        let mut e = EventData::new(1001);
        e.creator = 5;
        e.target = 6;
        assert!(w.add_event_delta_time(to, 0, 2000, e, None));
        let written = w.write_event_queue();
        let records: Vec<(u32, i32)> = written.iter().map(|e| (e.target, e.id)).collect();
        assert_eq!(records, [(8, SAVED_PLAIN_EVENTS[2]), (to, SCRIPT_EVENT)]);
        assert_eq!(written[0].caller, 7);
    }

    /// Ids 10 and 24 are written with their data (`CAIEvent::WriteToSave` 0x0079BF10 to `WriteToSaveWithData` 0x0079BED0, field
    /// 0x410A): the event's type, creator, target, script and arrays; every other id the five base fields alone.
    #[test]
    fn write_event_queue_0x0064a9d0_writes_data_for_ids_10_and_24_alone() {
        let mut w = World::default();
        let to = w.hero();
        let mut e = EventData::new(1001);
        e.creator = 5;
        e.ints = vec![1, 2];
        assert!(w.add_event_delta_time(to, 0, 0, e, Some("s".into())));
        assert!(w.restore_plain_event(destroy::DESTROY_EVENT, to, to, 1.0));
        location_event(&mut w, to, 2.0);
        let written = w.write_event_queue();
        let script = written[0].data.expect("id 10 with its data");
        assert_eq!((script.event.kind, script.event.creator), (1001, 5));
        assert_eq!(script.event.ints, [1, 2]);
        assert_eq!(script.script.as_deref(), Some("s"));
        assert!(written[1].data.is_none(), "a plain event writes its base fields alone");
        let location = written[2].data.expect("id 24 with its data");
        assert_eq!((location.event.kind, location.event.ints.as_slice()), (1004, &[3][..]));
    }

    /// `Money::UpdateDenominations` (0x007C9F50): gold is the total / 10000 truncated (the reciprocal 0x68DB8BAD
    /// shifted by 12 with the sign bit added, 0x007C9F6B..0x007C9F7A).
    #[test]
    fn update_denominations_0x007c9f50_gold_is_the_total_over_ten_thousand() {
        assert_eq!(update_denominations(1_234_567).gold, 123);
        assert_eq!(update_denominations(9_999).gold, 0);
        assert_eq!(update_denominations(10_000).gold, 1);
    }

    /// Silver is (total % 10000) / 100: the IDIV by 0x2710 (0x007C9F97), then the reciprocal 0x51EB851F shifted by 5.
    #[test]
    fn update_denominations_0x007c9f50_silver_is_the_rest_over_a_hundred() {
        assert_eq!(update_denominations(1_234_567).silver, 45);
        assert_eq!(update_denominations(99).silver, 0);
        assert_eq!(update_denominations(10_000).silver, 0);
        assert_eq!(update_denominations(9_999).silver, 99);
    }

    /// Copper is total % 100, the IDIV by 0x64's remainder (0x007C9FCB, EDX pushed at 0x007C9FCF).
    #[test]
    fn update_denominations_0x007c9f50_copper_is_the_total_mod_a_hundred() {
        assert_eq!(update_denominations(1_234_567).copper, 67);
        assert_eq!(update_denominations(100).copper, 0);
        assert_eq!(update_denominations(99).copper, 99);
    }

    /// CDQ/IDIV and the sign-bit correction truncate toward zero: a negative total's coins all take its sign, none
    /// floored.
    #[test]
    fn update_denominations_0x007c9f50_negative_total_truncates_toward_zero() {
        assert_eq!(
            update_denominations(-12_345),
            Denominations {
                gold: -1,
                silver: -23,
                copper: -45
            }
        );
        assert_eq!(
            update_denominations(-1),
            Denominations {
                gold: 0,
                silver: 0,
                copper: -1
            }
        );
    }

    /// No divisor is -1, so the largest total splits without a trap.
    #[test]
    fn update_denominations_0x007c9f50_largest_total() {
        assert_eq!(
            update_denominations(i32::MAX),
            Denominations {
                gold: 214_748,
                silver: 36,
                copper: 47
            }
        );
    }

    /// The smallest total splits without a trap either (IDIV of 0x80000000 by 10000 and by 100 is in range).
    #[test]
    fn update_denominations_0x007c9f50_smallest_total() {
        assert_eq!(
            update_denominations(i32::MIN),
            Denominations {
                gold: -214_748,
                silver: -36,
                copper: -48
            }
        );
    }

    /// The three coins split the total exactly: gold * 10000 + silver * 100 + copper is the total, for any total.
    #[test]
    fn update_denominations_0x007c9f50_coins_add_back_to_the_total() {
        for total in [
            0,
            1,
            99,
            100,
            101,
            9_999,
            10_000,
            1_234_567,
            -1,
            -100,
            -10_001,
            -1_234_567,
            i32::MAX,
            i32::MIN,
        ] {
            let d = update_denominations(total);
            let sum = i64::from(d.gold) * i64::from(COPPERS_PER_GOLD)
                + i64::from(d.silver) * i64::from(COPPERS_PER_SILVER)
                + i64::from(d.copper);
            assert_eq!(sum, i64::from(total), "total {total}");
            assert!(d.silver.abs() < COPPERS_PER_GOLD / COPPERS_PER_SILVER && d.copper.abs() < COPPERS_PER_SILVER);
        }
    }

    /// `Money::Add` (0x007C9FE0), `Money::Subtract` (0x007CA020) and `Money::Load` (0x007CA0C0) each call
    /// UpdateDenominations after writing the total, and SETGOLD (0x0066AA00) goes through Subtract then Add: the coins
    /// shown are always the split of the purse's current total, after a set, an add and a subtract (wrapping, no clamp).
    #[test]
    fn update_denominations_0x007c9f50_follows_every_write_of_the_purse() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.set_money(c, 10_203);
        assert_eq!(
            update_denominations(w.money(c)),
            Denominations {
                gold: 1,
                silver: 2,
                copper: 3
            }
        );
        w.purse_add(c, 9_798);
        assert_eq!(
            update_denominations(w.money(c)),
            Denominations {
                gold: 2,
                silver: 0,
                copper: 1
            }
        );
        w.purse_add(c, -20_002);
        assert_eq!(
            update_denominations(w.money(c)),
            Denominations {
                gold: 0,
                silver: 0,
                copper: -1
            }
        );
        w.set_money(c, i32::MAX);
        w.purse_add(c, 1);
        assert_eq!(update_denominations(w.money(c)), update_denominations(i32::MIN));
    }

    /// `Money::Add` (0x007C9FE0) writes the old total plus the amount (`ADD EAX, [ESP+0x10]` at 0x007C9FF8) with no clamp:
    /// a negative amount lowers the purse, below 0 if it is larger than the total.
    #[test]
    fn money_add_0x007c9fe0_adds_the_amount_with_no_clamp() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.purse_add(c, 150);
        assert_eq!(w.money(c), 150);
        w.purse_add(c, -50);
        assert_eq!(w.money(c), 100);
        w.purse_add(c, -500);
        assert_eq!(w.money(c), -400);
        w.purse_add(c, 0);
        assert_eq!(w.money(c), -400);
    }

    /// The sum is a 32-bit `ADD` (0x007C9FF8): past `i32::MAX` it wraps to a negative total, below `i32::MIN` to a positive one.
    #[test]
    fn money_add_0x007c9fe0_wraps_at_32_bits() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.set_money(c, i32::MAX);
        w.purse_add(c, 2);
        assert_eq!(w.money(c), i32::MIN + 1);
        w.purse_add(c, -3);
        assert_eq!(w.money(c), i32::MAX - 1);
    }

    /// `Money::Add` sets the purse's change byte (`MOV byte [ESI+0x5C], 1` at 0x007CA00C) on every call, an amount of 0
    /// included: the next pass that tests and clears it sees the purse as written.
    #[test]
    fn money_add_0x007c9fe0_sets_the_change_byte_on_every_call() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.set_money(c, 5);
        assert!(crate::game::party::member_gui_stats::take_money_changed(&mut w, c));
        assert!(
            !crate::game::party::member_gui_stats::take_money_changed(&mut w, c),
            "tested and cleared"
        );
        w.purse_add(c, 0);
        assert!(
            crate::game::party::member_gui_stats::take_money_changed(&mut w, c),
            "an amount of 0 sets it too"
        );
        w.purse_add(c, -7);
        assert!(crate::game::party::member_gui_stats::take_money_changed(&mut w, c));
        assert_eq!(w.money(c), -2);
    }

    /// `Money::Money` (0x007CA240) builds the total (+0x90) from 0 (0x007CA303): a new creature's purse, and a new
    /// party's, holds 0 copper.
    #[test]
    fn money_0x007ca240_a_new_purse_holds_nothing() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        assert_eq!(w.money(c), 0);
        assert_eq!(w.money(w.party()), 0);
    }

    /// `Money::Money` builds the gold, silver and copper (+0x60, +0x70, +0x80) from 0 (0x007CA2CA, 0x007CA2DB, 0x007CA2EF):
    /// the split of the new purse's total.
    #[test]
    fn money_0x007ca240_a_new_purses_coins_are_zero() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        assert_eq!(update_denominations(w.money(c)), Denominations::default());
        assert_eq!(
            Denominations::default(),
            Denominations {
                gold: 0,
                silver: 0,
                copper: 0
            }
        );
    }

    /// `Money::Money` clears the change byte (+0x5C, `MOV byte [EBP+0x4], BL` at 0x007CA28C): a new purse reads as not
    /// written until its first write.
    #[test]
    fn money_0x007ca240_a_new_purses_change_byte_is_clear() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        assert!(!crate::game::party::member_gui_stats::take_money_changed(&mut w, c));
        w.purse_add(c, 1);
        assert!(crate::game::party::member_gui_stats::take_money_changed(&mut w, c));
    }

    /// `Money::Subtract` (0x007CA020) writes the old total minus the amount (`SUB EAX, [ESP+0x10]` at 0x007CA038) with no
    /// clamp: taking more than the purse holds leaves it below 0, and a negative amount raises it.
    #[test]
    fn money_subtract_0x007ca020_takes_the_amount_with_no_clamp() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.set_money(c, 100);
        w.purse_add(c, -30);
        assert_eq!(w.money(c), 70);
        w.purse_add(c, -200);
        assert_eq!(w.money(c), -130);
        let amount: i32 = -40;
        w.purse_add(c, amount.wrapping_neg());
        assert_eq!(w.money(c), -90);
    }

    /// The difference is a 32-bit `SUB` (0x007CA038): below `i32::MIN` it wraps to a positive total, and subtracting
    /// `i32::MIN` gives the wrapping difference too.
    #[test]
    fn money_subtract_0x007ca020_wraps_at_32_bits() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.set_money(c, i32::MIN);
        w.purse_add(c, 1i32.wrapping_neg());
        assert_eq!(w.money(c), i32::MAX);
        w.set_money(c, 5);
        w.purse_add(c, i32::MIN.wrapping_neg());
        assert_eq!(w.money(c), 5i32.wrapping_sub(i32::MIN));
        assert_eq!(w.money(c), i32::MIN + 5);
    }

    /// `Money::Subtract` sets the purse's change byte (`MOV byte [ESI+0x5C], 1` at 0x007CA04C) on every call, an amount of 0
    /// included.
    #[test]
    fn money_subtract_0x007ca020_sets_the_change_byte_on_every_call() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.set_money(c, 9);
        assert!(crate::game::party::member_gui_stats::take_money_changed(&mut w, c));
        w.purse_add(c, 0i32.wrapping_neg());
        assert!(
            crate::game::party::member_gui_stats::take_money_changed(&mut w, c),
            "an amount of 0 sets it too"
        );
        w.purse_add(c, -4);
        assert!(crate::game::party::member_gui_stats::take_money_changed(&mut w, c));
        assert!(!crate::game::party::member_gui_stats::take_money_changed(&mut w, c));
        assert_eq!(w.money(c), 5);
    }

    /// An event of `kind` due at `at`, to be put on the queue as a save's is.
    fn restored(kind: i32, at: f64) -> Queued {
        Queued {
            at,
            event: EventData::new(kind),
            script: None,
        }
    }

    /// `AddEventNow` (0x00649E40) walks the list from the front and puts the new event in front of the first whose time is
    /// strictly later (`CompareTimes` answering 1, 0x00649F40, the insert at 0x00649F56), not by a search of a sorted list:
    /// in a queue a save left out of order the first later event found from the front is the one it goes before.
    #[test]
    fn add_event_now_0x00649e40_goes_before_the_first_later_event_from_the_front() {
        let mut w = World::default();
        let to = w.hero();
        w.add_event_delta_time(to, 2, 0, EventData::new(1), None);
        w.add_event_delta_time(to, 3, 0, EventData::new(2), None);
        w.add_event_delta_time(to, 1, 0, EventData::new(3), None);
        assert_eq!(kinds(&w), [3, 1, 2]);

        let mut w = World::default();
        let to = w.hero();
        w.queue_restored(to, restored(1, 1.0));
        w.queue_restored(to, restored(2, 5.0));
        w.queue_restored(to, restored(3, 2.0));
        w.now = 3.0;
        w.add_event_delta_time(to, 0, 0, EventData::new(4), None);
        assert_eq!(
            kinds(&w),
            [1, 4, 2, 3],
            "before the first later one, the earlier one behind it passed by"
        );
    }

    /// An event of the same time is not later (`CompareTimes` answers 0, the walk goes on, 0x00649F64): the new event goes
    /// behind every one due with it, those `AddEventLater` put there included, so events due together come out oldest first.
    #[test]
    fn add_event_now_0x00649e40_goes_behind_the_events_of_its_time() {
        let mut w = World::default();
        let to = w.hero();
        w.now = 0.5;
        w.add_event_delta_time(to, 0, 500, EventData::new(1), None);
        w.now = 1.0;
        w.add_event_delta_time(to, 0, 0, EventData::new(2), None);
        w.add_event_delta_time(to, 0, 0, EventData::new(3), None);
        w.queue_restored(to, restored(4, 1.0));
        w.queue_restored(to, restored(5, 9.0));
        w.add_event_delta_time(to, 0, 0, EventData::new(6), None);
        assert_eq!(kinds(&w), [1, 2, 3, 4, 6, 5]);
    }

    /// With no event later than it (an empty list, `CMP byte [ESP+0x24], BL; JZ` at 0x00649EE2, or a walk to its end) the new
    /// event is appended (`push_back` 0x00698C30 at 0x00649F7F).
    #[test]
    fn add_event_now_0x00649e40_appends_where_none_is_later() {
        let mut w = World::default();
        let to = w.hero();
        w.now = 4.0;
        w.add_event_delta_time(to, 0, 0, EventData::new(1), None);
        assert_eq!(kinds(&w), [1]);
        w.queue_restored(to, restored(2, 3.0));
        w.queue_restored(to, restored(3, 1.0));
        w.add_event_delta_time(to, 0, 0, EventData::new(4), None);
        assert_eq!(kinds(&w), [1, 2, 3, 4]);
    }

    /// Times compare as `CompareTimes` (0x00A35BE0) compares the (day, ms) pairs, day first: an event a day on at an earlier
    /// time of day is later than one late in the day before, and one early in the day before is not later.
    #[test]
    fn add_event_now_0x00649e40_compares_the_day_first() {
        let mut w = World::default();
        let to = w.hero();
        let day = f64::from(DAY_SECONDS);
        // Day 1 at 100 ms.
        w.add_event_delta_time(to, 1, 100, EventData::new(1), None);
        // Day 0 at the day's last second: before it.
        w.now = day - 1.0;
        w.add_event_delta_time(to, 0, 0, EventData::new(2), None);
        // Day 1 at 50 ms: before it too, behind the day before's.
        w.now = day + 0.05;
        w.add_event_delta_time(to, 0, 0, EventData::new(3), None);
        // Day 1 at 200 ms: behind it.
        w.now = day + 0.2;
        w.add_event_delta_time(to, 0, 0, EventData::new(4), None);
        assert_eq!(kinds(&w), [2, 3, 1, 4]);
    }

    /// `AddEventLater` (0x00649FA0) walks the list from the back (`ECStack::Top` 0x00469870, then `GetPrev` 0x006AD400) and puts
    /// the new event right after the first whose time is strictly earlier (`CompareTimes` answering -1, 0x0064A0A0, the insert
    /// at 0x0064A0B6), not by a search of a sorted list: in a queue a save left out of order the first earlier event found
    /// from the back is the one it follows.
    #[test]
    fn add_event_later_0x00649fa0_goes_after_the_first_earlier_event_from_the_back() {
        let mut w = World::default();
        let to = w.hero();
        w.add_event_delta_time(to, 0, 2000, EventData::new(1), None);
        w.add_event_delta_time(to, 0, 3000, EventData::new(2), None);
        w.add_event_delta_time(to, 0, 1000, EventData::new(3), None);
        w.add_event_delta_time(to, 0, 2500, EventData::new(4), None);
        assert_eq!(kinds(&w), [3, 1, 4, 2]);

        let mut w = World::default();
        let to = w.hero();
        w.queue_restored(to, restored(1, 5.0));
        w.queue_restored(to, restored(2, 1.0));
        w.queue_restored(to, restored(3, 4.0));
        w.now = 2.5;
        w.add_event_delta_time(to, 0, 500, EventData::new(4), None);
        assert_eq!(
            kinds(&w),
            [1, 2, 4, 3],
            "after the first earlier one from the back, the later one before it passed by"
        );
    }

    /// An event of the same time is not earlier (`CompareTimes` answers 0, the walk goes on back): the new event goes in
    /// front of every one due with it, those `AddEventNow` put there included, so events due together come out newest first.
    #[test]
    fn add_event_later_0x00649fa0_goes_before_the_events_of_its_time() {
        let mut w = World::default();
        let to = w.hero();
        w.queue_restored(to, restored(5, 0.2));
        w.now = 1.0;
        w.add_event_delta_time(to, 0, 0, EventData::new(6), None);
        w.now = 0.5;
        w.add_event_delta_time(to, 0, 500, EventData::new(1), None);
        w.add_event_delta_time(to, 0, 500, EventData::new(2), None);
        assert_eq!(kinds(&w), [5, 2, 1, 6]);
    }

    /// With no event earlier than it (an empty list, `CMP byte [ESP+0x24], BL; JZ` at 0x0064A042, or a walk past the front)
    /// the new event goes in front of all (0x0073CCD0 at 0x0064A0DF, the node linked before the head's first).
    #[test]
    fn add_event_later_0x00649fa0_goes_to_the_front_where_none_is_earlier() {
        let mut w = World::default();
        let to = w.hero();
        w.add_event_delta_time(to, 0, 3000, EventData::new(1), None);
        assert_eq!(kinds(&w), [1]);
        w.queue_restored(to, restored(2, 5.0));
        w.now = 2.0;
        w.add_event_delta_time(to, 0, 1000, EventData::new(3), None);
        assert_eq!(kinds(&w), [3, 1, 2]);
    }

    /// Times compare as `CompareTimes` (0x00A35BE0) compares the (day, ms) pairs, day first: an event late in a day is earlier
    /// than one early in the next, and one later in the next day is not earlier.
    #[test]
    fn add_event_later_0x00649fa0_compares_the_day_first() {
        let mut w = World::default();
        let to = w.hero();
        let day = f64::from(DAY_SECONDS);
        // Day 1 at 100 ms.
        w.add_event_delta_time(to, 1, 100, EventData::new(1), None);
        // Day 0 at the day's last second: in front of it.
        w.now = day - 2.0;
        w.add_event_delta_time(to, 0, 1000, EventData::new(2), None);
        // Day 1 at 50 ms: after the day before's, in front of day 1's 100 ms.
        w.now = day;
        w.add_event_delta_time(to, 0, 50, EventData::new(3), None);
        // Day 1 at 200 ms: behind it.
        w.add_event_delta_time(to, 0, 200, EventData::new(4), None);
        assert_eq!(kinds(&w), [2, 3, 1, 4]);
    }

    /// The kinds the drain hands on now, in order.
    fn drained(w: &mut World) -> Vec<i32> {
        std::iter::from_fn(|| w.next_due()).map(|q| q.event.kind).collect()
    }

    /// `IsFrontEventDue` (0x006499D0): with the queue empty (+0x50 is 0, 0x006499D4) nothing is due.
    #[test]
    fn is_front_event_due_0x006499d0_has_nothing_due_with_the_queue_empty() {
        let mut w = World {
            now: 5.0,
            ..World::default()
        };
        assert!(w.next_due().is_none());
    }

    /// `IsFrontEventDue` (0x006499D0): a front event earlier than now is due (`CompareTimes` -1, `SETLE` at 0x00649A0D).
    #[test]
    fn is_front_event_due_0x006499d0_hands_on_a_front_earlier_than_now() {
        let mut w = World::default();
        let to = w.hero();
        w.queue_restored(to, restored(1, 2.0));
        w.now = 3.0;
        assert_eq!(drained(&mut w), [1]);
        assert!(kinds(&w).is_empty());
    }

    /// `IsFrontEventDue` (0x006499D0): a front event of now's very time is due (`CompareTimes` 0, `SETLE` at 0x00649A0D).
    #[test]
    fn is_front_event_due_0x006499d0_hands_on_a_front_due_exactly_now() {
        let mut w = World::default();
        let to = w.hero();
        w.now = 1.0;
        w.add_event_delta_time(to, 0, 1000, EventData::new(1), None);
        w.now = 2.0;
        assert_eq!(drained(&mut w), [1]);
    }

    /// `IsFrontEventDue` (0x006499D0): a front event later than now is not due (`CompareTimes` 1, `SETLE` gives 0), and stays.
    #[test]
    fn is_front_event_due_0x006499d0_keeps_a_front_later_than_now() {
        let mut w = World::default();
        let to = w.hero();
        w.now = 1.0;
        w.add_event_delta_time(to, 0, 1000, EventData::new(1), None);
        w.now = 1.5;
        assert!(drained(&mut w).is_empty());
        assert_eq!(kinds(&w), [1]);
        w.now = 2.0;
        assert_eq!(drained(&mut w), [1]);
    }

    /// `IsFrontEventDue` (0x006499D0) reads the list's front alone (0x006499DF): in a queue a save left out of order, a due
    /// event behind one not yet due waits with it, and both go once the front is due.
    #[test]
    fn is_front_event_due_0x006499d0_looks_at_the_front_alone() {
        let mut w = World::default();
        let to = w.hero();
        w.queue_restored(to, restored(1, 5.0));
        w.queue_restored(to, restored(2, 1.0));
        w.now = 2.0;
        assert!(drained(&mut w).is_empty(), "the due event behind the front waits");
        assert_eq!(kinds(&w), [1, 2]);
        w.now = 5.0;
        assert_eq!(drained(&mut w), [1, 2]);
    }

    /// `IsFrontEventDue` (0x006499D0) compares as `CompareTimes` (0x00A35BE0), day first: an event late on day 0 is due early
    /// on day 1, and one early on day 1 is not due late on day 0.
    #[test]
    fn is_front_event_due_0x006499d0_compares_the_day_first() {
        let mut w = World::default();
        let to = w.hero();
        let day = f64::from(DAY_SECONDS);
        // Day 0, a second before its end.
        w.now = day - 2.0;
        w.add_event_delta_time(to, 0, 1000, EventData::new(1), None);
        // Day 1 at 100 ms.
        w.now = day;
        w.add_event_delta_time(to, 0, 100, EventData::new(2), None);
        w.now = day - 1.5;
        assert!(drained(&mut w).is_empty(), "late on day 0, before either");
        w.now = day + 0.05;
        assert_eq!(drained(&mut w), [1], "early on day 1, the day before's is due");
        assert_eq!(kinds(&w), [2]);
        w.now = day + 0.1;
        assert_eq!(drained(&mut w), [2]);
    }

    /// `AIMaster::EventPending` (0x0064A850): with the queue empty (`IsEmpty` 0x0064A610 answering 1) nothing is pending,
    /// also once the last event has been handed on.
    #[test]
    fn event_pending_0x0064a850_has_nothing_pending_with_the_queue_empty() {
        let mut w = World::default();
        let to = w.hero();
        w.now = 3.0;
        assert!(w.next_due_to().is_none());
        w.queue_restored(to, restored(1, 1.0));
        assert_eq!(drained(&mut w), [1]);
        assert!(w.next_due_to().is_none(), "the queue drained, nothing more is pending");
    }

    /// `AIMaster::EventPending` (0x0064A850): a front event of the world's very time is pending (`CompareTimes` 0, `SETLE`
    /// at 0x0064A894).
    #[test]
    fn event_pending_0x0064a850_a_front_due_exactly_now_is_pending() {
        let mut w = World::default();
        let to = w.hero();
        w.queue_restored(to, restored(1, 4.0));
        w.now = 4.0;
        assert_eq!(drained(&mut w), [1]);
    }

    /// `AIMaster::EventPending` (0x0064A850): a front event earlier than the world's time is pending (`CompareTimes` -1).
    #[test]
    fn event_pending_0x0064a850_a_front_earlier_than_now_is_pending() {
        let mut w = World::default();
        let to = w.hero();
        w.queue_restored(to, restored(1, 1.0));
        w.queue_restored(to, restored(2, 2.0));
        w.now = 10.0;
        assert_eq!(drained(&mut w), [1, 2]);
    }

    /// `AIMaster::EventPending` (0x0064A850): a front event later than the world's time is not pending (`CompareTimes` 1),
    /// and stays queued until its time.
    #[test]
    fn event_pending_0x0064a850_a_front_later_than_now_is_not_pending() {
        let mut w = World::default();
        let to = w.hero();
        w.queue_restored(to, restored(1, 4.0));
        w.now = 3.999;
        assert!(drained(&mut w).is_empty());
        assert_eq!(kinds(&w), [1]);
        w.now = 4.0;
        assert_eq!(drained(&mut w), [1]);
    }

    /// `AIMaster::EventPending` (0x0064A850) reads the front alone (`GetFrontValue` 0x0064A5E0): a due event behind a front
    /// not yet due is not pending, and goes after the front once that is due.
    #[test]
    fn event_pending_0x0064a850_looks_at_the_front_alone() {
        let mut w = World::default();
        let to = w.hero();
        w.queue_restored(to, restored(1, 8.0));
        w.queue_restored(to, restored(2, 0.0));
        w.now = 7.0;
        assert!(drained(&mut w).is_empty());
        assert_eq!(kinds(&w), [1, 2]);
        w.now = 8.0;
        assert_eq!(drained(&mut w), [1, 2]);
    }

    /// `AIMaster::EventPending` (0x0064A850) compares through `CompareTimes` (0x00A35BE0), day first: an event late on day 0
    /// is pending early on day 1, and one early on day 1 is not pending late on day 0.
    #[test]
    fn event_pending_0x0064a850_compares_the_day_first() {
        let mut w = World::default();
        let to = w.hero();
        let day = f64::from(DAY_SECONDS);
        w.queue_restored(to, restored(1, day - 1.0));
        w.queue_restored(to, restored(2, day + 0.5));
        w.now = day - 2.0;
        assert!(drained(&mut w).is_empty());
        w.now = day + 0.1;
        assert_eq!(drained(&mut w), [1]);
        assert_eq!(kinds(&w), [2]);
        w.now = day + 0.5;
        assert_eq!(drained(&mut w), [2]);
    }

    /// `PopFrontEvent` (0x00649A20): with the queue empty (+0x50 is 0, 0x00649A24) nothing is popped (null, 0x00649A26)
    /// and the queue stays empty; a later event queued is then handed on whole.
    #[test]
    fn pop_front_event_0x00649a20_pops_nothing_from_an_empty_queue() {
        let mut w = World::default();
        let to = w.hero();
        w.now = 5.0;
        assert!(w.next_due_to().is_none());
        assert!(kinds(&w).is_empty());
        w.queue_restored(to, restored(1, 4.0));
        let (got_to, q) = w.next_due_to().expect("the queued event is popped");
        assert_eq!((got_to, q.event.kind, q.at), (to, 1, 4.0));
        assert!(kinds(&w).is_empty());
    }

    /// `PopFrontEvent` (0x00649A20) takes the list's front (`ListQueue::PopFront`, 0x005671E0), not the earliest: in a queue
    /// a save left out of order, with both due, the front goes first though the one behind it is earlier.
    #[test]
    fn pop_front_event_0x00649a20_takes_the_front() {
        let mut w = World::default();
        let to = w.hero();
        w.queue_restored(to, restored(1, 2.0));
        w.queue_restored(to, restored(2, 1.0));
        w.now = 3.0;
        let (got_to, q) = w.next_due_to().expect("the front is due");
        assert_eq!((got_to, q.event.kind), (to, 1));
        assert_eq!(
            kinds(&w),
            [2],
            "the front is removed; the one behind it is now the front"
        );
    }

    /// `PopFrontEvent` (0x00649A20) removes one event a pop: those behind the front stay queued in their order.
    #[test]
    fn pop_front_event_0x00649a20_removes_one_event_a_pop() {
        let mut w = World::default();
        let to = w.hero();
        for kind in 1..=3 {
            w.queue_restored(to, restored(kind, 1.0));
        }
        w.now = 2.0;
        assert_eq!(w.next_due().map(|q| q.event.kind), Some(1));
        assert_eq!(kinds(&w), [2, 3]);
        assert_eq!(w.next_due().map(|q| q.event.kind), Some(2));
        assert_eq!(kinds(&w), [3]);
        assert_eq!(w.next_due().map(|q| q.event.kind), Some(3));
        assert!(kinds(&w).is_empty());
        assert!(w.next_due().is_none());
    }

    /// `HostilityRow::FindGroupIndex` (0x0064B5B0) finds a group its row holds wherever it sits, first, between or last
    /// (the binary search's last compare, 0x0064B669), the row built by `AddHostileGroup` (0x0064BC00) whatever order the
    /// save listed it in (`HostilityRow::Load` 0x0064BD20), so `IsHostileTo` (0x0064B810) answers true, either way round.
    #[test]
    fn find_group_index_0x0064b5b0_finds_a_held_group_anywhere_in_the_row() {
        let mut w = World::default();
        w.restore_hostility(&[(10, vec![7, 3, 5])]);
        for lower in [3, 5, 7] {
            assert!(w.hostile(10, lower), "{lower} held");
            assert!(w.hostile(lower, 10), "{lower} held, asked the other way");
        }
        w.set_hostile(20, 12, true);
        assert!(w.hostile(12, 20));
        assert!(w.hostile(20, 12));
    }

    /// A group the row does not hold answers -1 (the compare at 0x0064B669 fails, 0x0064B67C): not hostile, one between
    /// two held groups, one below the first and one above the last alike.
    #[test]
    fn find_group_index_0x0064b5b0_misses_a_group_the_row_does_not_hold() {
        let mut w = World::default();
        w.restore_hostility(&[(10, vec![3, 5, 7])]);
        for missing in [4, 6, 2, 8, 9] {
            assert!(!w.hostile(10, missing), "{missing} not held");
        }
        w.set_hostile(20, 12, true);
        assert!(!w.hostile(20, 13));
        assert!(!w.hostile(20, 11));
    }

    /// A row with no groups answers -1 at once (the empty vector's test at 0x0064B5D8, 0x0064B686): none set after a load
    /// that held none, and a pair set and then taken out (`RemoveHostileGroup` 0x0064BB10), read as not hostile.
    #[test]
    fn find_group_index_0x0064b5b0_answers_none_for_an_empty_row() {
        let mut w = World::default();
        w.restore_hostility(&[]);
        assert!(!w.hostile(0, 1));
        assert!(!w.hostile(1, 2));
        assert!(!w.hostile(10, 3));
        w.restore_hostility(&[(10, Vec::new())]);
        assert!(!w.hostile(10, 3));
        w.set_hostile(10, 3, true);
        w.set_hostile(10, 3, false);
        assert!(!w.hostile(10, 3));
        assert!(!w.hostile(3, 10));
    }

    /// `HostilityRow::IsHostileTo` (0x0064B810) answers false for a group its row does not hold (`FindGroupIndex` -1,
    /// 0x0064B81F): one lower than, between and higher than the row's groups alike.
    #[test]
    fn is_hostile_to_0x0064b810_answers_false_for_a_group_not_held() {
        let mut w = World::default();
        w.restore_hostility(&[(10, vec![3, 7])]);
        for lower in [1, 5, 9] {
            assert!(!w.hostile(10, lower), "{lower} not held");
        }
    }

    /// Its callers (`GetGroupHostility` 0x0064B9A0) ask the row of the higher group whether it holds the lower: a row's
    /// listing of a higher group is never asked, so a save's row listing one leaves the pair not hostile.
    #[test]
    fn is_hostile_to_0x0064b810_is_asked_of_the_higher_groups_row() {
        let mut w = World::default();
        w.restore_hostility(&[(3, vec![10])]);
        assert!(!w.hostile(3, 10));
        assert!(!w.hostile(10, 3));
    }

    /// `GetGroupHostility` (0x0064B9A0): a group asked of itself answers false before any row is looked up (`JZ` at
    /// 0x0064B9AC), whatever its row holds or a save listed.
    #[test]
    fn get_group_hostility_0x0064b9a0_a_group_is_never_hostile_to_itself() {
        let mut w = World::default();
        for g in [0, 1, 2, 7] {
            assert!(!w.hostile(g, g), "{g}");
        }
        w.set_hostile(7, 3, true);
        w.set_hostile(7, 7, true);
        assert!(!w.hostile(7, 7));
        w.restore_hostility(&[(5, vec![5, 2])]);
        assert!(w.hostile(5, 2));
        assert!(!w.hostile(5, 5));
    }

    /// `GetGroupHostility` (0x0064B9A0): the higher group's row is asked about the lower (0x0064B9AE..0x0064B9C2), so the
    /// order of the two groups never changes the answer, a pair set either way round reading hostile both ways.
    #[test]
    fn get_group_hostility_0x0064b9a0_answers_the_same_either_way_round() {
        let mut w = World::default();
        w.set_hostile(4, 9, true);
        w.set_hostile(15, 6, true);
        for (a, b) in [(4, 9), (6, 15)] {
            assert!(w.hostile(a, b), "{a} {b}");
            assert!(w.hostile(b, a), "{b} {a}");
        }
        assert!(!w.hostile(4, 6));
        assert!(!w.hostile(6, 4));
    }

    /// `GetGroupHostility` (0x0064B9A0): where the higher group has no row (`FindHostilityRow` 0x0064B830 null, `JZ` at
    /// 0x0064B9BC) the answer is false: a load whose rows do not hold the higher group leaves its pairs not hostile.
    #[test]
    fn get_group_hostility_0x0064b9a0_answers_false_without_the_higher_groups_row() {
        let mut w = World::default();
        w.restore_hostility(&[(10, vec![3])]);
        assert!(w.hostile(3, 10));
        assert!(!w.hostile(3, 11));
        assert!(!w.hostile(11, 3));
        assert!(!w.hostile(0, 1));
        assert!(!w.hostile(2, 1));
    }

    /// `GetGroupHostility` (0x0064B9A0): with the higher group's row found, the answer is whether it holds the lower
    /// (`IsHostileTo` 0x0064B810): set hostile reads true, set not hostile again reads false, the row kept.
    #[test]
    fn get_group_hostility_0x0064b9a0_answers_whether_the_row_holds_the_lower() {
        let mut w = World::default();
        w.set_hostile(12, 4, true);
        w.set_hostile(12, 5, true);
        assert!(w.hostile(4, 12));
        assert!(w.hostile(5, 12));
        w.set_hostile(4, 12, false);
        assert!(!w.hostile(12, 4));
        assert!(w.hostile(12, 5));
    }

    /// `RemoveHostileGroup` (0x0064BB10) takes a held group out of the row (found at 0x0064BB1E, removed at 0x0064BB2C), so
    /// `SetGroupHostility`'s not-hostile set (0x0064C0DA) leaves the pair not hostile, asked either way round.
    #[test]
    fn remove_hostile_group_0x0064bb10_takes_a_held_group_out() {
        let mut w = World::default();
        w.restore_hostility(&[(10, vec![3])]);
        assert!(w.hostile(10, 3));
        w.set_hostile(10, 3, false);
        assert!(!w.hostile(10, 3));
        assert!(!w.hostile(3, 10));
        w.set_hostile(20, 12, true);
        w.set_hostile(12, 20, false);
        assert!(!w.hostile(20, 12));
        assert!(!w.hostile(12, 20));
    }

    /// Only the index `FindGroupIndex` found is removed (0x0064BB2C): the row's other groups, before and after it, stay
    /// hostile to the row's group, and other rows are untouched.
    #[test]
    fn remove_hostile_group_0x0064bb10_leaves_the_rest_of_the_row() {
        let mut w = World::default();
        w.restore_hostility(&[(10, vec![3, 5, 7]), (20, vec![5])]);
        w.set_hostile(10, 5, false);
        assert!(!w.hostile(10, 5));
        assert!(w.hostile(10, 3));
        assert!(w.hostile(10, 7));
        assert!(w.hostile(20, 5));
    }

    /// A group the row does not hold answers -1 and the row is left as it was (0x0064BB23 to 0x0064BB3A): the pair stays
    /// not hostile and the row's held groups stay hostile.
    #[test]
    fn remove_hostile_group_0x0064bb10_leaves_the_row_for_a_group_it_does_not_hold() {
        let mut w = World::default();
        w.restore_hostility(&[(10, vec![3, 7])]);
        w.set_hostile(10, 5, false);
        assert!(!w.hostile(10, 5));
        assert!(w.hostile(10, 3));
        assert!(w.hostile(10, 7));
        w.set_hostile(30, 4, false);
        assert!(!w.hostile(30, 4));
        assert!(w.hostile(10, 3));
    }

    /// The pairs module_core's MODULE_LOAD sets hostile (GROUP_HOSTILE 1 to the player's 0 and to GROUP_FRIENDLY 2) are
    /// row entries like any other, so a not-hostile set takes them out.
    #[test]
    fn remove_hostile_group_0x0064bb10_takes_out_the_module_load_pairs() {
        let mut w = World::default();
        assert!(w.hostile(0, 1));
        assert!(w.hostile(1, 2));
        w.set_hostile(0, 1, false);
        assert!(!w.hostile(0, 1));
        assert!(!w.hostile(1, 0));
        assert!(w.hostile(1, 2));
        w.set_hostile(2, 1, false);
        assert!(!w.hostile(1, 2));
        assert!(!w.hostile(2, 1));
    }

    /// Only the entry goes, not the row (RemoveAt at 0x0064BB2C), so `AddHostileGroup` (0x0064BC00) puts the group back:
    /// hostile, then not, then hostile again reads hostile.
    #[test]
    fn remove_hostile_group_0x0064bb10_lets_the_group_be_added_again() {
        let mut w = World::default();
        w.restore_hostility(&[(10, vec![3])]);
        w.set_hostile(10, 3, false);
        assert!(!w.hostile(10, 3));
        w.set_hostile(3, 10, true);
        assert!(w.hostile(10, 3));
        assert!(w.hostile(3, 10));
        w.set_hostile(10, 3, false);
        assert!(!w.hostile(3, 10));
    }

    /// `AddHostileGroup` (0x0064BC00) lists the group whether it goes before a held one (InsertAt 0x0064BCEC) or after
    /// them all (push_back 0x0064BCFA): hostile, asked either way round.
    #[test]
    fn add_hostile_group_0x0064bc00_lists_the_group_before_or_after_the_rest() {
        let mut w = World::default();
        w.restore_hostility(&[(10, vec![5])]);
        w.set_hostile(10, 3, true);
        w.set_hostile(7, 10, true);
        for lower in [3, 5, 7] {
            assert!(w.hostile(10, lower), "{lower} added");
            assert!(w.hostile(lower, 10), "{lower} added, asked the other way");
        }
    }

    /// A row with no list, or an empty one, gets a list and the group (0x0064BC2E, then push_back at 0x0064BCFA).
    #[test]
    fn add_hostile_group_0x0064bc00_starts_a_row_with_none() {
        let mut w = World::default();
        w.restore_hostility(&[(10, Vec::new())]);
        w.set_hostile(10, 3, true);
        assert!(w.hostile(10, 3));
        w.set_hostile(30, 20, true);
        assert!(w.hostile(20, 30));
        assert!(w.hostile(30, 20));
    }

    /// A group already listed is left as it is (the match at 0x0064BCB2 leaves at 0x0064BCDF): still hostile, and one
    /// `RemoveHostileGroup` (0x0064BB10) takes it out, no second copy left behind.
    #[test]
    fn add_hostile_group_0x0064bc00_adds_a_held_group_once() {
        let mut w = World::default();
        w.restore_hostility(&[(10, vec![3, 3])]);
        w.set_hostile(10, 3, true);
        w.set_hostile(3, 10, true);
        assert!(w.hostile(10, 3));
        w.set_hostile(10, 3, false);
        assert!(!w.hostile(10, 3));
        assert!(!w.hostile(3, 10));
    }

    /// Each group goes to its sorted place (0x0064BCD8) whatever order a save lists them in (`HostilityRow::Load` 0x0064BD80)
    /// or scripts set them, so `FindGroupIndex`'s binary search (0x0064B5B0) finds every one.
    #[test]
    fn add_hostile_group_0x0064bc00_holds_groups_added_in_any_order() {
        let mut w = World::default();
        w.restore_hostility(&[(20, vec![9, 2, 15, 4, 11, 0])]);
        for lower in [0, 2, 4, 9, 11, 15] {
            assert!(w.hostile(20, lower), "{lower} loaded");
        }
        for lower in [8, 1, 6] {
            w.set_hostile(30, lower, true);
        }
        for lower in [1, 6, 8] {
            assert!(w.hostile(lower, 30), "{lower} set");
        }
        assert!(!w.hostile(30, 7));
    }

    /// Only the one entry is inserted: the row's other groups, other rows and module_core's MODULE_LOAD pairs (GROUP_HOSTILE
    /// 1 with 0 and with 2) are as they were.
    #[test]
    fn add_hostile_group_0x0064bc00_changes_nothing_else() {
        let mut w = World::default();
        w.set_hostile(10, 3, true);
        assert!(w.hostile(0, 1));
        assert!(w.hostile(1, 2));
        assert!(!w.hostile(10, 4));
        assert!(!w.hostile(11, 3));
        w.restore_hostility(&[(10, vec![5]), (20, vec![5])]);
        w.set_hostile(10, 3, true);
        assert!(w.hostile(10, 5));
        assert!(w.hostile(20, 5));
        assert!(!w.hostile(20, 3));
        assert!(!w.hostile(0, 1));
        assert!(!w.hostile(1, 2));
    }

    /// A world at `now` 100 s with its timer set to day 450,300 and 1,000,000 ms.
    fn timed_world() -> World {
        let mut w = World {
            now: 100.0,
            ..World::default()
        };
        w.set_clocks(450_300, 1_000_000, 0.0);
        w
    }

    /// `CompareTimes` (0x00A35BE0) orders different days by the day alone (JNZ at 0x00A35C06, SETG at 0x00A35C29): the end
    /// of one day is earlier than the start of the next, so SubtractTimes (0x00A35ED0) answers a difference one way only.
    #[test]
    fn compare_times_0x00a35be0_orders_different_days_by_the_day() {
        let late = DAY_MS as i32 - 1;
        assert_eq!(subtract_times((5, 0), (4, late)), Some((0, 1)));
        assert_eq!(subtract_times((4, late), (5, 0)), None);
        assert_eq!(subtract_times((7, 3), (5, late)), Some((1, 4)));
    }

    /// On the same day the milliseconds order the times (0x00A35C08..0x00A35C19).
    #[test]
    fn compare_times_0x00a35be0_orders_one_days_times_by_the_milliseconds() {
        assert_eq!(subtract_times((5, 10), (5, 20)), None);
        assert_eq!(subtract_times((5, 20), (5, 10)), Some((0, 10)));
    }

    /// Equal times compare 0 (SETGE at 0x00A35C19 then SUB 1 gives 0): SubtractTimes goes on and answers no difference.
    #[test]
    fn compare_times_0x00a35be0_equal_times_compare_equal() {
        assert_eq!(subtract_times((5, 1_234), (5, 1_234)), Some((0, 0)));
        assert_eq!(subtract_times((0, 0), (0, 0)), Some((0, 0)));
    }

    /// An earlier world time answers -1, which SubtractTimes turns into -2 and no difference (0x00A35EEF): an object timer
    /// stamped later reports 0 ms, and takes the earlier time as its stamp.
    #[test]
    fn compare_times_0x00a35be0_an_earlier_time_gives_the_object_timer_nothing() {
        let mut timer = ObjectTimer::default();
        assert_eq!(timer.update((5, 100)), 0);
        assert_eq!(timer.update((5, 50)), 0);
        assert_eq!(timer.update((4, 7_000)), 0);
        assert_eq!(timer.update((4, 7_010)), 10);
    }

    /// `WorldTime` (0x00A35AF0) on a frozen timer (0x00A35AFB) answers the kept pair as it is (+0x38/+0x3C): not reduced,
    /// even with milliseconds below zero.
    #[test]
    fn world_time_0x00a35af0_answers_a_frozen_timers_kept_pair_as_it_is() {
        let mut w = timed_world();
        w.set_held(true);
        w.set_clocks(450_400, -5, 0.0);
        assert_eq!(w.world_timer(), (450_400, -5));
        w.tick(300.0);
        assert_eq!(w.world_timer(), (450_400, -5));
    }

    /// A running timer answers the offsets plus the running total's whole days and leftover milliseconds (0x00A35B43,
    /// 0x00A35B4E), the milliseconds within a day.
    #[test]
    fn world_time_0x00a35af0_adds_the_running_totals_days_and_milliseconds() {
        let mut w = timed_world();
        w.set_clocks(450_400, 1_000, 0.0);
        let day_seconds = (DAY_MS / 1000) as f64;
        w.tick(100.0 + 3.0 * day_seconds + 2.0);
        assert_eq!(w.world_timer(), (450_403, 3_000));
    }

    /// Milliseconds below zero borrow from the day, a day at a time (0x00A35B60): they read at the end of the day before.
    #[test]
    fn world_time_0x00a35af0_borrows_a_day_for_milliseconds_below_zero() {
        let mut w = timed_world();
        w.set_clocks(450_400, -5, 0.0);
        assert_eq!(w.world_timer(), (450_399, DAY_MS as i32 - 5));
        w.set_clocks(450_400, -2 * DAY_MS as i32 - 5, 0.0);
        assert_eq!(w.world_timer(), (450_397, DAY_MS as i32 - 5));
    }

    /// Milliseconds of a day or more carry into the day, however many days they make (0x00A35B70).
    #[test]
    fn world_time_0x00a35af0_carries_whole_days_of_milliseconds() {
        let mut w = timed_world();
        w.set_clocks(450_400, 3 * DAY_MS as i32 + 9, 0.0);
        assert_eq!(w.world_timer(), (450_403, 9));
    }

    /// The milliseconds are below a day (JC at 0x00A35B6B only for ms < day): a day's milliseconds exactly read as the next
    /// day at 0, set so or run up to.
    #[test]
    fn world_time_0x00a35af0_reads_a_whole_day_as_the_next_day_at_zero() {
        let mut w = timed_world();
        w.set_clocks(450_400, DAY_MS as i32, 0.0);
        assert_eq!(w.world_timer(), (450_401, 0));
        w.set_clocks(450_400, DAY_MS as i32 - 1_000, 0.0);
        w.tick(101.0);
        assert_eq!(w.world_timer(), (450_401, 0));
    }

    /// `SetWorldTime` (0x00A35A80): the offsets are the time given less the running total (0x00A35AC8, 0x00A35AD3), so the
    /// timer reads that time at once.
    #[test]
    fn set_world_time_0x00a35a80_reads_the_time_given_at_once() {
        let mut w = timed_world();
        w.tick(137.25);
        w.set_clocks(450_400, 12_345, 0.0);
        assert_eq!(w.world_timer(), (450_400, 12_345));
    }

    /// The offsets stand and the running total grows: N seconds after the set the timer reads the time given plus N s.
    #[test]
    fn set_world_time_0x00a35a80_runs_on_from_the_time_given() {
        let mut w = timed_world();
        w.tick(120.0);
        w.set_clocks(450_400, 12_345, 0.0);
        w.tick(123.0);
        assert_eq!(w.world_timer(), (450_400, 15_345));
        w.tick(130.5);
        assert_eq!(w.world_timer(), (450_400, 22_845));
    }

    /// The milliseconds given are not reduced (0x00A35AD3 subtracts as given): `WorldTime` reduces the sum, so a day's
    /// milliseconds and more carry into the day.
    #[test]
    fn set_world_time_0x00a35a80_carries_milliseconds_past_a_day_into_the_day() {
        let mut w = timed_world();
        w.set_clocks(450_400, DAY_MS as i32 + 7, 0.0);
        assert_eq!(w.world_timer(), (450_401, 7));
    }

    /// On a frozen timer (0x00A35AD5) the pair given, unreduced, is the kept reading (0x00A35AE0), which the timer answers
    /// while frozen however the clock moves.
    #[test]
    fn set_world_time_0x00a35a80_on_a_frozen_timer_keeps_the_pair_given() {
        let mut w = timed_world();
        w.set_held(true);
        w.set_clocks(450_400, DAY_MS as i32 + 7, 0.0);
        assert_eq!(w.world_timer(), (450_400, DAY_MS as i32 + 7));
        w.tick(500.0);
        assert_eq!(w.world_timer(), (450_400, DAY_MS as i32 + 7));
    }

    /// `Advance` (0x00A35A10): the running total is the total seconds times 1,000 twice (0x00AEBC00 at 0x00A35A38..0x00A35A40),
    /// in whole microseconds.
    #[test]
    fn world_timer_advance_0x00a35a10_counts_the_seconds_in_microseconds() {
        assert_eq!(world_timer_advance(0.0), 0);
        assert_eq!(world_timer_advance(2.0), 2_000_000);
        assert_eq!(world_timer_advance(0.5), 500_000);
        assert_eq!(world_timer_advance(102.5), 102_500_000);
    }

    /// `__ftol2` (0x008E3526) truncates: a total a hair below a whole microsecond gives the one below, never the next.
    #[test]
    fn world_timer_advance_0x00a35a10_drops_a_fraction_of_a_microsecond() {
        let just_under_a_second = 1.0 - 2f64.powi(-30);
        assert_eq!(world_timer_advance(just_under_a_second), 999_999);
        assert_eq!(world_timer_advance(0.000_001_5), 1);
    }

    /// `WorldTime` (0x00A35AF0) takes the total's whole milliseconds (`__alldiv` by 1,000 at 0x00A35B25): a clock just under
    /// a millisecond past reads the millisecond it is in, not the next.
    #[test]
    fn world_timer_advance_0x00a35a10_is_read_in_whole_milliseconds() {
        let mut w = timed_world();
        // 2^-10 s, 0.9765625 ms past the set time.
        w.tick(100.0 + 2f64.powi(-10));
        assert_eq!(w.world_timer(), (450_300, 1_000_000));
        w.tick(101.0 + 2f64.powi(-10));
        assert_eq!(w.world_timer(), (450_300, 1_001_000));
    }

    /// `SetWorldTime` (0x00A35A80) sets the offsets against the same whole milliseconds of the total: set at a fraction of a
    /// millisecond, the timer reads the time given and runs on from it.
    #[test]
    fn world_timer_advance_0x00a35a10_sets_a_time_against_its_whole_milliseconds() {
        let mut w = timed_world();
        w.tick(100.0 + 2f64.powi(-10));
        w.set_clocks(450_300, 5, 0.0);
        assert_eq!(w.world_timer(), (450_300, 5));
        w.tick(100.5 + 2f64.powi(-10));
        assert_eq!(w.world_timer(), (450_300, 505));
    }

    /// A frozen timer's `Update` (0x00A358F0) adds nothing (0x00A358F6), so `Advance` leaves the total: while the world is
    /// held the clock that feeds it stands, and let go the timer goes on from the same total.
    #[test]
    fn world_timer_advance_0x00a35a10_stands_while_the_timer_is_frozen() {
        let mut w = timed_world();
        w.set_held(true);
        w.tick(250.0);
        assert_eq!(w.now, 100.0);
        assert_eq!(world_timer_advance(w.now), 100_000_000);
        w.set_held(false);
        w.tick(251.0);
        assert_eq!(w.now, 101.0);
        assert_eq!(w.world_timer(), (450_300, 1_001_000));
    }

    /// `SetWorldClocksStopped` (0x005D5540) asked for the state the clocks are in does nothing (0x005D5548 JZ 0x005D55F2):
    /// no second freeze or thaw, and the animation manager's byte left as a direct `SetPaused(0)` put it.
    #[test]
    fn set_world_clocks_stopped_0x005d5540_does_nothing_for_the_same_state() {
        let mut w = timed_world();
        w.set_world_clocks_stopped(true);
        w.interface.animation_pause.set_paused(false);
        w.tick(140.0);
        w.set_world_clocks_stopped(true);
        assert!(!w.interface.animation_pause.paused(), "the manager's byte is left");
        assert_eq!(
            w.world_timer(),
            (450_300, 1_000_000),
            "the first freeze's reading is kept"
        );
        w.set_world_clocks_stopped(false);
        w.set_world_clocks_stopped(false);
        w.tick(141.0);
        assert_eq!(w.world_timer(), (450_300, 1_001_000), "one thaw, from the kept reading");
        assert!(!w.interface.animation_pause.paused());
    }

    /// Stopping running clocks freezes the world timer (`Freeze` 0x00A35DE0 at 0x005D5560): it reads what it read then,
    /// however long the clock runs.
    #[test]
    fn set_world_clocks_stopped_0x005d5540_stopping_freezes_the_world_timer() {
        let mut w = timed_world();
        w.tick(102.5);
        w.set_world_clocks_stopped(true);
        for host in [103.0, 200.0, 10_000.0] {
            w.tick(host);
            assert_eq!(w.world_timer(), (450_300, 1_002_500), "{host}");
        }
    }

    /// Starting stopped clocks unfreezes the world timer at its kept reading (`Unfreeze` 0x00A35E20 at 0x005D559B): the time
    /// stopped is not counted, and it runs on from there.
    #[test]
    fn set_world_clocks_stopped_0x005d5540_starting_thaws_at_the_kept_reading() {
        let mut w = timed_world();
        w.tick(101.0);
        w.set_world_clocks_stopped(true);
        w.tick(601.0);
        w.set_world_clocks_stopped(false);
        assert_eq!(w.world_timer(), (450_300, 1_001_000));
        w.tick(604.0);
        assert_eq!(w.world_timer(), (450_300, 1_004_000));
    }

    /// A change is handed to the animation manager as `SetPaused(state)` (slot 0x14 at 0x005D55AD).
    #[test]
    fn set_world_clocks_stopped_0x005d5540_hands_a_change_to_the_animation_manager() {
        let mut w = timed_world();
        assert!(!w.interface.animation_pause.paused());
        w.set_world_clocks_stopped(true);
        assert!(w.interface.animation_pause.paused());
        w.set_world_clocks_stopped(false);
        assert!(!w.interface.animation_pause.paused());
    }

    /// The new state is kept (0x005D55EB MOV [EDI+0x100],BL): after a stop, starting is a change even with the manager's
    /// byte cleared directly, and stopping again is one too.
    #[test]
    fn set_world_clocks_stopped_0x005d5540_keeps_the_new_state() {
        let mut w = timed_world();
        w.set_world_clocks_stopped(true);
        w.interface.animation_pause.set_paused(true);
        w.set_world_clocks_stopped(false);
        assert!(!w.interface.animation_pause.paused(), "starting is a change");
        w.interface.animation_pause.set_paused(true);
        w.set_world_clocks_stopped(false);
        assert!(w.interface.animation_pause.paused(), "starting again is not");
        w.set_world_clocks_stopped(true);
        assert!(w.interface.animation_pause.paused());
        w.interface.animation_pause.set_paused(false);
        w.set_world_clocks_stopped(true);
        assert!(!w.interface.animation_pause.paused(), "stopping again is not");
    }

    /// The game's pause stops the clocks (`SetPaused` 0x005D6740 calls 0x005D5540 at 0x005D67D7): the world timer freezes
    /// and the animation manager pauses; the unpause lets both go.
    #[test]
    fn set_paused_0x005d6740_stops_and_starts_the_world_clocks() {
        let mut w = timed_world();
        w.tick(101.0);
        assert!(w.set_paused(true));
        assert!(w.interface.animation_pause.paused());
        w.tick(160.0);
        assert_eq!(w.world_timer(), (450_300, 1_001_000));
        assert!(w.set_paused(false));
        assert!(!w.interface.animation_pause.paused());
        w.tick(161.0);
        assert_eq!(w.world_timer(), (450_300, 1_002_000));
    }

    /// A pause and a cut share the one state (the app's +0x100): a pause taken in a held cut changes nothing, so the cut's
    /// figures, unpaused by its enter (0x00692B29), go on moving; the cut's leave (0x006925F5) starts the clocks under the
    /// pause that stands, and the later unpause changes nothing.
    #[test]
    fn set_world_clocks_stopped_0x005d5540_is_one_state_for_the_pause_and_the_cut() {
        let mut w = timed_world();
        w.set_held(true);
        assert!(
            !w.interface.animation_pause.paused(),
            "the cut's enter unpauses the manager"
        );
        assert!(w.set_paused(true));
        assert!(!w.interface.animation_pause.paused(), "a pause in the cut is no change");
        w.set_held(false);
        assert!(w.paused());
        assert!(!w.interface.animation_pause.paused());
        w.tick(103.0);
        assert_eq!(w.world_timer(), (450_300, 1_003_000), "the clocks run under the pause");
        w.interface.animation_pause.set_paused(true);
        assert!(w.set_paused(false));
        assert!(
            w.interface.animation_pause.paused(),
            "the unpause is no change of the clocks"
        );
    }

    /// Only the cut's enter and leave call 0x005D5540: a switch to any other mode, which asks `set_held(false)` of a world
    /// that is not held, leaves a pause's stopped clocks stopped.
    #[test]
    fn set_held_leaves_a_pauses_clocks_when_the_hold_does_not_change() {
        let mut w = timed_world();
        assert!(w.set_paused(true));
        w.set_held(false);
        assert!(w.interface.animation_pause.paused());
        w.tick(150.0);
        assert_eq!(w.world_timer(), (450_300, 1_000_000));
    }

    /// Freezing a running timer keeps the world time it reads then (`WorldTime` 0x00A35AF0, kept at +0x38/+0x3C).
    #[test]
    fn freeze_0x00a35de0_keeps_the_world_time_it_reads() {
        let mut w = timed_world();
        w.tick(102.5);
        assert_eq!(w.world_timer(), (450_300, 1_002_500));
        w.set_held(true);
        assert_eq!(w.world_timer(), (450_300, 1_002_500));
    }

    /// A frozen timer answers the kept reading however long the clock goes on (0x00A35AFB).
    #[test]
    fn freeze_0x00a35de0_leaves_the_timer_standing() {
        let mut w = timed_world();
        w.set_held(true);
        for host in [130.0, 160.0, 190.0, 220.0, 10_000.0] {
            w.tick(host);
            assert_eq!(w.world_timer(), (450_300, 1_000_000), "{host}");
        }
    }

    /// A second freeze does nothing (0x00A35DE6): the first freeze's reading is kept, and one let-go thaws it.
    #[test]
    fn freeze_0x00a35de0_does_nothing_when_frozen_already() {
        let mut w = timed_world();
        w.set_held(true);
        w.tick(140.0);
        w.set_held(true);
        assert_eq!(w.world_timer(), (450_300, 1_000_000));
        w.set_held(false);
        assert_eq!(w.world_timer(), (450_300, 1_000_000));
        w.tick(141.0);
        assert_eq!(w.world_timer(), (450_300, 1_001_000), "thawed by one let-go");
    }

    /// `Unfreeze` (0x00A35E20) sets the timer to the reading the freeze kept: the time held does not count, and the timer goes
    /// on from there.
    #[test]
    fn freeze_0x00a35de0_keeps_what_unfreeze_lets_go_at() {
        let mut w = timed_world();
        w.tick(101.0);
        w.set_held(true);
        w.tick(601.0);
        w.set_held(false);
        assert_eq!(w.world_timer(), (450_300, 1_001_000));
        w.tick(604.0);
        assert_eq!(w.world_timer(), (450_300, 1_004_000));
    }

    /// Unfreezing sets the timer to the kept reading (`SetWorldTime` 0x00A35A80 with +0x38/+0x3C): the time held is not counted.
    #[test]
    fn unfreeze_0x00a35e20_sets_the_timer_to_the_kept_reading() {
        let mut w = timed_world();
        w.tick(102.0);
        w.set_held(true);
        w.tick(3_702.0);
        w.set_held(false);
        assert_eq!(w.world_timer(), (450_300, 1_002_000));
    }

    /// After the unfreeze the timer runs again from the kept reading as the clock moves (slot +0x1c with 0).
    #[test]
    fn unfreeze_0x00a35e20_lets_the_timer_run_again() {
        let mut w = timed_world();
        w.set_held(true);
        w.tick(200.0);
        w.set_held(false);
        for (host, ms) in [(201.0, 1_001_000), (210.5, 1_010_500), (300.0, 1_100_000)] {
            w.tick(host);
            assert_eq!(w.world_timer(), (450_300, ms), "{host}");
        }
    }

    /// A time set while frozen (`SetWorldTime` writes the kept reading, 0x00A35AE0) is the time the unfreeze lets go at.
    #[test]
    fn unfreeze_0x00a35e20_lets_go_at_a_time_set_while_frozen() {
        let mut w = timed_world();
        w.set_held(true);
        w.tick(150.0);
        w.set_clocks(450_310, 7, 0.0);
        w.tick(170.0);
        w.set_held(false);
        assert_eq!(w.world_timer(), (450_310, 7));
        w.tick(172.0);
        assert_eq!(w.world_timer(), (450_310, 2_007));
    }

    /// Unfreezing a timer that is not frozen does nothing (0x00A35E23): no old reading is put back, and the timer runs on.
    #[test]
    fn unfreeze_0x00a35e20_does_nothing_when_not_frozen() {
        let mut w = timed_world();
        w.tick(105.0);
        w.set_held(false);
        assert_eq!(w.world_timer(), (450_300, 1_005_000));
        w.set_held(true);
        w.set_held(false);
        w.tick(110.0);
        w.set_held(false);
        assert_eq!(w.world_timer(), (450_300, 1_010_000));
        w.tick(111.0);
        assert_eq!(w.world_timer(), (450_300, 1_011_000));
    }

    /// A negative count gives none (0x00A35CFF), before any day is taken off; -0.0 is not negative and gives 0 as well.
    #[test]
    fn seconds_to_day_milliseconds_0x00a35cf0_gives_none_for_a_negative_count() {
        for seconds in [-3.0_f32, -0.5, -DAY_SECONDS, -100_000.0, f32::NEG_INFINITY, -0.0] {
            assert_eq!(seconds_to_day_milliseconds(seconds), 0, "{seconds}");
        }
    }

    /// A count below a day is not reduced: its seconds x 1000.0, truncated toward zero.
    #[test]
    fn seconds_to_day_milliseconds_0x00a35cf0_truncates_a_count_below_a_day() {
        assert_eq!(seconds_to_day_milliseconds(0.0), 0);
        assert_eq!(seconds_to_day_milliseconds(0.5), 500);
        assert_eq!(seconds_to_day_milliseconds(1.5), 1500);
        assert_eq!(seconds_to_day_milliseconds(0.000_976_562_5), 0);
        assert_eq!(seconds_to_day_milliseconds(1.000_976_6), 1000);
        assert_eq!(seconds_to_day_milliseconds(7_199.5), 7_199_500);
    }

    /// A count of a day or more has whole days taken off; what is left is below a day.
    #[test]
    fn seconds_to_day_milliseconds_0x00a35cf0_takes_whole_days_off() {
        assert_eq!(seconds_to_day_milliseconds(7_200.5), 500);
        assert_eq!(seconds_to_day_milliseconds(20_000.0), 5_600_000);
        assert_eq!(seconds_to_day_milliseconds(72_100.25), 100_250);
        assert_eq!(seconds_to_day_milliseconds(DAY_SECONDS + 7_199.5), 7_199_500);
        for seconds in [7_200.5_f32, 14_399.75, 100_000.0, 1_000_000.0] {
            assert!(
                (0..DAY_MS as i32).contains(&seconds_to_day_milliseconds(seconds)),
                "{seconds}"
            );
        }
    }

    /// A count of exactly one day, or of whole days, gives 0: the tests at 0x00A35D1A and 0x00A35D3D let an equal count
    /// into the loop, which takes it off.
    #[test]
    fn seconds_to_day_milliseconds_0x00a35cf0_gives_0_for_exactly_whole_days() {
        assert_eq!(seconds_to_day_milliseconds(DAY_SECONDS), 0);
        assert_eq!(seconds_to_day_milliseconds(2.0 * DAY_SECONDS), 0);
        assert_eq!(seconds_to_day_milliseconds(10.0 * DAY_SECONDS), 0);
    }

    /// Each subtraction's rest is stored as a 32-bit float (0x00A35D45). 2^29 + 7,232 less a day is 2^29 + 32, a tie that
    /// rounds to 2^29, and the subtractions after it are exact: the rest is 2^29's, 2,912 s, not the exact 2,944 s.
    #[test]
    fn seconds_to_day_milliseconds_0x00a35cf0_reduces_in_f32() {
        assert_eq!(seconds_to_day_milliseconds(536_878_144.0), 2_912_000);
        assert_eq!(seconds_to_day_milliseconds(536_870_912.0), 2_912_000);
    }

    /// A NaN is not negative and takes no day off: `_ftol2_sse` (0x008E34F0) gives its indefinite, 0x80000000.
    #[test]
    fn seconds_to_day_milliseconds_0x00a35cf0_gives_the_indefinite_for_a_nan() {
        assert_eq!(seconds_to_day_milliseconds(f32::NAN), FTOL_INDEFINITE);
        assert_eq!(seconds_to_day_milliseconds(-f32::NAN), FTOL_INDEFINITE);
        assert_eq!(FTOL_INDEFINITE, i32::MIN);
    }

    /// A count below a day, a negative one included, is no day (0x00A35D95 not taken).
    #[test]
    fn seconds_to_days_0x00a35d80_gives_none_below_a_day() {
        for seconds in [
            0.0_f32,
            -0.0,
            1.5,
            7_199.0,
            7_199.999,
            -3.0,
            -DAY_SECONDS,
            -100_000.0,
            f32::NEG_INFINITY,
        ] {
            assert_eq!(seconds_to_days(seconds), 0, "{seconds}");
        }
    }

    /// A day or more counts the whole days taken off while a day is not above what is left (0x00A35DBA..0x00A35DCE).
    #[test]
    fn seconds_to_days_0x00a35d80_counts_the_whole_days() {
        assert_eq!(seconds_to_days(7_200.5), 1);
        assert_eq!(seconds_to_days(14_399.75), 1);
        assert_eq!(seconds_to_days(20_000.0), 2);
        assert_eq!(seconds_to_days(72_100.25), 10);
        assert_eq!(seconds_to_days(1_000_000.0), 138);
    }

    /// An equal count enters the loop (0x00A35D95, 0x00A35DB4): exactly n days' seconds is n days.
    #[test]
    fn seconds_to_days_0x00a35d80_counts_exactly_whole_days() {
        assert_eq!(seconds_to_days(DAY_SECONDS), 1);
        assert_eq!(seconds_to_days(2.0 * DAY_SECONDS), 2);
        assert_eq!(seconds_to_days(10.0 * DAY_SECONDS), 10);
    }

    /// Each rest is stored as a 32-bit float (0x00A35DBF). From 2^30 down to 2^29 + 4,960 every subtraction of a day rounds
    /// to 7,168 s (74,898 of them), and the 74,565 below are exact: 149,463 days, where 2^30 holds 149,130 exact days.
    #[test]
    fn seconds_to_days_0x00a35d80_counts_in_f32() {
        assert_eq!(seconds_to_days(1_073_741_824.0), 149_463);
        assert_eq!(seconds_to_days(536_872_960.0), 74_565);
    }

    /// A NaN is unordered: the JP at 0x00A35DB4 skips the loop, no day.
    #[test]
    fn seconds_to_days_0x00a35d80_gives_none_for_a_nan() {
        assert_eq!(seconds_to_days(f32::NAN), 0);
        assert_eq!(seconds_to_days(-f32::NAN), 0);
    }

    /// `DELAYEVENT` (0x00657F30) and its kin take `SecondsToDays` and `SecondsToDayMilliseconds` (0x00A35CF0) of one count:
    /// the two take the same days off, in f32, so the days and the milliseconds together are the count's.
    #[test]
    fn seconds_to_days_0x00a35d80_takes_off_the_days_seconds_to_day_milliseconds_does() {
        assert_eq!(
            (seconds_to_days(DAY_SECONDS), seconds_to_day_milliseconds(DAY_SECONDS)),
            (1, 0)
        );
        assert_eq!(
            (seconds_to_days(7_200.5), seconds_to_day_milliseconds(7_200.5)),
            (1, 500)
        );
        assert_eq!(
            (seconds_to_days(7_199.5), seconds_to_day_milliseconds(7_199.5)),
            (0, 7_199_500)
        );
        assert_eq!(
            (
                seconds_to_days(1_073_741_824.0),
                seconds_to_day_milliseconds(1_073_741_824.0)
            ),
            (149_463, 4_960_000)
        );
    }

    /// A year up to 32,000 counts 336 days (the IMUL by 0x150 at 0x00A35C4B, the bound at 0x00A35C44).
    #[test]
    fn day_number_0x00a35c40_counts_336_days_a_year_up_to_32000() {
        assert_eq!(day_number(0, 1, 1), 0);
        assert_eq!(day_number(1, 1, 1), 336);
        assert_eq!(day_number(1340, 1, 1), 450_240);
        assert_eq!(day_number(32_000, 1, 1), 10_752_000);
    }

    /// A year above 32,000 counts 0x6DEC0 days, year 1340's (0x00A35C53).
    #[test]
    fn day_number_0x00a35c40_counts_a_year_above_32000_as_1340() {
        assert_eq!(day_number(32_001, 1, 1), 450_240);
        assert_eq!(day_number(100_000, 1, 1), 450_240);
        assert_eq!(day_number(u32::MAX, 1, 1), 450_240);
    }

    /// A month 1 to 12 adds 28 days for each before it (0x00A35C64..0x00A35C70).
    #[test]
    fn day_number_0x00a35c40_adds_28_days_a_month() {
        assert_eq!(day_number(0, 1, 1), 0);
        assert_eq!(day_number(0, 2, 1), 28);
        assert_eq!(day_number(0, 6, 1), 140);
        assert_eq!(day_number(0, 12, 1), 308);
    }

    /// A month outside 1 to 12, 0 included (its month - 1 wraps past the bound at 0x00A35C62), adds 0x8C days, month 6's
    /// (0x00A35C75).
    #[test]
    fn day_number_0x00a35c40_counts_a_month_outside_1_to_12_as_6() {
        for month in [0, 13, 99, u32::MAX] {
            assert_eq!(day_number(0, month, 1), 140, "month {month}");
            assert_eq!(day_number(2, month, 3), 2 * 336 + 140 + 2, "month {month}");
        }
    }

    /// A day 1 to 28 adds day - 1 (0x00A35C86).
    #[test]
    fn day_number_0x00a35c40_adds_the_day_less_one() {
        assert_eq!(day_number(0, 1, 1), 0);
        assert_eq!(day_number(0, 1, 2), 1);
        assert_eq!(day_number(0, 1, 28), 27);
    }

    /// A day outside 1 to 28, 0 included (its day - 1 wraps), adds nothing (0x00A35C84 to the RET): the date counts as the
    /// month's first.
    #[test]
    fn day_number_0x00a35c40_adds_nothing_for_a_day_outside_1_to_28() {
        for day in [0, 29, 31, u32::MAX] {
            assert_eq!(day_number(0, 3, day), 56, "day {day}");
            assert_eq!(day_number(5, 3, day), day_number(5, 3, 1), "day {day}");
        }
    }

    /// The year's days, the month's and the day's add up, and `SetDateTime` (0x00A35E80) takes the sum as whole days
    /// before the time of day.
    #[test]
    fn day_number_0x00a35c40_adds_the_three_parts() {
        assert_eq!(day_number(1340, 6, 1), 450_380);
        assert_eq!(day_number(3, 4, 5), 3 * 336 + 3 * 28 + 4);
        assert_eq!(day_number(40_000, 0, 0), 450_240 + 140);
        assert_eq!(
            date_time_ms(3, 4, 5, 1, 0, 0, 7),
            (3 * 336 + 3 * 28 + 4) * DAY_MS + 300_000 + 7
        );
    }

    /// An hour below 24 adds hour x the minutes an hour has x 60,000 ms (0x00A35C9C, 0x00A35C9F).
    #[test]
    fn milliseconds_of_day_0x00a35c90_counts_an_hour_as_minutes_per_hour_minutes() {
        assert_eq!(milliseconds_of_day(0, 0, 0, 0), 0);
        assert_eq!(
            milliseconds_of_day(1, 0, 0, 0),
            HOUR_LENGTH.minutes_per_hour * MINUTE_MS
        );
        assert_eq!(milliseconds_of_day(1, 0, 0, 0), 300_000);
        assert_eq!(milliseconds_of_day(23, 0, 0, 0), 6_900_000);
    }

    /// An hour of 24 or more counts as hour 23 (0x00A35CA7).
    #[test]
    fn milliseconds_of_day_0x00a35c90_counts_an_hour_above_23_as_23() {
        for hour in [24, 25, 1000, u32::MAX] {
            assert_eq!(milliseconds_of_day(hour, 0, 0, 0), 6_900_000, "hour {hour}");
            assert_eq!(
                milliseconds_of_day(hour, 0, 0, 0),
                milliseconds_of_day(23, 0, 0, 0),
                "hour {hour}"
            );
        }
    }

    /// A minute below 60 adds 60,000 ms each (0x00A35CB6).
    #[test]
    fn milliseconds_of_day_0x00a35c90_adds_60000_ms_a_minute() {
        assert_eq!(milliseconds_of_day(0, 1, 0, 0), 60_000);
        assert_eq!(milliseconds_of_day(0, 59, 0, 0), 3_540_000);
    }

    /// A minute of 60 or more counts as minute 59 (0x00A35CC0).
    #[test]
    fn milliseconds_of_day_0x00a35c90_counts_a_minute_above_59_as_59() {
        for minute in [60, 61, 1000, u32::MAX] {
            assert_eq!(milliseconds_of_day(0, minute, 0, 0), 3_540_000, "minute {minute}");
        }
    }

    /// A second below 60 adds 1,000 ms each (0x00A35CCE).
    #[test]
    fn milliseconds_of_day_0x00a35c90_adds_1000_ms_a_second() {
        assert_eq!(milliseconds_of_day(0, 0, 1, 0), 1000);
        assert_eq!(milliseconds_of_day(0, 0, 59, 0), 59_000);
    }

    /// A second of 60 or more counts as 56 s, not 59 (0x00A35CE3): less than second 59.
    #[test]
    fn milliseconds_of_day_0x00a35c90_counts_a_second_above_59_as_56() {
        for second in [60, 61, 1000, u32::MAX] {
            assert_eq!(milliseconds_of_day(0, 0, second, 0), 56_000, "second {second}");
        }
        assert!(milliseconds_of_day(0, 0, 60, 0) < milliseconds_of_day(0, 0, 59, 0));
    }

    /// The parts and the milliseconds, signed, add as 32-bit and wrap (0x00A35CDA, 0x00A35CE8).
    #[test]
    fn milliseconds_of_day_0x00a35c90_adds_ms_signed_and_wraps() {
        assert_eq!(milliseconds_of_day(1, 2, 3, 4), 300_000 + 120_000 + 3000 + 4);
        assert_eq!(milliseconds_of_day(99, 99, 99, 5), 6_900_000 + 3_540_000 + 56_000 + 5);
        assert_eq!(milliseconds_of_day(0, 0, 1, -1500), -500);
        assert_eq!(milliseconds_of_day(0, 0, 0, i32::MAX), i32::MAX);
        assert_eq!(milliseconds_of_day(0, 0, 1, i32::MAX), i32::MIN + 999);
        assert_eq!(
            milliseconds_of_day(23, 59, 59, i32::MAX),
            i32::MAX.wrapping_add(6_900_000 + 3_540_000 + 59_000)
        );
    }

    /// `SetDateTime` (0x00A35E80) puts the time of day after the date's whole days; a negative time of day takes from them.
    #[test]
    fn milliseconds_of_day_0x00a35c90_follows_the_days_in_set_date_time() {
        assert_eq!(
            date_time_ms(1340, 6, 1, 23, 59, 56, 0),
            450_380 * DAY_MS + i64::from(milliseconds_of_day(23, 59, 56, 0))
        );
        assert_eq!(date_time_ms(0, 1, 2, 0, 0, 0, -1), DAY_MS - 1);
        assert_eq!(
            date_time_ms(0, 1, 1, 24, 60, 60, 7),
            i64::from(6_900_000 + 3_540_000 + 56_000 + 7)
        );
    }

    /// `Stub::ClearByte_0x84` (0x007CD350), called by `GameMode::OnPausedChanged` (0x006946E0) on the module's tutorial
    /// control (+0x498) as the game goes on, clears the control's +0x84: it no longer holds the pause.
    #[test]
    fn clear_byte_0x84_0x007cd350_clears_the_tutorial_controls_pause_on_an_unpause() {
        let mut w = World::default();
        w.set_paused(true);
        w.interface.tutorials.paused = true;
        assert!(w.set_paused(false));
        assert!(!w.paused());
        assert!(!w.interface.tutorials.paused);
    }

    /// The one byte +0x84 is written (0x007CD350) and nothing else of the control: its pages, `Enabled` (+0x74), the
    /// `ShowTutorials` option and the training step it waits on are as they were.
    #[test]
    fn clear_byte_0x84_0x007cd350_writes_nothing_else_of_the_control() {
        let mut w = World::default();
        w.set_paused(true);
        w.interface.tutorials.paused = true;
        w.interface.tutorials.enabled = false;
        w.interface.tutorials.show = false;
        let entries = w.interface.tutorials.entries.len();
        assert!(w.set_paused(false));
        assert!(!w.interface.tutorials.paused);
        assert!(!w.interface.tutorials.enabled);
        assert!(!w.interface.tutorials.show);
        assert_eq!(w.interface.tutorials.entries.len(), entries);
        assert!(w.interface.tutorials.waiting.is_none());
        assert_eq!(w.interface.training_mode, 0);
    }

    /// `GameMode::OnPausedChanged` (0x006946E0) reaches it only when `paused` is false: a pause leaves the byte set, and
    /// an unpause `SetPaused` refuses in a training mode (0x005D6780..0x005D67AF) never reaches the mode, so leaves it too.
    #[test]
    fn clear_byte_0x84_0x007cd350_is_reached_only_on_an_unpause() {
        let mut w = World::default();
        w.interface.tutorials.paused = true;
        assert!(w.set_paused(true));
        assert!(w.paused());
        assert!(w.interface.tutorials.paused);
        w.interface.training_mode = 1;
        assert!(!w.set_paused(false));
        assert!(w.paused());
        assert!(w.interface.tutorials.paused);
    }

    /// `GameModeController::OnPausedChanged` (0x006402F0) forwards to the current mode (slot +0x3C at 0x006402FC). Every
    /// shipped mode inherits `GameMode::OnPausedChanged` (0x006946E0) or calls it (explore's 0x0070B950), so an unpause
    /// clears the tutorial control's +0x84 in every mode.
    #[test]
    fn on_paused_changed_0x006402f0_clears_the_tutorial_pause_in_every_mode() {
        use crate::gui::GameMode;
        for mode in [
            GameMode::Explore,
            GameMode::Combat,
            GameMode::Dead,
            GameMode::Gui,
            GameMode::Dialog,
            GameMode::Cutscene,
            GameMode::FlyCam,
            GameMode::Fixed,
            GameMode::Pregame,
            GameMode::Loading,
            GameMode::Movie,
            GameMode::CharGen,
            GameMode::PartyPicker,
        ] {
            let mut w = World::default();
            w.interface.game_mode = mode;
            w.set_paused(true);
            w.interface.tutorials.paused = true;
            assert!(w.set_paused(false), "{mode:?}");
            assert!(!w.interface.tutorials.paused, "{mode:?}");
        }
    }

    /// `CClientExoApp::SetPaused` drops a call that changes nothing (0x005D677A) before it reaches
    /// `GameModeController::OnPausedChanged` (0x006402F0): asking a running game to go on leaves the tutorial control's
    /// +0x84 as it was.
    #[test]
    fn on_paused_changed_0x006402f0_is_not_reached_without_a_change() {
        let mut w = World::default();
        assert!(!w.paused());
        w.interface.tutorials.paused = true;
        assert!(w.set_paused(false));
        assert!(w.interface.tutorials.paused);
    }

    /// `CClientExoApp::SetPaused` 0x005D6740: a pause that goes through stops the world (SetWorldClocksStopped 0x005D67D7):
    /// no creature and no client update runs; the unpause lets them go again. The flag is stored (slot +0x54 at
    /// 0x005D69E4), so the next call compares against it.
    #[test]
    fn set_paused_0x005d6740_stops_and_restarts_the_world() {
        let mut w = World::default();
        assert!(!w.update_held(1) && !w.client_update_held());
        assert!(w.set_paused(true));
        assert!(w.paused());
        assert!(w.update_held(1) && w.client_update_held());
        assert!(w.set_paused(false));
        assert!(!w.paused());
        assert!(!w.update_held(1) && !w.client_update_held());
    }

    /// 0x005D6782: the training mode's refusal is only of an unpause; a pause in one goes through.
    #[test]
    fn set_paused_0x005d6740_a_training_mode_never_refuses_a_pause() {
        let mut w = World::default();
        w.interface.training_mode = 2;
        assert!(w.set_paused(true));
        assert!(w.paused());
        assert!(w.interface.movie_calls.is_empty(), "no popup refreshed");
    }

    /// 0x005D6791..0x005D67AF: with no training mode an unpause goes through, the tutorial control untouched but its
    /// paused byte (the mode's OnPausedChanged).
    #[test]
    fn set_paused_0x005d6740_an_unpause_outside_training_goes_through() {
        let mut w = World::default();
        w.set_paused(true);
        assert!(w.set_paused(false));
        assert!(!w.paused());
        assert!(w.interface.movie_calls.is_empty());
    }

    /// Every event waiting dropped, so a test sees only what comes after.
    fn drain_events(w: &mut World) {
        while w.next_due_to().is_some() {}
    }

    /// The events due, each as its kind and ints.
    fn due_events(w: &mut World) -> Vec<(i32, Vec<i32>)> {
        let mut due = Vec::new();
        while let Some((_, q)) = w.next_due_to() {
            due.push((q.event.kind, q.event.ints));
        }
        due
    }

    /// `GameModeController::SwitchMode` (0x00641D30): a take that answers no request (`JZ` at 0x00641D90) switches nothing,
    /// records no mode left and sends no event 60.
    #[test]
    fn switch_mode_0x00641d30_with_no_request_taken_switches_nothing() {
        let mut w = World::default();
        w.switch_mode(GameMode::Dialog, true);
        w.switch_mode(GameMode::Explore, true);
        drain_events(&mut w);
        let left = w.interface.previous_game_mode;
        w.tick(1.0);
        assert_eq!(w.interface.game_mode, GameMode::Explore);
        assert_eq!(w.interface.previous_game_mode, left);
        assert!(due_events(&mut w).is_empty());
    }

    /// `SwitchMode` (0x00641D30): the mode left is kept (+0x88, 0x00641DA4), and event 60 goes to the module from the module,
    /// object 0 the module, int 0 the mode entered and int 1 the mode left (0x00641F19..0x00641F72).
    #[test]
    fn switch_mode_0x00641d30_records_the_mode_left_and_tells_the_module() {
        let mut w = World::default();
        drain_events(&mut w);
        w.interface.set_game_mode(GameMode::Movie, false);
        w.tick(1.0);
        assert_eq!(w.interface.game_mode, GameMode::Movie);
        assert_eq!(w.interface.previous_game_mode, GameMode::Explore);
        let module = w.module();
        let (to, q) = w.next_due_to().expect("event 60");
        assert_eq!(to, module);
        assert_eq!(q.event.kind, GAMEMODE_CHANGE);
        assert_eq!((q.event.target, q.event.creator), (module, module));
        assert_eq!(q.event.objects, [module]);
        assert_eq!(q.event.ints, [GameMode::Movie as i32, GameMode::Explore as i32]);
    }

    /// `GameModeGUI::Enter` (0x007187D0): mode 3 is the current one, the base enter run (`GameMode::Enter` at 0x00718813: the
    /// band pass asked, the mode's entries counted), and the switch tells the module with event 60, ints 3 and the mode left.
    #[test]
    fn game_mode_gui_enter_0x007187d0_makes_3_current_and_tells_the_module() {
        let mut w = World::default();
        w.switch_mode(GameMode::Combat, true);
        drain_events(&mut w);
        w.band_pass_due = false;
        let entries = w.interface.mode_entries;
        w.enter_gui_mode(false);
        assert_eq!(w.interface.game_mode, GameMode::Gui);
        assert_eq!(GameMode::Gui as i32, 3);
        assert_eq!(w.interface.previous_game_mode, GameMode::Combat);
        assert!(w.band_pass_due, "GameMode::Enter asks the band pass");
        assert_eq!(w.interface.mode_entries, entries.wrapping_add(1));
        assert_eq!(
            due_events(&mut w),
            [(GAMEMODE_CHANGE, vec![GameMode::Gui as i32, GameMode::Combat as i32])]
        );
    }

    /// 0x00718869..0x00718870: the enter keeps whether the game was paused (+0x94), which the leave reads (0x007189A4):
    /// entered unpaused, the leave unpauses; entered paused, the pause stays.
    #[test]
    fn game_mode_gui_enter_0x007187d0_keeps_whether_the_game_was_paused() {
        let mut w = World::default();
        w.enter_gui_mode(false);
        assert!(!w.interface.gui_was_paused);
        assert!(w.leave_gui_mode(), "entered unpaused: the leave unpauses");
        w.enter_gui_mode(true);
        assert!(w.interface.gui_was_paused);
        assert!(!w.leave_gui_mode(), "entered paused: the pause stays");
    }

    /// 0x00718808: the enter clears the mode's finished byte (`SetFinished(0)` through the data's slot +0x54), so while the
    /// screen is open a base request waits in the base slot across the controller's updates (`IsFinished` 0x00718730).
    #[test]
    fn game_mode_gui_enter_0x007187d0_clears_finished_so_a_base_request_waits() {
        let mut w = World::default();
        w.enter_gui_mode(false);
        assert!(!w.interface.takes_base_request_now(), "not finished");
        w.switch_mode(GameMode::Combat, false);
        w.tick(1.0);
        assert_eq!(w.interface.game_mode, GameMode::Gui);
        assert_eq!(w.interface.base_mode, GameMode::Combat);
    }

    /// A second enter while the mode is 3 is no switch (the controller drops an unforced request for the current mode,
    /// 0x00640C80): no event, and the pause kept at the first enter stands.
    #[test]
    fn game_mode_gui_enter_0x007187d0_a_second_screen_is_no_second_enter() {
        let mut w = World::default();
        w.enter_gui_mode(false);
        drain_events(&mut w);
        w.enter_gui_mode(true);
        assert!(due_events(&mut w).is_empty());
        assert!(!w.interface.gui_was_paused, "the first enter's record stands");
        assert_eq!(w.interface.previous_game_mode, GameMode::Explore);
    }

    /// `SwitchMode` (0x00641D30): every switch into a mode clears the camera rig's records (`ClearBehaviours` 0x006C4410 at
    /// 0x00641E7E), so the explore orbit is gone until `ApplyOrbit` (0x0076EFA0) starts it again; a switch back to explore
    /// clears it too.
    #[test]
    fn switch_mode_0x00641d30_clears_the_rigs_orbit() {
        let mut w = World::default();
        w.interface.rig_orbit = true;
        w.interface.set_game_mode(GameMode::Movie, false);
        w.tick(1.0);
        assert_eq!(w.interface.game_mode, GameMode::Movie);
        assert!(!w.interface.rig_orbit);
        w.interface.rig_orbit = true;
        w.interface.set_game_mode(GameMode::Explore, false);
        w.tick(1.0);
        assert_eq!(w.interface.game_mode, GameMode::Explore);
        assert!(!w.interface.rig_orbit);
    }

    /// `SwitchMode` (0x00641D30) then `ApplyOrbit` (0x0076EFA0): the first explore update after a switch starts the orbit
    /// (`StartOrbit` 0x006C4790: the far pitch +0x50 is the pitch +0x20, 0x006C49E5); the next update, the orbit held (the
    /// `JNZ` at 0x0076EFC4), leaves the far pitch as the tilt moved on from it.
    #[test]
    fn apply_orbit_0x0076efa0_starts_the_orbit_once_after_a_switch() {
        let mut w = World::default();
        let mut camera = crate::camera::Camera {
            pitch: 0.75,
            far_pitch: 0.25,
            ..Default::default()
        };
        camera.apply_orbit(&mut w.interface.rig_orbit);
        w.interface.set_game_mode(GameMode::Movie, false);
        w.tick(1.0);
        w.interface.set_game_mode(GameMode::Explore, false);
        w.tick(1.0);
        camera.pitch = 0.5;
        camera.apply_orbit(&mut w.interface.rig_orbit);
        assert_eq!(camera.far_pitch, 0.5);
        camera.pitch = 1.0;
        camera.apply_orbit(&mut w.interface.rig_orbit);
        assert_eq!(camera.far_pitch, 0.5);
        assert!(w.interface.rig_orbit);
    }

    /// `SwitchMode` (0x00641D30): no switch, no clear: a take that answers no request leaves the rig's orbit held.
    #[test]
    fn switch_mode_0x00641d30_without_a_switch_keeps_the_rigs_orbit() {
        let mut w = World::default();
        w.interface.rig_orbit = true;
        w.tick(1.0);
        assert_eq!(w.interface.game_mode, GameMode::Explore);
        assert!(w.interface.rig_orbit);
    }

    /// `SwitchMode` (0x00641D30) leaves the old mode (slot +0x1C, 0x00641DB0) before it enters the new (slot +0x18,
    /// 0x00641E8B): the leave runs while the mode is still the old one.
    #[test]
    fn switch_mode_0x00641d30_leaves_the_old_mode_before_entering_the_new() {
        let mut w = World::default();
        w.switch_mode(GameMode::Dialog, true);
        w.interface.set_game_mode(GameMode::Movie, false);
        let mut during = None;
        w.leave_dialogue_with(|w| during = Some(w.interface.game_mode));
        assert_eq!(during, Some(GameMode::Dialog));
        assert_eq!(w.interface.game_mode, GameMode::Movie);
    }

    /// `SwitchMode` (0x00641D30): a base-slot request replaced by the second take (0x00641DE9) is replaced by the oldest
    /// request the leave filed, the later ones waiting.
    #[test]
    fn switch_mode_0x00641d30_second_take_is_the_oldest_request_the_leave_filed() {
        let mut w = World::default();
        w.switch_mode(GameMode::Dialog, true);
        assert!(w.interface.mode_requests.is_empty());
        w.leave_dialogue_with(|w| {
            w.interface.set_game_mode(GameMode::Movie, false);
            w.interface.set_game_mode(GameMode::Gui, false);
        });
        assert_eq!(w.interface.game_mode, GameMode::Movie);
        assert_eq!(
            w.interface.mode_requests.iter().map(|r| r.mode).collect::<Vec<_>>(),
            [GameMode::Gui]
        );
    }

    /// `SwitchMode` (0x00641D30): a request taken from the stack gets no second take (the byte tested at 0x00641DB2 set), so
    /// a request its leave filed waits for the next take.
    #[test]
    fn switch_mode_0x00641d30_a_stack_request_gets_no_second_take() {
        let mut w = World::default();
        w.switch_mode(GameMode::Dialog, true);
        w.interface.set_game_mode(GameMode::Movie, false);
        w.leave_dialogue_with(|w| w.interface.set_game_mode(GameMode::Gui, false));
        assert_eq!(w.interface.game_mode, GameMode::Movie);
        assert_eq!(
            w.interface.mode_requests.iter().map(|r| r.mode).collect::<Vec<_>>(),
            [GameMode::Gui]
        );
    }

    /// `SwitchMode` (0x00641D30) zeroes the base slot's force word (+0x94, 0x00641EB7) when the request that stands came
    /// from the base slot, a force the old mode's leave set included; when the second take replaced it with a stack request,
    /// the from-the-stack byte it rewrote is set (0x00641EB0) and the word is kept.
    #[test]
    fn switch_mode_0x00641d30_zeroes_the_base_force_only_for_a_base_slot_request() {
        let mut w = World::default();
        w.switch_mode(GameMode::Dialog, true);
        w.leave_dialogue_with(|w| w.interface.set_game_mode(GameMode::Explore, true));
        assert_eq!(w.interface.game_mode, GameMode::Explore);
        assert!(!w.interface.base_force);

        let mut w = World::default();
        w.switch_mode(GameMode::Dialog, true);
        w.interface.set_game_mode(GameMode::Combat, true);
        w.leave_dialogue_with(|w| w.interface.set_game_mode(GameMode::Movie, false));
        assert_eq!(w.interface.game_mode, GameMode::Movie);
        assert_eq!(
            (w.interface.base_mode, w.interface.base_force),
            (GameMode::Combat, true)
        );
    }

    /// `SwitchMode` (0x00641D30) to no mode (-1, the base slot's GM_INVALID): no mode is entered (0x00641E50..0x00641E69, so
    /// `GameMode::Enter`'s band pass is not asked), and event 60 is sent all the same, int 0 -1.
    #[test]
    fn switch_mode_0x00641d30_to_no_mode_enters_none_but_tells_the_module() {
        let mut w = World::default();
        w.switch_mode(GameMode::Dialog, true);
        drain_events(&mut w);
        w.interface.set_game_mode(GameMode::Invalid, false);
        w.band_pass_due = false;
        w.leave_dialogue();
        assert_eq!(w.interface.game_mode, GameMode::Invalid);
        assert!(!w.band_pass_due);
        assert_eq!(
            due_events(&mut w),
            [(GAMEMODE_CHANGE, vec![GameMode::Invalid as i32, GameMode::Dialog as i32])]
        );

        let mut w = World::default();
        w.switch_mode(GameMode::Dialog, true);
        w.band_pass_due = false;
        w.leave_dialogue();
        assert_eq!(w.interface.game_mode, GameMode::Explore);
        assert!(w.band_pass_due, "a mode entered asks the band pass");
    }

    /// `GameModeLoading::Enter` (0x006C5950) runs `GameMode::Enter` (0x00694AE0, the CALL at 0x006C595A): entering the loading
    /// mode asks the band pass and seeds the mode's idle cursor, and a forced re-entry does both again and clears the
    /// interruptible byte (+0x148, 0x006C5966) and the LOD gate (+0x14B, 0x006C5953) again.
    #[test]
    fn game_mode_loading_enter_0x006c5950_runs_the_base_enter_each_time() {
        let mut w = World {
            band_pass_due: false,
            ..World::default()
        };
        let entries = w.interface.mode_entries;
        w.switch_mode(GameMode::Loading, true);
        assert_eq!(w.interface.game_mode, GameMode::Loading);
        assert!(w.band_pass_due, "the base enter asks the band pass");
        assert_eq!(w.interface.mode_entries, entries.wrapping_add(1));

        w.band_pass_due = false;
        w.interface.loading.interruptible = true;
        w.set_loading_lod();
        w.switch_mode(GameMode::Loading, true);
        assert!(w.band_pass_due, "a forced re-entry enters again");
        assert_eq!(w.interface.mode_entries, entries.wrapping_add(2));
        assert!(!w.interface.loading.interruptible);
        assert!(!w.interface.loading_lod);
    }

    /// `GameMode::Enter` (0x00694AE0): a mode whose +0x68 is set turns the save proxy's flag off (0x00694BB0), whatever
    /// it was.
    #[test]
    fn game_mode_enter_0x00694ae0_turns_saving_off_in_the_modes_that_disable_it() {
        for mode in [
            GameMode::Combat,
            GameMode::Dialog,
            GameMode::Cutscene,
            GameMode::Dead,
            GameMode::Movie,
        ] {
            let mut w = World::default();
            w.interface.saving_flag = true;
            w.switch_mode(mode, true);
            assert_eq!(w.interface.game_mode, mode);
            assert!(!w.interface.saving_flag, "{mode:?}");
        }
    }

    /// `GameMode::Enter` (0x00694AE0): explore, +0x68 clear and +0x69 set, turns the flag on (0x00694BC8).
    #[test]
    fn game_mode_enter_0x00694ae0_turns_saving_on_entering_explore() {
        let mut w = World::default();
        w.switch_mode(GameMode::Combat, true);
        assert!(!w.interface.saving_flag);
        w.switch_mode(GameMode::Explore, true);
        assert_eq!(w.interface.game_mode, GameMode::Explore);
        assert!(w.interface.saving_flag);
    }

    /// `GameMode::Enter` (0x00694AE0): with neither byte set the flag is not written (the JZ at 0x00694BBA), so the GUI
    /// mode keeps what the mode before it left, off over combat and on over explore.
    #[test]
    fn game_mode_enter_0x00694ae0_leaves_saving_alone_in_a_mode_setting_neither_byte() {
        let mut w = World::default();
        w.switch_mode(GameMode::Combat, true);
        w.switch_mode(GameMode::Gui, true);
        assert_eq!(w.interface.game_mode, GameMode::Gui);
        assert!(!w.interface.saving_flag);
        w.leave_gui_mode();
        w.switch_mode(GameMode::Explore, true);
        w.switch_mode(GameMode::Gui, true);
        assert_eq!(w.interface.game_mode, GameMode::Gui);
        assert!(w.interface.saving_flag);
        assert_eq!(crate::game_modes::screens::mode_saving(GameMode::Gui), None);
    }

    /// `GameMode::Enter` (0x00694AE0) sets the band pass timer to -1 (0x00694B99) on every enter, a forced enter of the
    /// mode already current included.
    #[test]
    fn game_mode_enter_0x00694ae0_asks_the_band_pass_on_every_enter() {
        let mut w = World {
            band_pass_due: false,
            ..World::default()
        };
        w.switch_mode(GameMode::Combat, true);
        assert!(w.band_pass_due);
        w.band_pass_due = false;
        w.switch_mode(GameMode::Combat, true);
        assert_eq!(w.interface.game_mode, GameMode::Combat);
        assert!(w.band_pass_due, "the same mode forced again is entered again");
        // A switch to no mode enters none (0x00641E50), so asks none.
        w.switch_mode(GameMode::Dialog, true);
        w.interface.set_game_mode(GameMode::Invalid, false);
        w.band_pass_due = false;
        w.leave_dialogue();
        assert_eq!(w.interface.game_mode, GameMode::Invalid);
        assert!(!w.band_pass_due);
    }

    /// `GameMode::Enter` (0x00694AE0) seeds the idle cursor (+0x74 at 0x00694BE0, +0x78/+0x7C at 0x00694C02) once for each
    /// enter: the count goes up by one each time, a forced enter of the current mode included; a switch to no mode enters
    /// none (0x00641E50) and leaves it.
    #[test]
    fn game_mode_enter_0x00694ae0_counts_each_enter_for_the_idle_cursor() {
        let mut w = World::default();
        let n = w.interface.mode_entries;
        w.switch_mode(GameMode::Combat, true);
        assert_eq!(w.interface.mode_entries, n + 1);
        w.switch_mode(GameMode::Combat, true);
        assert_eq!(w.interface.game_mode, GameMode::Combat);
        assert_eq!(w.interface.mode_entries, n + 2);
        w.switch_mode(GameMode::Dialog, true);
        assert_eq!(w.interface.game_mode, GameMode::Dialog);
        assert_eq!(w.interface.mode_entries, n + 3);
        w.interface.set_game_mode(GameMode::Invalid, false);
        w.leave_dialogue();
        assert_eq!(w.interface.game_mode, GameMode::Invalid);
        assert_eq!(w.interface.mode_entries, n + 3);
    }

    /// `GameModeController::Update` (0x00641F90) runs `SwitchMode` first (0x00641F9A): a request filed is switched to at the
    /// next update, not before it.
    #[test]
    fn game_mode_controller_update_0x00641f90_takes_a_waiting_request_first() {
        let mut w = World::default();
        w.interface.set_game_mode(GameMode::PartyPicker, false);
        assert_eq!(w.interface.game_mode, GameMode::Explore);
        w.tick(1.0);
        assert_eq!(w.interface.game_mode, GameMode::PartyPicker);
        assert!(w.interface.mode_requests.is_empty());
    }

    /// `GameModeController::Update` (0x00641F90) runs the world's pass (0x00641FC0, 0x00641FD1) only where the mode's slot
    /// 18 (+0x48, 0x00641FAB) answers true.
    #[test]
    fn game_mode_controller_update_0x00641f90_runs_the_world_only_where_the_mode_does() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        for (mode, runs) in [
            (GameMode::Explore, true),
            (GameMode::Combat, true),
            (GameMode::Dialog, true),
            (GameMode::Gui, true),
            (GameMode::Dead, true),
            (GameMode::Pregame, true),
            (GameMode::FlyCam, true),
            (GameMode::Cutscene, false),
            (GameMode::Loading, false),
            (GameMode::Movie, false),
            (GameMode::CharGen, false),
            (GameMode::PartyPicker, false),
            (GameMode::Fixed, false),
        ] {
            assert_eq!(mode.runs_world(), runs, "{mode:?}");
            w.interface.game_mode = mode;
            assert_eq!(w.update_held(c), !runs, "{mode:?}");
            assert_eq!(w.client_update_held(), !runs, "{mode:?}");
        }
    }

    /// `GameModeController::Update` (0x00641F90) asks the mode after `SwitchMode` (0x00641F9F reads +0x74 again): the frame
    /// whose take enters the party picker runs no world pass, and the frame whose take leaves it for explore runs one.
    #[test]
    fn game_mode_controller_update_0x00641f90_asks_the_mode_after_the_switch() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
        assert!(!w.update_held(c));
        w.interface.set_game_mode(GameMode::PartyPicker, false);
        w.tick(1.0);
        assert!(w.update_held(c), "entered this frame, no world pass");
        w.interface.finish_party_picker();
        w.tick(2.0);
        assert_eq!(w.interface.game_mode, GameMode::Explore);
        assert!(!w.update_held(c), "left this frame, the world pass runs");
    }

    /// `SwitchMode` (0x00641D30): a second take (0x00641DE9) whose stack requests were all dropped falls to the base slot as
    /// the old mode's leave left it (`TakeRequest` 0x00640D17), and that request replaces the first (0x00641DF2), its force
    /// word zeroed (0x00641EB7).
    #[test]
    fn switch_mode_0x00641d30_second_take_falls_to_the_base_slot_the_leave_left() {
        let mut w = World::default();
        w.switch_mode(GameMode::Dialog, true);
        drain_events(&mut w);
        w.leave_dialogue_with(|w| {
            // Not forced and for the mode being left: the take drops it.
            w.interface.set_game_mode(GameMode::Dialog, false);
            w.interface.set_game_mode(GameMode::Combat, true);
        });
        assert_eq!(w.interface.game_mode, GameMode::Combat);
        assert!(w.interface.mode_requests.is_empty());
        assert!(!w.interface.base_force);
        assert_eq!(
            due_events(&mut w),
            [(GAMEMODE_CHANGE, vec![GameMode::Combat as i32, GameMode::Dialog as i32])]
        );
    }

    /// `SwitchMode` (0x00641D30) clears the waiting requests (`ClearRequests`, 0x00641EAB) after the enter of the pregame mode
    /// (8, 0x00641EA7) and of the loading mode (9) unless its kind is 3 (0x00641EA0); any other mode keeps them.
    #[test]
    fn switch_mode_0x00641d30_clears_the_requests_for_pregame_and_a_load_not_of_kind_3() {
        for (mode, kind, kept) in [
            (GameMode::Pregame, 0, 0),
            (GameMode::Loading, 7, 0),
            (GameMode::Loading, 3, 1),
            (GameMode::Gui, 0, 1),
        ] {
            let mut w = World::default();
            w.switch_mode(GameMode::Dialog, true);
            w.interface.set_game_mode(mode, false);
            w.interface.set_game_mode(GameMode::Movie, false);
            w.interface.loading_kind = kind;
            w.leave_dialogue();
            assert_eq!(w.interface.game_mode, mode);
            assert_eq!(w.interface.mode_requests.len(), kept, "{mode:?} kind {kind}");
        }
    }

    /// `SwitchMode` (0x00641D30) calls the GUI system's `OnGameModeChanged` after the enter (0x00641ED4) and before event 60
    /// (0x00641F72): the HUD is the new mode's when the event is delivered.
    #[test]
    fn switch_mode_0x00641d30_tells_the_gui_system_before_the_event() {
        use crate::gui::views::Hud;
        let mut w = World::default();
        w.switch_mode(GameMode::Dialog, true);
        drain_events(&mut w);
        w.interface.set_game_mode(GameMode::Movie, false);
        w.leave_dialogue();
        assert_eq!((w.interface.hud, w.interface.hud_closed), (Hud::Down, true));
        assert_eq!(due_events(&mut w).len(), 1);

        let mut w = World::default();
        w.switch_mode(GameMode::Dialog, true);
        drain_events(&mut w);
        w.leave_dialogue();
        assert_eq!(w.interface.game_mode, GameMode::Explore);
        assert_eq!((w.interface.hud, w.interface.hud_closed), (Hud::Up, false));
        assert_eq!(due_events(&mut w).len(), 1);
    }

    /// `SwitchMode` (0x00641D30) with no module (`GetModule` 0 at 0x00641EE7): the switch is made, no event 60 sent.
    #[test]
    fn switch_mode_0x00641d30_with_no_module_sends_no_event() {
        let mut w = World::default();
        drain_events(&mut w);
        w.module = OBJECT_INVALID;
        w.interface.set_game_mode(GameMode::Movie, false);
        w.tick(1.0);
        assert_eq!(w.interface.game_mode, GameMode::Movie);
        assert!(due_events(&mut w).is_empty());
    }

    /// `GameModeController::TakeRequest` (0x00640C60), the gate at 0x00640C80..0x00640CC1: under a cutscene (no base mode,
    /// not finished, not interruptible) a request waits across updates; under a base mode the update takes it.
    #[test]
    fn take_request_0x00640c60_waits_under_a_cutscene_and_takes_under_a_base_mode() {
        let mut w = World::default();
        w.switch_mode(GameMode::Cutscene, true);
        w.interface.set_game_mode(GameMode::Movie, false);
        w.tick(1.0);
        w.tick(2.0);
        assert_eq!(w.interface.game_mode, GameMode::Cutscene);
        assert_eq!(w.interface.mode_requests.len(), 1);

        let mut w = World::default();
        assert_eq!(w.interface.game_mode, GameMode::Explore);
        w.interface.set_game_mode(GameMode::Movie, false);
        w.tick(1.0);
        assert_eq!(w.interface.game_mode, GameMode::Movie);
    }

    /// `TakeRequest` (0x00640C60) takes the oldest request on the stack (the back, 0x00640CDF, popped at 0x00640D0F) before
    /// the base slot; the requests behind it stay.
    #[test]
    fn take_request_0x00640c60_takes_the_oldest_stacked_request_first() {
        let mut w = World::default();
        w.switch_mode(GameMode::Dialog, true);
        w.interface.set_game_mode(GameMode::Movie, false);
        w.interface.set_game_mode(GameMode::Gui, false);
        w.interface.set_game_mode(GameMode::Combat, false);
        w.leave_dialogue();
        assert_eq!(w.interface.game_mode, GameMode::Movie);
        assert_eq!(w.interface.mode_requests.len(), 1);
        assert_eq!(w.interface.mode_requests[0].mode, GameMode::Gui);
    }

    /// `TakeRequest` (0x00640C60) with the stack empty takes the base slot (+0x8C, copied at 0x00640D17), which it does not
    /// empty: the base mode stands for the next take.
    #[test]
    fn take_request_0x00640c60_takes_the_base_slot_and_keeps_it() {
        let mut w = World::default();
        w.switch_mode(GameMode::Dialog, true);
        w.interface.set_game_mode(GameMode::Combat, false);
        w.leave_dialogue();
        assert_eq!(w.interface.game_mode, GameMode::Combat);
        assert_eq!(w.interface.base_mode, GameMode::Combat);
    }

    /// `TakeRequest` (0x00640C60): an unforced request for the current mode is dropped (0x00640D45). From the stack the take
    /// goes on to the next (0x00640D4C back to 0x00640C80); from the base slot it ends with nothing taken (0x00640D86).
    #[test]
    fn take_request_0x00640c60_drops_an_unforced_request_for_the_current_mode() {
        let mut w = World::default();
        w.switch_mode(GameMode::Dialog, true);
        w.interface.set_game_mode(GameMode::Dialog, false);
        w.interface.set_game_mode(GameMode::Movie, false);
        w.leave_dialogue();
        assert_eq!(w.interface.game_mode, GameMode::Movie);
        assert!(w.interface.mode_requests.is_empty());

        let mut w = World::default();
        drain_events(&mut w);
        w.interface.set_game_mode(GameMode::Explore, false);
        w.tick(1.0);
        assert_eq!(w.interface.game_mode, GameMode::Explore);
        assert!(w.next_due_to().is_none(), "no switch, no event 60");
    }

    /// `TakeRequest` (0x00640C60): a forced request (+8 set) is taken even for the current mode (0x00640D3E), so the mode is
    /// entered again and its change event raised.
    #[test]
    fn take_request_0x00640c60_takes_a_forced_request_for_the_current_mode() {
        let mut w = World::default();
        drain_events(&mut w);
        w.interface.set_game_mode(GameMode::Explore, true);
        w.tick(1.0);
        assert_eq!(w.interface.game_mode, GameMode::Explore);
        assert!(w.next_due_to().is_some(), "the switch's event 60");
    }

    /// `TakeRequest` (0x00640C60) asks the gate again after a drop (the loop to 0x00640C80): under a screen (interruptible,
    /// not finished) only the stack opened it, so once its one request, for the screen itself, is dropped, the take answers
    /// false (0x00640CC1 to 0x00640D86) and the base slot is not taken.
    #[test]
    fn take_request_0x00640c60_under_an_interruptible_mode_never_falls_to_the_base_slot() {
        let mut w = World::default();
        w.enter_gui_mode(false);
        assert_eq!(w.interface.game_mode, GameMode::Gui);
        w.interface.set_game_mode(GameMode::Gui, false);
        w.tick(1.0);
        assert_eq!(w.interface.game_mode, GameMode::Gui, "the screen stays");
        assert!(w.interface.mode_requests.is_empty(), "the request was dropped");
        w.tick(2.0);
        assert_eq!(w.interface.game_mode, GameMode::Gui);
    }

    /// `TakeRequest` (0x00640C60) under a finished mode: the gate stays open with the stack empty (0x00640C92), so dropping
    /// the only stacked request falls back to the base slot.
    #[test]
    fn take_request_0x00640c60_under_a_finished_mode_falls_to_the_base_slot_after_a_drop() {
        let mut w = World::default();
        w.switch_mode(GameMode::Dialog, true);
        w.interface.set_game_mode(GameMode::Dialog, false);
        w.leave_dialogue();
        assert_eq!(w.interface.game_mode, GameMode::Explore);
    }

    /// `TakeRequest` (0x00640C60): a conversation refused by `AcceptData` (false at 0x00640DC4, from the stack) is not taken;
    /// the take goes round again (0x00640DEC to 0x00640C70) to the next request, else, the mode finished, the base slot.
    #[test]
    fn take_request_0x00640c60_goes_on_past_a_refused_conversation() {
        let request = || crate::gui::ConversationRequest {
            owner: 7,
            other: crate::scripting::value::OBJECT_INVALID,
            tag: "talker".to_owned(),
            file: "talk".to_owned(),
            forced: false,
        };
        let mut w = World::default();
        w.switch_mode(GameMode::Cutscene, true);
        w.ask_conversation(request());
        w.interface.set_game_mode(GameMode::Movie, false);
        w.leave_cutscene();
        assert!(w.conversation.is_some(), "the conversation is the host's to start");
        assert_eq!(w.interface.game_mode, GameMode::Cutscene);
        w.refuse_conversation();
        assert_eq!(w.interface.game_mode, GameMode::Movie);

        let mut w = World::default();
        w.switch_mode(GameMode::Cutscene, true);
        w.ask_conversation(request());
        w.leave_cutscene();
        w.refuse_conversation();
        assert_eq!(w.interface.game_mode, GameMode::Explore, "the base slot");
    }

    /// `TakeRequest` (0x00640C60) asks the gate again after a refused `AcceptData` (0x00640DEC to 0x00640C70): under a screen
    /// (interruptible, not finished) with nothing left on the stack the take answers false (0x00640CC1), so the refused
    /// conversation does not close the screen for the base slot's mode.
    #[test]
    fn take_request_0x00640c60_refused_under_an_interruptible_mode_leaves_the_base_slot() {
        let mut w = World::default();
        w.enter_gui_mode(false);
        assert_eq!(w.interface.game_mode, GameMode::Gui);
        w.interface.mode_requests.push_back(crate::gui::ModeRequest {
            mode: GameMode::Dialog,
            force: true,
            cutscene: None,
            conversation: Some(crate::gui::ConversationRequest {
                owner: 7,
                other: crate::scripting::value::OBJECT_INVALID,
                tag: "talker".to_owned(),
                file: "talk".to_owned(),
                forced: false,
            }),
        });
        w.tick(1.0);
        assert!(w.conversation.is_some(), "the conversation is the host's to start");
        w.refuse_conversation();
        assert_eq!(w.interface.game_mode, GameMode::Gui, "the screen stays");
        assert_eq!(w.interface.base_mode, GameMode::Explore);
    }

    /// `TakeRequest` (0x00640C60) hands a stacked request's data to its mode before the switch (`AcceptData`, slot 5, at
    /// 0x00640DC4): a cut asked for during a conversation is the host's to play as the cutscene mode is entered.
    #[test]
    fn take_request_0x00640c60_hands_a_cut_over_with_its_request() {
        let mut w = World::default();
        w.switch_mode(GameMode::Dialog, true);
        w.load_cutscene("cut_a".to_owned(), Vec::new());
        assert_eq!(w.interface.game_mode, GameMode::Dialog);
        w.leave_dialogue();
        assert_eq!(w.interface.game_mode, GameMode::Cutscene);
        assert_eq!(w.cutscene.as_deref(), Some("cut_a"));
    }

    /// `HostilityRow::Load` (0x0064BD20) takes the row's group from 0x4043 (0x0064BD53) and adds every group of the list
    /// 0x4044 to it (`AddHostileGroup` at 0x0064BD80): each is hostile to the row's group, either way round.
    #[test]
    fn hostility_row_load_0x0064bd20_adds_every_listed_group_to_the_rows_group() {
        let mut w = World::default();
        w.restore_hostility(&[(12, vec![1, 4, 9])]);
        for lower in [1, 4, 9] {
            assert!(w.hostile(12, lower), "{lower} loaded");
            assert!(w.hostile(lower, 12), "{lower} loaded, asked the other way");
        }
        assert!(!w.hostile(12, 5));
    }

    /// A row without the list 0x4044, or with it empty, adds nothing (0x0064BD5F, the zero count at 0x0064BD71): its
    /// group is hostile to none.
    #[test]
    fn hostility_row_load_0x0064bd20_with_no_list_adds_nothing() {
        let mut w = World::default();
        w.restore_hostility(&[(12, Vec::new())]);
        for other in [0, 1, 2, 11, 13] {
            assert!(!w.hostile(12, other), "{other}");
        }
    }

    /// The list is added element by element in its order (0x0064BD73 to 0x0064BD8A), each by `AddHostileGroup`: out of
    /// order or repeated, every group is held once, so one not-hostile set takes a repeated one out.
    #[test]
    fn hostility_row_load_0x0064bd20_holds_an_unordered_list_with_repeats_once_each() {
        let mut w = World::default();
        w.restore_hostility(&[(12, vec![9, 4, 9, 1, 4])]);
        for lower in [1, 4, 9] {
            assert!(w.hostile(12, lower), "{lower} loaded");
        }
        w.set_hostile(12, 9, false);
        assert!(!w.hostile(12, 9));
        assert!(w.hostile(12, 4));
        assert!(w.hostile(12, 1));
    }

    /// Each saved row is loaded into its own new row (`GroupHostility::Load` 0x0064C310): what one row lists is hostile
    /// to its group alone, not to another row's.
    #[test]
    fn hostility_row_load_0x0064bd20_loads_each_row_on_its_own() {
        let mut w = World::default();
        w.restore_hostility(&[(10, vec![3]), (20, vec![5])]);
        assert!(w.hostile(10, 3));
        assert!(w.hostile(20, 5));
        assert!(!w.hostile(20, 3));
        assert!(!w.hostile(10, 5));
    }

    /// `AIMaster::ClearHostility` (0x0064BE80) frees and removes every row (0x0064BEA5 to 0x0064BEE7) and sizes the table to
    /// none (0x0064BEEE), as `GroupHostility::Load` does first: every pair set hostile before is not hostile, either way round.
    #[test]
    fn clear_hostility_0x0064be80_takes_out_every_row() {
        let mut w = World::default();
        w.set_hostile(18, 0, true);
        w.set_hostile(4, 18, true);
        w.set_hostile(10, 3, true);
        w.restore_hostility(&[]);
        for (a, b) in [(18, 0), (18, 4), (10, 3)] {
            assert!(!w.hostile(a, b), "{a} {b}");
            assert!(!w.hostile(b, a), "{b} {a}");
        }
    }

    /// The clear adds nothing back: the pairs a new matrix has hostile (GROUP_HOSTILE 1 to the player's 0 and to
    /// GROUP_FRIENDLY 2) are not hostile after it.
    #[test]
    fn clear_hostility_0x0064be80_leaves_the_new_matrix_pairs_not_hostile() {
        let mut w = World::default();
        assert!(w.hostile(0, 1));
        assert!(w.hostile(1, 2));
        w.restore_hostility(&[]);
        assert!(!w.hostile(0, 1));
        assert!(!w.hostile(1, 0));
        assert!(!w.hostile(1, 2));
        assert!(!w.hostile(2, 1));
    }

    /// With no rows the loop does not run (0x0064BEA0) and the table stays empty: a clear of a cleared table holds no pair.
    #[test]
    fn clear_hostility_0x0064be80_of_an_empty_table_leaves_it_empty() {
        let mut w = World::default();
        w.restore_hostility(&[]);
        w.restore_hostility(&[]);
        for a in 0..12 {
            for b in 0..12 {
                assert!(!w.hostile(a, b), "{a} {b}");
            }
        }
    }

    /// After the clear the load's rows and a script's sets are filed as into a new table: what is added is hostile, and
    /// nothing held before the clear comes back.
    #[test]
    fn clear_hostility_0x0064be80_then_adds_into_the_emptied_table() {
        let mut w = World::default();
        w.set_hostile(10, 3, true);
        w.set_hostile(20, 5, true);
        w.restore_hostility(&[(10, vec![7])]);
        assert!(w.hostile(10, 7));
        assert!(!w.hostile(10, 3));
        assert!(!w.hostile(20, 5));
        w.set_hostile(30, 4, true);
        assert!(w.hostile(4, 30));
        assert!(!w.hostile(10, 3));
        assert!(!w.hostile(0, 1));
    }

    /// `AIMaster::FindOrCreateHostilityRow` (0x0064BF00) makes a group with no row a new one, empty (HostilityRow's
    /// constructor 0x0064B570, the group stored at 0x0064BF58): a pair set and then set not hostile leaves the higher group's
    /// row, holding no group.
    #[test]
    fn find_or_create_hostility_row_0x0064bf00_makes_an_empty_row() {
        let mut w = World::default();
        w.set_hostile(10, 3, true);
        w.set_hostile(10, 3, false);
        let rows = w.saved_hostility_rows();
        let row: Vec<_> = rows.iter().filter(|(g, _)| *g == 10).collect();
        assert_eq!(row.len(), 1);
        assert!(row[0].1.is_empty());
    }

    /// The rows are in ascending order of their group read as unsigned (JNC/JBE at 0x0064BFD6 and 0x0064BFDC, a new row pushed
    /// after the last at 0x0064C00A or inserted before the first greater at 0x0064C041), whatever order the groups were set
    /// in: a negative group's row comes after every other.
    #[test]
    fn find_or_create_hostility_row_0x0064bf00_keeps_the_rows_in_unsigned_order() {
        let mut w = World::default();
        w.set_hostile(30, 4, true);
        w.set_hostile(-5, -2, true);
        w.set_hostile(9, 7, true);
        w.set_hostile(20, 3, true);
        let groups: Vec<i32> = w.saved_hostility_rows().iter().map(|(g, _)| *g).collect();
        assert_eq!(groups, vec![0, 1, 2, 9, 20, 30, -2]);
    }

    /// A group that has a row keeps that one (found at 0x0064BFDC, the new one freed at 0x0064C01B): another pair set in it
    /// joins the groups the row holds, and no second row is made.
    #[test]
    fn find_or_create_hostility_row_0x0064bf00_returns_the_row_a_group_has() {
        let mut w = World::default();
        w.set_hostile(10, 3, true);
        w.set_hostile(5, 10, true);
        w.set_hostile(10, 7, false);
        let rows = w.saved_hostility_rows();
        let row: Vec<_> = rows.iter().filter(|(g, _)| *g == 10).collect();
        assert_eq!(row.len(), 1);
        assert_eq!(row[0].1, vec![3, 5]);
    }

    /// A row made in an emptied table (the push_back at 0x0064BF72) is its only row: after a clear and a set the save lists
    /// the set group's row and the rows it always writes (0, 1, 2), those holding nothing.
    #[test]
    fn find_or_create_hostility_row_0x0064bf00_makes_the_first_row_of_an_empty_table() {
        let mut w = World::default();
        w.set_hostile(18, 4, true);
        w.restore_hostility(&[]);
        w.set_hostile(12, 6, true);
        assert_eq!(
            w.saved_hostility_rows(),
            vec![(0, vec![]), (1, vec![]), (2, vec![]), (12, vec![6])]
        );
    }

    /// Its caller `ForScript_SetGroupHostility` (0x0064C060) asks for the row of the higher group of the pair, so a pair set
    /// either way round lands in that row and makes no row for the lower group.
    #[test]
    fn find_or_create_hostility_row_0x0064bf00_is_asked_for_the_higher_groups_row() {
        let mut w = World::default();
        w.set_hostile(3, 40, true);
        let rows = w.saved_hostility_rows();
        assert!(rows.contains(&(40, vec![3])));
        assert!(!rows.iter().any(|(g, _)| *g == 3));
    }

    /// `GroupHostility::Load` (0x0064C310) clears the matrix before the rows (`ClearHostility` at 0x0064C343): a pair set
    /// before the load is hostile after it only where a saved row lists it, the new matrix's (0, 1) and (1, 2) included.
    #[test]
    fn group_hostility_load_0x0064c310_clears_the_matrix_first() {
        let mut w = World::default();
        w.set_hostile(10, 3, true);
        w.set_hostile(20, 5, true);
        w.restore_hostility(&[(20, vec![5])]);
        assert!(!w.hostile(10, 3));
        assert!(!w.hostile(3, 10));
        assert!(w.hostile(20, 5));
        assert!(!w.hostile(0, 1));
        assert!(!w.hostile(1, 2));
    }

    /// Each element of the list is a new row of its own (pushed at 0x0064C3AA): its listed lower groups are hostile to its
    /// group either way round, and to no other row's group.
    #[test]
    fn group_hostility_load_0x0064c310_makes_a_row_of_each_element() {
        let mut w = World::default();
        w.restore_hostility(&[(8, vec![2, 6]), (15, vec![0, 9])]);
        for (a, b) in [(8, 2), (8, 6), (15, 0), (15, 9)] {
            assert!(w.hostile(a, b), "{a} {b}");
            assert!(w.hostile(b, a), "{b} {a}");
        }
        assert!(!w.hostile(8, 9));
        assert!(!w.hostile(15, 6));
        let groups: Vec<i32> = w.saved_hostility_rows().iter().map(|(g, _)| *g).collect();
        assert!(groups.contains(&8) && groups.contains(&15));
    }

    /// A saved row holding no group is pushed like any other (0x0064C3AA), so the save written after the load has it again,
    /// holding nothing.
    #[test]
    fn group_hostility_load_0x0064c310_keeps_a_row_holding_no_group() {
        let mut w = World::default();
        w.restore_hostility(&[(9, vec![]), (14, vec![4])]);
        let rows = w.saved_hostility_rows();
        assert!(rows.contains(&(9, vec![])));
        assert!(rows.contains(&(14, vec![4])));
        for b in 0..9 {
            assert!(!w.hostile(9, b), "{b}");
        }
    }

    /// A list with no element (the loop skipped at 0x0064C357) leaves the cleared matrix: no pair hostile, and no row
    /// of the next save lists a group.
    #[test]
    fn group_hostility_load_0x0064c310_with_no_rows_leaves_the_matrix_empty() {
        let mut w = World::default();
        w.set_hostile(18, 4, true);
        w.restore_hostility(&[]);
        for a in 0..20 {
            for b in 0..20 {
                assert!(!w.hostile(a, b), "{a} {b}");
            }
        }
        assert!(w.saved_hostility_rows().iter().all(|(_, listed)| listed.is_empty()));
    }

    /// A game saved, loaded and saved again writes the same rows: the load makes the table the rows were saved from,
    /// rows holding no group included (a pair set and then set not hostile, `RemoveHostileGroup` 0x0064BB10).
    #[test]
    fn group_hostility_load_0x0064c310_reads_back_what_the_save_wrote() {
        let mut w = World::default();
        w.set_hostile(18, 0, true);
        w.set_hostile(4, 18, true);
        w.set_hostile(11, 6, true);
        w.set_hostile(11, 6, false);
        let rows = w.saved_hostility_rows();
        let mut loaded = World::default();
        loaded.restore_hostility(&rows);
        assert_eq!(loaded.saved_hostility_rows(), rows);
    }

    /// GameModeDialog's slot 11 (0x00561A60) answers its +0x2BC, clear while the conversation runs, and its slots 10 and 12
    /// are false (0x005C5E80), so the controller's take (0x00640C60) takes nothing: a stack mode's request waits on the
    /// stack and an unforced base request is filed in the base slot, the mode staying 4.
    #[test]
    fn get_byte_0x2bc_0x00561a60_an_unfinished_conversation_takes_no_request() {
        let mut w = World::default();
        w.switch_mode(GameMode::Explore, true);
        w.switch_mode(GameMode::Dialog, true);
        assert!(w.mode_request_waits(GameMode::Pregame));
        assert!(w.mode_request_waits(GameMode::Explore));
        w.switch_mode(GameMode::Pregame, false);
        w.switch_mode(GameMode::Combat, false);
        assert_eq!(w.interface.game_mode, GameMode::Dialog);
        assert_eq!(w.interface.mode_requests.len(), 1);
        assert_eq!(w.interface.mode_requests[0].mode, GameMode::Pregame);
        assert_eq!(w.interface.base_mode, GameMode::Combat);
        w.tick(w.now);
        assert_eq!(
            w.interface.game_mode,
            GameMode::Dialog,
            "the controller's update takes nothing"
        );
    }

    /// The conversation finished (+0x2BC set: the host's end, or its forced base request), the take runs: the oldest stack
    /// request first, before the base slot, which is kept; with the stack empty, the base slot.
    #[test]
    fn get_byte_0x2bc_0x00561a60_a_finished_conversation_takes_the_stack_then_the_base() {
        let mut w = World::default();
        w.switch_mode(GameMode::Explore, true);
        w.switch_mode(GameMode::Dialog, true);
        w.switch_mode(GameMode::Pregame, false);
        w.switch_mode(GameMode::Combat, false);
        w.leave_dialogue();
        assert_eq!(w.interface.game_mode, GameMode::Pregame);
        assert!(w.interface.mode_requests.is_empty());
        assert_eq!(w.interface.base_mode, GameMode::Combat);

        let mut w = World::default();
        w.switch_mode(GameMode::Explore, true);
        w.switch_mode(GameMode::Dialog, true);
        w.switch_mode(GameMode::Combat, false);
        // A forced base request under the conversation is its end: the take goes to the base slot filed meanwhile.
        w.switch_mode(GameMode::Explore, true);
        assert_eq!(w.interface.game_mode, GameMode::Combat);
    }

    /// Fixture: plain events as a save holds them, each (id, caller, target, due), in the order read.
    const FIRST_EVENT: (i32, u32, u32, f64) = (6, 1, 2, 5.0);

    /// Fixture: a second plain event, of an id `ReadFromSave` has no case for.
    const SECOND_EVENT: (i32, u32, u32, f64) = (17, 3, 4, 6.0);

    /// Fixture: the item's use of its stack (id 0x10), due before the test's clock.
    const ITEM_USE_EVENT: (i32, u32, u32, f64) = (0x10, 5, 6, 7.0);

    /// Fixture: a plain event of an id `ReadFromSave` has no case for.
    const UNMODELLED_EVENT: (i32, u32, u32, f64) = (99, 7, 8, 8.0);

    /// Fixture: a destroy a save holds, as the rows above are (id 0xB, `DestroyObject`'s).
    const SAVED_DESTROY: (i32, u32, u32, f64) = (crate::world::destroy::DESTROY_EVENT, 9, 10, 9.0);

    /// `AIMaster::WriteEventQueue` (0x0064A9D0) writes each event of the queue whatever its type, but `CAIEvent::ReadFromSave`
    /// (0x0079C0C0) keeps a plain record only for the types of its switch at 0x0079C0F0 (6, 7, 0xB, 0xC, 0xD, 0x10, 0x1B):
    /// another is deleted on load (0x0064ABBF). The kept ones stay with their caller and target, in the order read, until
    /// due.
    #[test]
    fn read_from_save_0x0079c0c0_keeps_the_switchs_types_in_the_order_read() {
        let mut w = crate::world::World::default();
        let read = [
            FIRST_EVENT,
            SECOND_EVENT,
            ITEM_USE_EVENT,
            UNMODELLED_EVENT,
            SAVED_DESTROY,
        ];
        let kept: Vec<bool> = read
            .iter()
            .map(|&(id, caller, target, at)| w.restore_plain_event(id, caller, target, at))
            .collect();
        assert_eq!(kept, [true, false, true, false, true]);
        let queued = |w: &crate::world::World| {
            w.pending_events()
                .into_iter()
                .map(|(to, q)| (q.event.kind, q.event.creator, to, q.at))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            queued(&w),
            [FIRST_EVENT, ITEM_USE_EVENT, SAVED_DESTROY],
            "in the order read, a destroy like the rest"
        );
        /// Fixture: a clock past the first event's due time and before the item's.
        const CLOCK: f64 = 6.5;
        w.now = CLOCK;
        w.stack_uses_due();
        let ids: Vec<_> = queued(&w).iter().map(|e| e.0).collect();
        assert_eq!(
            ids,
            [ITEM_USE_EVENT.0, SAVED_DESTROY.0],
            "due ones are delivered and freed"
        );
        assert!(w.next_due().is_none(), "a plain event is handed to no script");
    }

    /// `CCPlaceable::EventHandler` (0x0074D030) hands every type but 0x19 to `CCObject::EventHandler` (0x00698A50, the call at
    /// 0x0074D08B): a script event queued for a placeable is delivered to it for its script, as to any object.
    #[test]
    fn placeable_event_handler_0x0074d030_delivers_a_script_event_as_the_base() {
        let mut w = crate::world::World::default();
        let placeable = w.add(
            ObjectType::Placeable,
            "p",
            "p",
            crate::scripting::value::OBJECT_INVALID,
            crate::math::Vec3::ZERO,
        );
        let mut event = crate::scripting::events::EventData::new(SCRIPT_EVENT);
        event.target = placeable;
        w.queue(crate::scripting::events::Queued {
            at: w.now,
            event,
            script: None,
        });
        let (to, q) = w.next_due_to().expect("the script event is due");
        assert_eq!((to, q.event.kind), (placeable, SCRIPT_EVENT));
    }

    /// `CCPlaceable::EventHandler` (0x0074D030): a plain event the base handler has no case for comes to nothing on a placeable.
    /// The item's 0x10 (`CCItem::EventHandler` 0x00753B10) uses up a stack, but the placeable is neither consumed nor destroyed,
    /// and no script is run for it.
    #[test]
    fn placeable_event_handler_0x0074d030_passes_a_plain_event_by() {
        let mut w = crate::world::World::default();
        let placeable = w.add(
            ObjectType::Placeable,
            "p",
            "p",
            crate::scripting::value::OBJECT_INVALID,
            crate::math::Vec3::ZERO,
        );
        assert!(w.restore_plain_event(0x10, placeable, placeable, 1.0));
        w.now = 2.0;
        assert!(w.next_due().is_none(), "no script for a plain event");
        assert!(w.get(placeable).is_some(), "the placeable is kept");
        assert!(w.pending_events().is_empty(), "the event is delivered and freed");
    }

    /// `PlotManager::WriteToSave` (0x0075CE00): every plot of the manager's list is written, a plot whose words are all zero like
    /// the rest, and a plot set again is the same entry. The list's own order (a hash map's list, walked from its head) is the
    /// exe's and no rule of a save, so the keys are compared in sorted order.
    #[test]
    fn plot_manager_write_to_save_0x0075ce00_lists_every_plot_made() {
        let mut w = crate::world::World::default();
        w.set_plot_flag("zz-plot", 3, true);
        w.set_plot_flag("aa-plot", 1, true);
        w.set_plot_flag("mm-plot", 2, true);
        // Cleared again: the plot stays in the list, with zero words.
        w.set_plot_flag("aa-plot", 1, false);
        // A plot set again keeps its place.
        w.set_plot_flag("zz-plot", 4, true);
        let mut stored = w.plots_stored();
        stored.sort();
        let keys: Vec<&str> = stored.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, ["aa-plot", "mm-plot", "zz-plot"]);
        assert_eq!(stored[0].1, [0; 4]);
    }

    /// `PlotManager::WriteToSave` (0x0075CE00): the loop tests no word, so a plot whose words are all zero is written with them.
    #[test]
    fn plot_manager_write_to_save_0x0075ce00_writes_a_zero_plot_with_zero_words() {
        let mut w = crate::world::World::default();
        w.set_plot_flag("cleared", 5, true);
        w.set_plot_flag("cleared", 5, false);
        assert_eq!(w.plots_stored(), [("cleared".to_owned(), [0; 4])]);
    }

    /// `PlotManager::WriteToSave` (0x0075CE00): each plot is written with its key (0x4012) and its four words in order
    /// (0x4013 to 0x4016, node+0x2C to +0x38).
    #[test]
    fn plot_manager_write_to_save_0x0075ce00_writes_each_plots_key_and_four_words_in_order() {
        let mut w = crate::world::World::default();
        w.set_plot_flag("words", 0, true);
        w.set_plot_flag("words", 33, true);
        w.set_plot_flag("words", 66, true);
        w.set_plot_flag("words", 127, true);
        w.set_plot_flag("other", 1, true);
        let stored = w.plots_stored();
        let words = stored.iter().find(|(k, _)| k == "words").map(|(_, v)| *v);
        assert_eq!(words, Some([1, 2, 4, 1 << 31]));
        let other = stored.iter().find(|(k, _)| k == "other").map(|(_, v)| *v);
        assert_eq!(other, Some([2, 0, 0, 0]));
    }

    /// `PlotManager::WriteToSave` (0x0075CE00): the manager's list has one node per key and the loop writes each once, so a
    /// plot set many times is one entry, holding its latest words.
    #[test]
    fn plot_manager_write_to_save_0x0075ce00_a_plot_set_again_is_one_entry() {
        let mut w = crate::world::World::default();
        w.set_plot_flag("again", 1, true);
        w.set_plot_flag("again", 2, true);
        w.set_plot_flag("again", 1, false);
        assert_eq!(w.plots_stored(), [("again".to_owned(), [4, 0, 0, 0])]);
    }

    /// `PlotManager::WriteToSave` (0x0075CE00): a manager with no plots writes an empty list (`ResizeList(0)`, the jump at
    /// 0x0075CE96 past the loop).
    #[test]
    fn plot_manager_write_to_save_0x0075ce00_no_plots_writes_an_empty_list() {
        let w = crate::world::World::default();
        assert!(w.plots_stored().is_empty());
    }

    /// The variable writer (0x00705A70) writes the variables whose changed byte is set, and every `SetLocal*` that stores sets it
    /// (the setters' flag argument 1, 0x0065685C): a variable set to the value it already had is changed, one never set is not.
    #[test]
    fn script_var_table_writer_0x00705a70_a_set_local_marks_the_variable_changed() {
        use crate::{scripting::value::Value, world::LocalKind};
        use std::sync::Arc;
        let (mut w, _) = crate::test_support::world();
        let hero = w.hero();
        w.get_mut(hero).unwrap().locals.ints.declare("DECLARED".into(), 5);
        w.get_mut(hero).unwrap().locals.ints.declare("UNTOUCHED".into(), 1);
        let args = |name: &str, v: i32| [Value::Object(hero), Value::String(Arc::from(name)), Value::Int(v)];
        // SetLocalInt (64) to the declared value itself.
        crate::test_support::call(
            &mut w,
            hero,
            crate::scripting::commands::SET_LOCAL_INT,
            &args("DECLARED", 5),
        );
        let locals = &w.get(hero).unwrap().locals;
        assert!(locals.is_changed(LocalKind::Int, "DECLARED"));
        assert!(!locals.is_changed(LocalKind::Int, "UNTOUCHED"));
        assert!(!locals.is_changed(LocalKind::Float, "DECLARED"), "by kind");
    }

    /// ScriptBackend::ForScript_GetPlayTime 0x0069D340 after a load: the load's `ResetPlayTime` (0x0069D2B0) samples the clock's whole
    /// seconds, so the time played is the save's total plus the whole seconds the clock has passed since, not the truncated difference:
    /// loaded at 120.4 s, 121.2 s is 1 whole second on (121 - 120), where the difference of 0.8 s would have given none.
    #[test]
    fn get_play_time_0x0069d340_counts_the_clocks_whole_seconds_from_the_load() {
        /// Fixture: the world's clock when the save is loaded.
        const LOADED_AT: f64 = 120.4;
        /// Fixture: a second later, in the next whole second.
        const LATER: f64 = 121.2;
        /// Fixture: the save's time played, seconds.
        const PLAYED: f64 = 100.0;
        /// Fixture: the save's world day and time of day.
        const DAY_AND_TIME: (i32, i32) = (450_280, 5_610_030);
        let mut w = crate::world::World {
            now: LOADED_AT,
            ..crate::world::World::default()
        };
        w.set_clocks(DAY_AND_TIME.0, DAY_AND_TIME.1, PLAYED);
        assert_eq!(w.play_time().floor(), PLAYED);
        w.now = LATER;
        assert_eq!(w.play_time().floor(), PLAYED + 1.0);
    }

    /// Fixture: a plot group's resref, and a second one.
    const GROUP: &str = "cir_plot_group";

    const OTHER_GROUP: &str = "arl_plot_group";

    /// Fixture: the string ids of the two groups' names.
    const GROUP_NAME: u32 = 101;

    const OTHER_GROUP_NAME: u32 = 102;

    /// A quest filed under a group as SetPlotFlag passes it to `Journal::UpdateEntry` (0x006F5040): the group as its parent,
    /// which the new-entry branch makes its group (0x006F51ED) and numbers (0x006F5200).
    fn grouped(resref: &str, group: &str) -> crate::world::JournalEntry {
        crate::world::JournalEntry {
            resref: resref.into(),
            parent: group.into(),
            ..Default::default()
        }
    }

    /// `PlotGroup::AssignIdIfUnset` (0x006EB5C0, from `Journal::UpdateEntry` at 0x006F5200): a group made unset (0xFFFF, 0x006EC4D2) takes
    /// the next id when a quest is first filed under it, from `g_plotGroupLastId` (0xFFFF to start, so the first is 0), and keeps it.
    #[test]
    fn assign_id_if_unset_0x006eb5c0_numbers_groups_in_the_order_first_filed() {
        let mut w = crate::world::World::default();
        w.journal.add_plot_group(GROUP, GROUP_NAME);
        w.journal.add_plot_group(OTHER_GROUP, OTHER_GROUP_NAME);
        assert_eq!(w.journal.groups[0].priority, crate::world::PLOT_GROUP_UNSET);
        let mut f = crate::scripting::functions::Functions::new(&mut w);
        f.file_entry(grouped("second_quest", OTHER_GROUP));
        f.file_entry(grouped("first_quest", GROUP));
        f.file_entry(grouped("third_quest", OTHER_GROUP));
        let ids: Vec<u16> = w.journal.groups.iter().map(|g| g.priority).collect();
        assert_eq!(ids, [1, 0]);
    }

    /// `PlotGroup::AssignIdIfUnset` (0x006EB5C0): a group whose Priority is set (not 0xFFFF, the `JNZ` at 0x006EB5D2) keeps it,
    /// and `g_plotGroupLastId` does not move.
    #[test]
    fn assign_id_if_unset_0x006eb5c0_leaves_a_set_priority_and_the_counter_alone() {
        /// Fixture: a Priority already given the group.
        const GIVEN: u16 = 5;
        /// Fixture: the last id given before.
        const LAST: u16 = 9;
        let mut journal = crate::world::Journal::default();
        journal.add_plot_group(GROUP, GROUP_NAME).priority = GIVEN;
        journal.plot_group_last_id = LAST;
        journal.assign_id_if_unset(GROUP);
        assert_eq!(journal.groups[0].priority, GIVEN);
        assert_eq!(journal.plot_group_last_id, LAST);
    }

    /// `PlotGroup::AssignIdIfUnset` (0x006EB5C0): the id is a word (`ADD AX,0x1` at 0x006EB5DB), so after 0xFFFE the next is 0xFFFF,
    /// the unset value itself: the group stays unset and the next call gives it 0.
    #[test]
    fn assign_id_if_unset_0x006eb5c0_counts_in_a_word_through_the_unset_value() {
        let mut journal = crate::world::Journal::default();
        journal.add_plot_group(GROUP, GROUP_NAME);
        journal.plot_group_last_id = crate::world::PLOT_GROUP_UNSET - 1;
        journal.assign_id_if_unset(GROUP);
        assert_eq!(journal.groups[0].priority, crate::world::PLOT_GROUP_UNSET);
        assert_eq!(journal.plot_group_last_id, crate::world::PLOT_GROUP_UNSET);
        journal.assign_id_if_unset(GROUP);
        assert_eq!(journal.groups[0].priority, 0);
    }

    /// `Journal::UpdateEntry` (0x006F5040) finds the entry's group ignoring case (`FindGroup` 0x006F13B0) before it calls
    /// `PlotGroup::AssignIdIfUnset` (0x006EB5C0) at 0x006F5200, so a quest whose group is written in another case still numbers it.
    #[test]
    fn assign_id_if_unset_0x006eb5c0_reaches_the_group_filed_under_in_any_case() {
        let mut w = crate::world::World::default();
        w.journal.add_plot_group(GROUP, GROUP_NAME);
        let mut f = crate::scripting::functions::Functions::new(&mut w);
        f.file_entry(grouped("a_quest", &GROUP.to_ascii_uppercase()));
        assert_eq!(w.journal.groups[0].priority, 0);
    }

    /// `PlotGroup::PlotGroup` (0x006EC420): the resref attribute (+0x58) is built from the first argument as given (0x006EC481),
    /// its case kept.
    #[test]
    fn plot_group_0x006ec420_keeps_the_resref_as_given() {
        assert_eq!(super::plot_group("Cir_Plot_Group", GROUP_NAME).resref, "Cir_Plot_Group");
    }

    /// `PlotGroup::PlotGroup` (0x006EC420): the Name attribute (+0x80) is built from the second argument (0x006EC498).
    #[test]
    fn plot_group_0x006ec420_takes_the_name_given() {
        assert_eq!(super::plot_group(GROUP, GROUP_NAME).name, GROUP_NAME);
        assert_eq!(super::plot_group(GROUP, NO_STRING).name, NO_STRING);
    }

    /// `PlotGroup::PlotGroup` (0x006EC420): ExpandedInCurrentQuests (+0xB4) is built with 1 (0x006EC4A8).
    #[test]
    fn plot_group_0x006ec420_starts_open_in_the_current_list() {
        assert!(super::plot_group(GROUP, GROUP_NAME).open_in_current);
    }

    /// `PlotGroup::PlotGroup` (0x006EC420): ExpandedInCompletedQuests (+0xC4) is built with 1 (0x006EC4BD).
    #[test]
    fn plot_group_0x006ec420_starts_open_in_the_completed_list() {
        assert!(super::plot_group(GROUP, GROUP_NAME).open_in_completed);
    }

    /// `PlotGroup::PlotGroup` (0x006EC420): the Priority (+0xD4) is built with 0xFFFF (0x006EC4D2), unset.
    #[test]
    fn plot_group_0x006ec420_starts_with_the_priority_unset() {
        assert_eq!(
            super::plot_group(GROUP, GROUP_NAME).priority,
            crate::world::PLOT_GROUP_UNSET
        );
    }

    /// `Journal::AddPlotGroup` (0x006F1DF0) makes a new group with `PlotGroup::PlotGroup` (0x006EC420): open in both lists and
    /// unset, which a save then writes.
    #[test]
    fn plot_group_0x006ec420_is_what_add_plot_group_makes() {
        let mut journal = crate::world::Journal::default();
        let g = journal.add_plot_group(GROUP, GROUP_NAME).clone();
        assert_eq!(g, super::plot_group(GROUP, GROUP_NAME));
    }

    /// `Journal::ReadFromSave` (0x006F7290): the GROU list's priorities raise `g_plotGroupLastId` to the highest (0x006F7486; an unset
    /// one never does), so a group first filed after the load comes after every saved one.
    #[test]
    fn journal_read_from_save_0x006f7290_raises_the_group_id_to_the_highest_saved() {
        /// Fixture: the priority a save gave the first group.
        const SAVED_HIGH: u16 = 7;
        /// Fixture: the priority a save gave the second group.
        const SAVED_LOW: u16 = 3;
        let mut w = crate::world::World::default();
        w.journal.read_plot_group_from_save(GROUP, SAVED_HIGH, false, true);
        w.journal.read_plot_group_from_save(OTHER_GROUP, SAVED_LOW, true, false);
        w.journal
            .read_plot_group_from_save("unset_group", crate::world::PLOT_GROUP_UNSET, true, true);
        assert_eq!(w.journal.plot_group_last_id, SAVED_HIGH);
        w.journal.add_plot_group("new_group", GROUP_NAME);
        let mut f = crate::scripting::functions::Functions::new(&mut w);
        f.file_entry(grouped("new_quest", "new_group"));
        let new = w.journal.groups.iter().find(|g| g.resref == "new_group").unwrap();
        assert_eq!(new.priority, SAVED_HIGH + 1);
    }

    /// `Journal::AddPlotGroup` (0x006F1DF0): a new group takes the name it is given (`PlotGroup::PlotGroup` 0x006EC420, +0x80), and
    /// one already there, found ignoring case (`FindGroup` 0x006F13B0), has its name set to the new one (slot 0x54 of +0x80 at
    /// 0x006F1EC1) and stays the one group.
    #[test]
    fn add_plot_group_0x006f1df0_names_a_new_group_and_renames_an_existing_one() {
        let mut journal = crate::world::Journal::default();
        assert_eq!(journal.add_plot_group(GROUP, GROUP_NAME).name, GROUP_NAME);
        assert_eq!(
            journal.add_plot_group(&GROUP.to_uppercase(), OTHER_GROUP_NAME).name,
            OTHER_GROUP_NAME
        );
        assert_eq!(journal.groups.len(), 1);
        assert_eq!(journal.groups[0].resref, GROUP);
        assert_eq!(journal.groups[0].name, OTHER_GROUP_NAME);
    }

    /// `Journal::AddPlotGroup` (0x006F1DF0): with no group of the resref (`FindGroup` null, 0x006F1E23), a new one is built
    /// (0x006F1E4A), appended at the end (push_back 0x006F1E88) and returned (0x006F1E96).
    #[test]
    fn add_plot_group_0x006f1df0_appends_and_returns_a_new_group() {
        let mut journal = crate::world::Journal::default();
        journal.add_plot_group(GROUP, GROUP_NAME);
        let g = journal.add_plot_group(OTHER_GROUP, OTHER_GROUP_NAME).clone();
        assert_eq!(g, super::plot_group(OTHER_GROUP, OTHER_GROUP_NAME));
        assert_eq!(journal.groups.len(), 2);
        assert_eq!(journal.groups[1], g);
    }

    /// `Journal::AddPlotGroup` (0x006F1DF0): a group there is found ignoring case (`FindGroup` 0x006F13B0, `EqualsNoCase`), and
    /// that group is returned (0x006F1EC3), no second one added.
    #[test]
    fn add_plot_group_0x006f1df0_returns_the_group_found_ignoring_case() {
        let mut journal = crate::world::Journal::default();
        journal.add_plot_group(GROUP, GROUP_NAME).priority = 3;
        let g = journal.add_plot_group(&GROUP.to_ascii_uppercase(), GROUP_NAME);
        assert_eq!(g.resref, GROUP);
        assert_eq!(g.priority, 3);
        assert_eq!(journal.groups.len(), 1);
    }

    /// `Journal::AddPlotGroup` (0x006F1DF0): a found group's Name is set (0x006F1EC1) even to the empty one a save's GROU list
    /// passes.
    #[test]
    fn add_plot_group_0x006f1df0_sets_an_empty_name_on_a_group_there() {
        let mut journal = crate::world::Journal::default();
        journal.add_plot_group(GROUP, GROUP_NAME);
        assert_eq!(journal.add_plot_group(GROUP, NO_STRING).name, NO_STRING);
        assert_eq!(journal.groups[0].name, NO_STRING);
    }

    /// `Journal::AddPlotGroup` (0x006F1DF0): a found group only has its Name set (0x006F1EAD-0x006F1EC1); its Priority and open
    /// flags stay as they were.
    #[test]
    fn add_plot_group_0x006f1df0_keeps_a_found_groups_priority_and_flags() {
        let mut journal = crate::world::Journal::default();
        journal.read_plot_group_from_save(GROUP, 4, false, false);
        journal.add_plot_group(GROUP, GROUP_NAME);
        let g = &journal.groups[0];
        assert_eq!(g.name, GROUP_NAME);
        assert_eq!(g.priority, 4);
        assert!(!g.open_in_current && !g.open_in_completed);
    }

    /// `Journal::AddPlotGroup` (0x006F1DF0): `FindGroup` (0x006F13B0) walks the list from the first, so only the group of the
    /// resref is renamed, the others untouched and the order kept.
    #[test]
    fn add_plot_group_0x006f1df0_renames_only_the_matching_group_in_place() {
        let mut journal = crate::world::Journal::default();
        journal.add_plot_group(GROUP, GROUP_NAME);
        journal.add_plot_group(OTHER_GROUP, OTHER_GROUP_NAME);
        journal.add_plot_group(OTHER_GROUP, GROUP_NAME);
        let names: Vec<(&str, u32)> = journal.groups.iter().map(|g| (g.resref.as_str(), g.name)).collect();
        assert_eq!(names, [(GROUP, GROUP_NAME), (OTHER_GROUP, GROUP_NAME)]);
    }

    /// `Journal::AddConversationLine` (0x006F25E0): with no record (the list at +0x188 empty, 0x006F2614/0x006F2622) nothing is
    /// added and no record is made.
    #[test]
    fn add_conversation_line_0x006f25e0_adds_nothing_with_no_record() {
        let mut journal = crate::world::Journal::default();
        journal.add_conversation_line(7, 8);
        assert!(journal.conversations.is_empty());
    }

    /// `Journal::AddConversationLine` (0x006F25E0): the line goes to the first record (0x006F267C), the newest
    /// (`BeginConversationRecord` 0x006F4A40 puts it at the front); the older one is untouched.
    #[test]
    fn add_conversation_line_0x006f25e0_adds_to_the_newest_record() {
        let mut journal = crate::world::Journal::default();
        journal.begin_conversation();
        journal.add_conversation_line(1, 2);
        journal.begin_conversation();
        journal.add_conversation_line(3, 4);
        let expected: Vec<Vec<[u32; 3]>> = vec![vec![[3, 4, 0]], vec![[1, 2, 0]]];
        assert_eq!(journal.conversations, expected);
    }

    /// `Journal::AddConversationLine` (0x006F25E0): the line keeps the speaker's name strref and the line's as given, its
    /// Player flag 0 (`ConversationLine::ConversationLine` 0x006ECFE0, 0x006ED059).
    #[test]
    fn add_conversation_line_0x006f25e0_keeps_both_strrefs_and_no_player_flag() {
        let mut journal = crate::world::Journal::default();
        journal.begin_conversation();
        journal.add_conversation_line(100_912, 12_194);
        journal.add_conversation_line(NO_STRING, 0);
        assert_eq!(journal.conversations[0], [[100_912u32, 12_194, 0], [NO_STRING, 0, 0]]);
    }

    /// `Journal::AddConversationLine` (0x006F25E0): lines are pushed at the end (0x006F2697), so a record keeps NPC lines and
    /// replies (`AddPlayerConversationLine` 0x006F26B0) in the order said.
    #[test]
    fn add_conversation_line_0x006f25e0_appends_in_the_order_said() {
        let mut journal = crate::world::Journal::default();
        journal.begin_conversation();
        journal.add_conversation_line(5, 10);
        journal.add_player_line(11);
        journal.add_conversation_line(6, 12);
        assert_eq!(journal.conversations[0], [[5u32, 10, 0], [0, 11, 1], [6, 12, 0]]);
    }

    /// `Journal::AddPlayerConversationLine` (0x006F26B0): with no record (+0x188 empty, 0x006F26F2/0x006F2700) nothing is added
    /// and no record is made.
    #[test]
    fn add_player_conversation_line_0x006f26b0_adds_nothing_with_no_record() {
        let mut journal = crate::world::Journal::default();
        journal.add_player_line(9);
        assert!(journal.conversations.is_empty());
    }

    /// `Journal::AddPlayerConversationLine` (0x006F26B0): the line goes at the end of the first record, the newest (0x006F27B1,
    /// push_back 0x006F27CC); the older one is untouched.
    #[test]
    fn add_player_conversation_line_0x006f26b0_appends_to_the_newest_record() {
        let mut journal = crate::world::Journal::default();
        journal.begin_conversation();
        journal.add_conversation_line(1, 2);
        journal.begin_conversation();
        journal.add_conversation_line(3, 4);
        journal.add_player_line(5);
        let expected: Vec<Vec<[u32; 3]>> = vec![vec![[3, 4, 0], [0, 5, 1]], vec![[1, 2, 0]]];
        assert_eq!(journal.conversations, expected);
    }

    /// `Journal::AddPlayerConversationLine` (0x006F26B0): the line is `ConversationLine(line)` (0x006ED1C0): the line strref as
    /// given, Speaker 0 (0x006ED1F8) and Player 1 (0x006ED23D).
    #[test]
    fn add_player_conversation_line_0x006f26b0_is_speaker_0_with_the_player_flag() {
        let mut journal = crate::world::Journal::default();
        journal.begin_conversation();
        journal.add_player_line(12_233);
        assert_eq!(journal.conversations[0], [[0u32, 12_233, 1]]);
    }

    /// `Journal::AddPlayerConversationLine` (0x006F26B0): the controlled creature's name it copies (0x006F271D-0x006F2760) never
    /// reaches the line (the constructor at 0x006F2785 takes the line strref alone), so every reply keeps Speaker 0, whatever
    /// speakers the NPC lines around it name.
    #[test]
    fn add_player_conversation_line_0x006f26b0_never_names_a_speaker() {
        let mut journal = crate::world::Journal::default();
        journal.begin_conversation();
        journal.add_conversation_line(100_912, 1);
        journal.add_player_line(2);
        journal.add_conversation_line(100_913, 3);
        journal.add_player_line(4);
        let speakers: Vec<u32> = journal.conversations[0]
            .iter()
            .filter(|l| l[2] != 0)
            .map(|l| l[0])
            .collect();
        assert_eq!(speakers, [0, 0]);
    }

    /// `Journal::BeginConversationRecord` (0x006F4A40): a new empty record goes in at index 0 (InsertAt at 0x006F4AB0), the
    /// records there following it unchanged and in order.
    #[test]
    fn begin_conversation_record_0x006f4a40_puts_an_empty_record_first() {
        let mut journal = crate::world::Journal::default();
        journal.begin_conversation();
        journal.add_conversation_line(1, 2);
        journal.begin_conversation();
        journal.add_conversation_line(3, 4);
        journal.begin_conversation();
        let expected: Vec<Vec<[u32; 3]>> = vec![vec![], vec![[3, 4, 0]], vec![[1, 2, 0]]];
        assert_eq!(journal.conversations, expected);
    }

    /// `Journal::Journal` (0x006F6350): every list starts empty (0x006F63AE to 0x006F6552), no plot is active (+0xD8 made 0 at
    /// 0x006F6465), no codex group without the table's rows, and the codex is not Updated (0x006F648A).
    #[test]
    fn journal_0x006f6350_starts_empty() {
        let journal = crate::world::Journal::default();
        assert!(journal.active.is_empty());
        assert!(journal.completed.is_empty());
        assert!(journal.bare.is_empty());
        assert!(journal.groups.is_empty());
        assert!(journal.conversations.is_empty());
        assert!(journal.marked.is_empty());
        assert!(journal.codex.groups.is_empty());
        assert!(!journal.codex.updated);
    }

    /// `Journal::Journal` (0x006F6350) stores the conversations' cap 0x19 at +0x1E8 (0x006F6577).
    #[test]
    fn journal_0x006f6350_caps_conversations_at_25() {
        let mut journal = crate::world::Journal::default();
        for i in 0..30 {
            journal.begin_conversation();
            journal.add_conversation_line(i, i);
        }
        assert_eq!(journal.conversations.len(), 25);
        assert_eq!(super::JOURNAL_CONVERSATIONS, 25);
    }

    /// `Journal::BeginConversationRecord` (0x006F4A40): past the cap (+0x1E8, 25 from 0x006F6350; `JBE` at 0x006F4AD9) the last
    /// record, the oldest, is dropped until the cap is held, so the newest 25 stay.
    #[test]
    fn begin_conversation_record_0x006f4a40_drops_the_oldest_past_the_cap() {
        let mut journal = crate::world::Journal::default();
        for i in 0..=super::JOURNAL_CONVERSATIONS as u32 {
            journal.begin_conversation();
            journal.add_conversation_line(i, i);
        }
        assert_eq!(journal.conversations.len(), super::JOURNAL_CONVERSATIONS);
        let newest = super::JOURNAL_CONVERSATIONS as u32;
        assert_eq!(journal.conversations[0], [[newest, newest, 0]]);
        assert_eq!(journal.conversations[super::JOURNAL_CONVERSATIONS - 1], [[1u32, 1, 0]]);
    }

    /// `Journal::BeginConversationRecord` (0x006F4A40): at the cap after the insert none is dropped (`JBE` at 0x006F4AD9 taken).
    #[test]
    fn begin_conversation_record_0x006f4a40_keeps_all_up_to_the_cap() {
        let mut journal = crate::world::Journal::default();
        for i in 0..super::JOURNAL_CONVERSATIONS as u32 {
            journal.begin_conversation();
            journal.add_conversation_line(i, i);
        }
        assert_eq!(journal.conversations.len(), super::JOURNAL_CONVERSATIONS);
        assert_eq!(journal.conversations[super::JOURNAL_CONVERSATIONS - 1], [[0u32, 0, 0]]);
    }

    /// `Journal::BeginConversationRecord` (0x006F4A40): the record it begins is element 0, the one `AddConversationLine`
    /// (0x006F25E0) and `AddPlayerConversationLine` (0x006F26B0) add to next, not the one before it.
    #[test]
    fn begin_conversation_record_0x006f4a40_takes_the_lines_that_follow() {
        let mut journal = crate::world::Journal::default();
        journal.begin_conversation();
        journal.add_conversation_line(1, 2);
        journal.begin_conversation();
        journal.add_conversation_line(3, 4);
        journal.add_player_line(5);
        assert_eq!(journal.conversations[0], [[3u32, 4, 0], [0, 5, 1]]);
        assert_eq!(journal.conversations[1], [[1u32, 2, 0]]);
    }

    /// `Journal::ReadFromSave` (0x006F7290) begins a record for each saved one from the oldest (`BeginConversationRecord`
    /// 0x006F4A40), so a save of more than the cap keeps the newest 25 and drops the oldest.
    #[test]
    fn begin_conversation_record_0x006f4a40_caps_a_saves_records_at_the_newest() {
        let saved: Vec<Vec<[u32; 3]>> = (0..=super::JOURNAL_CONVERSATIONS as u32)
            .map(|i| vec![[i, i, 0]])
            .collect();
        let mut journal = crate::world::Journal::default();
        journal.read_conversations_from_save(&saved);
        assert_eq!(journal.conversations, saved[..super::JOURNAL_CONVERSATIONS]);
    }

    /// `Journal::ReadFromSave` (0x006F7290) replays a save's records through `AddConversationLine` (0x006F25E0, 0x006F80B7) from the
    /// oldest, each after its record is begun, so the journal ends with the save's records, newest first, as saved.
    #[test]
    fn add_conversation_line_0x006f25e0_replays_a_saves_records_as_saved() {
        let saved: Vec<Vec<[u32; 3]>> = vec![vec![[3, 4, 0], [0, 5, 1]], vec![[1, 2, 0]]];
        let mut journal = crate::world::Journal::default();
        journal.read_conversations_from_save(&saved);
        assert_eq!(journal.conversations, saved);
    }

    /// A game load (`GameModeLoading::UpdateGameLoad` 0x006C76F0): the module's load reads the GROU list first (`CCModule::Load` at
    /// 0x006C7B83, `Journal::ReadFromSave` 0x006F7290), each group added with an empty name (0x006F7398) and its saved values; the
    /// plot manager's load after it (`CCParty::Load` at 0x006C817E, `LoadPlotResources` 0x0075DB80) names the groups of its plots
    /// and keeps their saved values, and a saved group no plot has keeps no name.
    #[test]
    fn a_saved_group_is_named_by_the_plot_managers_load_after_it() {
        /// Fixture: the priority the save gave the group.
        const SAVED: u16 = 4;
        /// Fixture: a group the save has and no plot of the install (an add-in's not loaded).
        const ADDIN_GROUP: &str = "addin_group";
        let mut journal = crate::world::Journal::default();
        journal.read_plot_group_from_save(GROUP, SAVED, false, true);
        journal.read_plot_group_from_save(ADDIN_GROUP, SAVED, true, true);
        assert_eq!(journal.groups[0].name, NO_STRING);
        journal.add_plot_group(GROUP, GROUP_NAME);
        journal.add_plot_group("", UNSORTED_QUESTS_NAME);
        let names: Vec<(&str, u32)> = journal.groups.iter().map(|g| (g.resref.as_str(), g.name)).collect();
        assert_eq!(
            names,
            [
                (GROUP, GROUP_NAME),
                (ADDIN_GROUP, NO_STRING),
                ("", UNSORTED_QUESTS_NAME)
            ]
        );
        assert_eq!(journal.groups[0].priority, SAVED);
        assert!(!journal.groups[0].open_in_current);
    }

    /// `Journal::ReadFromSave` (0x006F7290) replays the conversation records from the oldest, skipping one with no lines (0x006F803D),
    /// a reply by `AddPlayerConversationLine` and any other line by `AddConversationLine` (0x006F80B7).
    #[test]
    fn journal_read_from_save_0x006f7290_replays_conversations_skipping_empty_ones() {
        /// Fixture: a speaker's name strref.
        const SPEAKER: u32 = 100;
        /// Fixture: a line's strref.
        const LINE: u32 = 200;
        /// Fixture: a reply's strref.
        const REPLY: u32 = 300;
        let saved = vec![
            vec![[SPEAKER, LINE, 0], [0, REPLY, 1]],
            Vec::new(),
            vec![[SPEAKER, REPLY, 0]],
        ];
        let mut journal = crate::world::Journal::default();
        journal.read_conversations_from_save(&saved);
        assert_eq!(
            journal.conversations,
            [vec![[SPEAKER, LINE, 0], [0, REPLY, 1]], vec![[SPEAKER, REPLY, 0]]]
        );
    }

    /// `Journal::ReadFromSave` (0x006F7290) puts the saved story text (0x407F) back as the journal's (0x006F8211 on), where a save of it
    /// (`Journal::WriteToSave` 0x006ED770) takes the current one.
    #[test]
    fn journal_read_from_save_0x006f7290_restores_the_story_text() {
        /// Fixture: the saved story text's string id.
        const STORY: u32 = 345_678;
        let mut w = crate::world::World::default();
        let mut f = crate::scripting::functions::Functions::new(&mut w);
        crate::world::plots::read_from_save(&mut f, Vec::new(), Vec::new(), Vec::new(), STORY, "");
        assert_eq!(w.interface.story_text, STORY);
    }

    /// An entry with every field set, Updated and an offer included.
    fn written_entry(resref: &str) -> JournalEntry {
        JournalEntry {
            resref: resref.into(),
            parent: "parent".into(),
            group: "group".into(),
            completed: true,
            title: Some(11),
            text: Some(12),
            updated: true,
            area: "area".into(),
            offer_id: "offer".into(),
        }
    }

    fn written_journal() -> Journal {
        Journal {
            active: vec![written_entry("a1"), written_entry("a2")],
            completed: vec![written_entry("c1"), written_entry("c2")],
            bare: vec![written_entry("b1"), written_entry("b2")],
            ..Default::default()
        }
    }

    /// `Journal::WriteToSave` (0x006ED770): the active list (0x4079) whole and in its order, each entry with its Updated
    /// (0x409C, 0x006ED991) and its offer (0x409D, 0x006ED905).
    #[test]
    fn journal_write_to_save_writes_the_active_list_with_updated_and_offer() {
        let j = written_journal();
        let [active, _, _] = j.write_to_save();
        let resrefs: Vec<&str> = active.iter().map(|w| w.entry.resref.as_str()).collect();
        assert_eq!(resrefs, ["a1", "a2"]);
        for w in &active {
            assert_eq!(w.updated, Some(true));
            assert_eq!(w.offer_id, Some("offer"));
        }
        // An entry not updated writes false, not nothing.
        let mut j = written_journal();
        j.active[0].updated = false;
        assert_eq!(j.write_to_save()[0][0].updated, Some(false));
    }

    /// The completed list (0x407A) whole and in its order, without Updated or the offer (no 0x409C/0x409D write in the
    /// loop 0x006ED9FE-0x006EDB26).
    #[test]
    fn journal_write_to_save_writes_the_completed_list_without_updated_or_offer() {
        let j = written_journal();
        let [_, completed, _] = j.write_to_save();
        let resrefs: Vec<&str> = completed.iter().map(|w| w.entry.resref.as_str()).collect();
        assert_eq!(resrefs, ["c1", "c2"]);
        for w in &completed {
            assert_eq!(w.updated, None);
            assert_eq!(w.offer_id, None);
        }
    }

    /// The third list (0x408A, AddEntry's) whole and in its order, without Updated or the offer (0x006EDBB4-0x006EDCE0).
    #[test]
    fn journal_write_to_save_writes_the_third_list_without_updated_or_offer() {
        let j = written_journal();
        let [_, _, bare] = j.write_to_save();
        let resrefs: Vec<&str> = bare.iter().map(|w| w.entry.resref.as_str()).collect();
        assert_eq!(resrefs, ["b1", "b2"]);
        for w in &bare {
            assert_eq!(w.updated, None);
            assert_eq!(w.offer_id, None);
        }
    }

    /// Every list writes each entry's resref, title, text, parent, group, completed byte and area as they are.
    #[test]
    fn journal_write_to_save_keeps_every_entrys_own_fields() {
        let j = written_journal();
        for list in j.write_to_save() {
            for w in list {
                let e = w.entry;
                assert_eq!(
                    (
                        e.parent.as_str(),
                        e.group.as_str(),
                        e.completed,
                        e.title,
                        e.text,
                        e.area.as_str()
                    ),
                    ("parent", "group", true, Some(11), Some(12), "area")
                );
            }
        }
    }

    /// `Journal::WriteToSave` (0x006ED770) only reads the journal: every list holds after it what it held before, the active
    /// entries' Updated and offer included.
    #[test]
    fn journal_write_to_save_leaves_the_journal_as_it_was() {
        let j = written_journal();
        let before = j.clone();
        let written = j.write_to_save();
        assert_eq!(written.iter().map(Vec::len).collect::<Vec<_>>(), [2, 2, 2]);
        drop(written);
        assert_eq!(j.active, before.active);
        assert_eq!(j.completed, before.completed);
        assert_eq!(j.bare, before.bare);
        assert_eq!(j.marked, before.marked);
    }

    /// `ScriptVariableTable::WriteToSave` (0x00705A70) writes a variable only when its changed byte (+0x10) is set: a
    /// variable a template declared and nothing set has it clear; the setters set it.
    #[test]
    fn a_declared_variable_nothing_set_is_not_changed() {
        let mut l = Locals::default();
        l.ints.declare("DECLARED".into(), 5);
        assert!(!l.is_changed(LocalKind::Int, "DECLARED"));
    }

    #[test]
    fn a_variable_a_setter_stored_is_changed() {
        let mut l = Locals::default();
        l.set_int("SET", 3);
        assert_eq!(l.ints["SET"], 3);
        assert!(l.is_changed(LocalKind::Int, "SET"));
    }

    #[test]
    fn the_changed_byte_belongs_to_the_type_and_name() {
        let mut l = Locals::default();
        l.set_int("X", 1);
        assert!(
            !l.is_changed(LocalKind::Float, "X"),
            "one name can be an int and a float apart"
        );
        assert!(!l.is_changed(LocalKind::Int, "Y"));
    }

    #[test]
    fn a_template_declaration_is_not_changed_but_every_other_write_is() {
        let mut l = Locals::default();
        l.ints.declare("DECLARED".into(), 1);
        l.ints.insert("STORED".into(), 2);
        *l.ints.get_mut("DECLARED").unwrap() += 1;
        assert!(
            l.is_changed(LocalKind::Int, "DECLARED"),
            "edited in place: a setter's write"
        );
        assert!(l.is_changed(LocalKind::Int, "STORED"));
        l.floats.declare("F".into(), 1.0);
        assert!(!l.is_changed(LocalKind::Float, "F"));
    }

    #[test]
    fn an_engine_write_sets_the_changed_byte() {
        let mut world = World::default();
        let c = world.add(ObjectType::Creature, "c", "c", 0, Vec3::ZERO);
        assert!(crate::conversation::restore_ambient(&mut world, c, 4));
        let l = &world.get(c).unwrap().locals;
        assert!(l.is_changed(LocalKind::Int, "AMBIENT_ANIM_PATTERN"));
        assert!(l.is_changed(LocalKind::Int, "AMBIENT_SYSTEM_STATE"));
    }

    /// An item object with its item data, held by `owner` (OBJECT_INVALID for none).
    fn cc_item(w: &mut World, tag: &str, owner: u32) -> u32 {
        let id = w.add(ObjectType::Item, tag, "", OBJECT_INVALID, Vec3::ZERO);
        let mut data = crate::game::items::ItemData::of(&crate::game::items::ItemTemplate::default());
        data.owner = owner;
        w.get_mut(id).unwrap().item = Some(data);
        id
    }

    fn set_runes(w: &mut World, item: u32, runes: Vec<u32>) {
        w.get_mut(item).unwrap().item.as_mut().unwrap().runes = runes;
    }

    /// `~CCItem` 0x00755F60: `AIMaster::ClearAILevel` (CALL 0x0075607A) takes an item a script gave a level off that
    /// level's list, the others keeping their order.
    #[test]
    fn cc_item_destructor_0x00755f60_takes_the_item_off_its_ai_level_list() {
        let mut w = World::default();
        let ids: Vec<u32> = (0..3)
            .map(|i| cc_item(&mut w, &format!("i{i}"), OBJECT_INVALID))
            .collect();
        for &id in &ids {
            crate::ai::ai_level::set_ai_level(&mut w, id, 2);
        }
        assert_eq!(w.slice.list(2), ids.as_slice(), "fixture: listed");
        w.destroy(ids[1]);
        assert_eq!(w.slice.list(2), &[ids[0], ids[2]]);
    }

    /// `~CCItem` 0x00755F60: an item holding no level (-1) changes no list (`ClearAILevel` 0x0064B240 does nothing for a
    /// level outside 0 to 4, 0x0064B24D).
    #[test]
    fn cc_item_destructor_0x00755f60_an_unlevelled_item_changes_no_list() {
        let mut w = World::default();
        let listed = cc_item(&mut w, "listed", OBJECT_INVALID);
        crate::ai::ai_level::set_ai_level(&mut w, listed, 0);
        let lists: Vec<Vec<u32>> = (0..5).map(|l| w.slice.list(l).to_vec()).collect();
        let plain = cc_item(&mut w, "plain", OBJECT_INVALID);
        w.destroy(plain);
        let after: Vec<Vec<u32>> = (0..5).map(|l| w.slice.list(l).to_vec()).collect();
        assert_eq!(after, lists);
    }

    /// `~CCItem` 0x00755F60: each rune in the item's slots (+0x4BC) is destroyed with it, in slot order (the loop
    /// 0x00756016 to 0x00756059).
    #[test]
    fn cc_item_destructor_0x00755f60_destroys_its_runes_in_slot_order() {
        let mut w = World::default();
        let sword = cc_item(&mut w, "sword", OBJECT_INVALID);
        let (a, b) = (
            cc_item(&mut w, "a", OBJECT_INVALID),
            cc_item(&mut w, "b", OBJECT_INVALID),
        );
        set_runes(&mut w, sword, vec![b, a]);
        w.destroyed.clear();
        w.destroy(sword);
        assert!(w.get(a).is_none() && w.get(b).is_none());
        let at = |id: u32| w.destroyed.iter().position(|&d| d == id).unwrap();
        assert!(at(b) < at(a));
    }

    /// `~CCItem` 0x00755F60: a rune slot holding -1 is skipped (`CMP EAX,-1 / JZ` at 0x00756035), the runes after it still
    /// destroyed.
    #[test]
    fn cc_item_destructor_0x00755f60_skips_an_empty_rune_slot() {
        let mut w = World::default();
        let sword = cc_item(&mut w, "sword", OBJECT_INVALID);
        let rune = cc_item(&mut w, "rune", OBJECT_INVALID);
        let other = cc_item(&mut w, "other", OBJECT_INVALID);
        set_runes(&mut w, sword, vec![OBJECT_INVALID, rune]);
        w.destroyed.clear();
        w.destroy(sword);
        assert!(w.get(rune).is_none());
        assert!(w.get(other).is_some());
        let mut gone = w.destroyed.clone();
        gone.sort_unstable();
        let mut want = vec![sword, rune];
        want.sort_unstable();
        assert_eq!(gone, want);
    }

    /// `~CCItem` 0x00755F60: a rune id naming no object is skipped (`GetItemById` null, `TEST EAX,EAX / JZ` at 0x00756046).
    #[test]
    fn cc_item_destructor_0x00755f60_skips_a_rune_id_naming_nothing() {
        let mut w = World::default();
        let sword = cc_item(&mut w, "sword", OBJECT_INVALID);
        let gone = cc_item(&mut w, "gone", OBJECT_INVALID);
        let rune = cc_item(&mut w, "rune", OBJECT_INVALID);
        w.destroy(gone);
        set_runes(&mut w, sword, vec![gone, rune]);
        w.destroyed.clear();
        assert!(w.destroy(sword).is_some());
        assert!(w.get(rune).is_none());
        assert!(!w.destroyed.contains(&gone));
    }

    /// `~CCItem` 0x00755F60: the item leaves the module's tag index (0x00600270, CALL 0x00755FEB): its tag finds nothing.
    #[test]
    fn cc_item_destructor_0x00755f60_the_item_is_no_longer_found_by_tag() {
        let mut w = World::default();
        let item = cc_item(&mut w, "lonely_tag", OBJECT_INVALID);
        assert_eq!(w.by_tag("lonely_tag", 0), Some(item), "fixture: found");
        w.destroy(item);
        assert_eq!(w.by_tag("lonely_tag", 0), None);
    }

    /// `~CCItem` 0x00755F60: 0x00600270 removes the entry matching the item's id (0x00600332): the others of its tag stay
    /// found, in their order.
    #[test]
    fn cc_item_destructor_0x00755f60_other_objects_of_its_tag_stay_found() {
        let mut w = World::default();
        let ids: Vec<u32> = (0..3).map(|_| cc_item(&mut w, "same", OBJECT_INVALID)).collect();
        let before = w.tagged("same");
        w.destroy(ids[1]);
        let want: Vec<u32> = before.into_iter().filter(|&i| i != ids[1]).collect();
        assert_eq!(w.tagged("same"), want);
    }

    /// `CCModule::FindTagIndex` 0x005FF370 compares the tag unit by unit, an exact `CMP DX, word ptr [ECX]` (0x005FF3FB):
    /// a tag in another case is another tag.
    #[test]
    fn find_tag_index_0x005ff370_the_tag_is_compared_case_sensitively() {
        let mut w = World::default();
        let m = w.module();
        let o = w.add(ObjectType::Placeable, "Chest", "", m, Vec3::ZERO);
        assert_eq!(w.by_tag("Chest", 0), Some(o));
        assert_eq!(w.by_tag("chest", 0), None);
        assert_eq!(w.by_tag("CHEST", 0), None);
    }

    /// `CCModule::FindTagIndex` 0x005FF370 answers the lower bound of the tag: the callers' walk from it finds every object of
    /// the tag and no other.
    #[test]
    fn find_tag_index_0x005ff370_every_object_of_the_tag_is_found_and_no_other() {
        let mut w = World::default();
        let m = w.module();
        let a = w.add(ObjectType::Placeable, "b", "", m, Vec3::ZERO);
        w.add(ObjectType::Placeable, "a", "", m, Vec3::ZERO);
        let b = w.add(ObjectType::Placeable, "b", "", m, Vec3::ZERO);
        w.add(ObjectType::Placeable, "c", "", m, Vec3::ZERO);
        w.add(ObjectType::Placeable, "bb", "", m, Vec3::ZERO);
        let mut found = w.tagged("b");
        found.sort_unstable();
        let mut want = vec![a, b];
        want.sort_unstable();
        assert_eq!(found, want);
    }

    /// `CCModule::SetNamedSlot` 0x00602650 inserts at `FindTagIndex`'s (0x005FF370) lower bound, before every entry of the
    /// same tag: the newest registration comes first, and a SetTag to the same tag brings an object to the front.
    #[test]
    fn find_tag_index_0x005ff370_the_newest_registration_of_a_tag_comes_first() {
        let mut w = World::default();
        let m = w.module();
        let first = w.add(ObjectType::Placeable, "same", "", m, Vec3::ZERO);
        let second = w.add(ObjectType::Placeable, "same", "", m, Vec3::ZERO);
        assert_eq!(w.tagged("same"), vec![second, first]);
        w.retag(first, "same");
        assert_eq!(w.tagged("same"), vec![first, second]);
        assert_eq!(w.by_tag("same", 0), Some(first));
        assert_eq!(w.by_tag("same", 1), Some(second));
        assert_eq!(w.by_tag("same", 2), None);
    }

    /// `CCModule::FindTagIndex` 0x005FF370 over an index with no entry of the tag (or an empty one, answered 0 at
    /// 0x005FF3AD): the walk finds nothing.
    #[test]
    fn find_tag_index_0x005ff370_a_tag_no_entry_has_finds_nothing() {
        let mut w = World::default();
        assert!(w.tagged("nobody").is_empty());
        let m = w.module();
        w.add(ObjectType::Placeable, "somebody", "", m, Vec3::ZERO);
        assert!(w.tagged("nobody").is_empty());
        assert_eq!(w.by_tag("nobody", 0), None);
    }

    /// EqualsNoCase at 0x005FF65B, the type at 0x005FF6C8, the entry's id at 0x005FF6F0: an object of the tag in another
    /// case and of the type asked is found. The asked tag sorts just before the waypoint's, no other tag between them (the
    /// world's hero, "player", sorts before both), so the walk reaches it (0x005FF662).
    #[test]
    fn cc_module_get_object_id_by_tag_0x005ff580_finds_the_tag_without_case_and_the_type() {
        let mut w = World::default();
        let m = w.module();
        let wp = w.add(ObjectType::Waypoint, "wp_gate", "", m, Vec3::ZERO);
        assert_eq!(w.get_object_id_by_tag("wp_gate", ObjectType::Waypoint, 0), Some(wp));
        assert_eq!(w.get_object_id_by_tag("wp_GATE", ObjectType::Waypoint, 0), Some(wp));
    }

    /// OR EAX, -1 at 0x005FF71C: a tag no object has, or one only another type has, finds none.
    #[test]
    fn cc_module_get_object_id_by_tag_0x005ff580_nothing_of_the_tag_and_type_is_none() {
        let mut w = World::default();
        let m = w.module();
        w.add(ObjectType::Placeable, "chest", "", m, Vec3::ZERO);
        assert_eq!(w.get_object_id_by_tag("nobody", ObjectType::Placeable, 0), None);
        assert_eq!(w.get_object_id_by_tag("chest", ObjectType::Waypoint, 0), None);
    }

    /// FindTagIndex at 0x005FF5DC: the walk starts at the asked tag's case-sensitive lower bound, so 'AB', which sorts
    /// before 'ab', is not reached by 'ab'; 'ab' sorts after 'AB' and is reached by it.
    #[test]
    fn cc_module_get_object_id_by_tag_0x005ff580_starts_at_the_case_sensitive_lower_bound() {
        let mut w = World::default();
        let m = w.module();
        w.add(ObjectType::Waypoint, "AB", "", m, Vec3::ZERO);
        assert_eq!(w.get_object_id_by_tag("ab", ObjectType::Waypoint, 0), None);
        let mut w = World::default();
        let m = w.module();
        let low = w.add(ObjectType::Waypoint, "ab", "", m, Vec3::ZERO);
        assert_eq!(w.get_object_id_by_tag("AB", ObjectType::Waypoint, 0), Some(low));
    }

    /// JZ at 0x005FF662: the walk stops at the first tag that differs without case, of whatever type. A placeable 'Ac' sorts
    /// between 'Ab' and the waypoint 'aB', so 'Ab' does not reach the waypoint.
    #[test]
    fn cc_module_get_object_id_by_tag_0x005ff580_stops_at_the_first_other_tag() {
        let mut w = World::default();
        let m = w.module();
        let wp = w.add(ObjectType::Waypoint, "aB", "", m, Vec3::ZERO);
        assert_eq!(w.get_object_id_by_tag("Ab", ObjectType::Waypoint, 0), Some(wp));
        w.add(ObjectType::Placeable, "Ac", "", m, Vec3::ZERO);
        assert_eq!(w.get_object_id_by_tag("Ab", ObjectType::Waypoint, 0), None);
    }

    /// JNZ at 0x005FF6CC: an object of the tag but another type is passed over and the walk goes on to the next.
    #[test]
    fn cc_module_get_object_id_by_tag_0x005ff580_passes_over_another_type() {
        let mut w = World::default();
        let m = w.module();
        let wp = w.add(ObjectType::Waypoint, "same", "", m, Vec3::ZERO);
        w.add(ObjectType::Placeable, "same", "", m, Vec3::ZERO);
        assert_eq!(w.get_object_id_by_tag("same", ObjectType::Waypoint, 0), Some(wp));
    }

    /// SUB at 0x005FF6D5: `skip` counts down over the matches of the type only; the one reached at 0 is answered.
    #[test]
    fn cc_module_get_object_id_by_tag_0x005ff580_skip_counts_matches_of_the_type() {
        let mut w = World::default();
        let m = w.module();
        let oldest = w.add(ObjectType::Waypoint, "t", "", m, Vec3::ZERO);
        w.add(ObjectType::Placeable, "t", "", m, Vec3::ZERO);
        let newest = w.add(ObjectType::Waypoint, "t", "", m, Vec3::ZERO);
        assert_eq!(w.get_object_id_by_tag("t", ObjectType::Waypoint, 0), Some(newest));
        assert_eq!(w.get_object_id_by_tag("t", ObjectType::Waypoint, 1), Some(oldest));
        assert_eq!(w.get_object_id_by_tag("t", ObjectType::Waypoint, 2), None);
    }

    /// SetNamedSlot 0x00602650 inserts at the lower bound: of equal tags the newest registration is found, and a SetTag to
    /// the same tag brings an object to the front.
    #[test]
    fn cc_module_get_object_id_by_tag_0x005ff580_the_newest_of_a_tag_comes_first() {
        let mut w = World::default();
        let m = w.module();
        let first = w.add(ObjectType::Waypoint, "same", "", m, Vec3::ZERO);
        let second = w.add(ObjectType::Waypoint, "same", "", m, Vec3::ZERO);
        assert_eq!(w.get_object_id_by_tag("same", ObjectType::Waypoint, 0), Some(second));
        w.retag(first, "same");
        assert_eq!(w.get_object_id_by_tag("same", ObjectType::Waypoint, 0), Some(first));
    }

    /// ECString::Left with 0x40 at 0x005FF5BF: tags agreeing in their first `TAG_INDEX_UNITS` units match.
    #[test]
    fn cc_module_get_object_id_by_tag_0x005ff580_only_the_first_units_are_compared() {
        let mut w = World::default();
        let m = w.module();
        let stem = "x".repeat(TAG_INDEX_UNITS);
        let o = w.add(ObjectType::Waypoint, &format!("{stem}a"), "", m, Vec3::ZERO);
        assert_eq!(
            w.get_object_id_by_tag(&format!("{stem}B"), ObjectType::Waypoint, 0),
            Some(o)
        );
        assert_eq!(w.get_object_id_by_tag(&stem[1..], ObjectType::Waypoint, 0), None);
    }

    /// EqualsNoCase 0x004C0AA0 at 0x005FF65B: the lengths must be equal (0x004C0AC6) and only A to Z are folded
    /// (WideEqualNoCase 0x004C0350, 0x004C037C .. 0x004C0391). The walk reaches the entry in each case here (the asked tag
    /// sorts before it), and it is another tag: a letter outside ASCII in its other case, and a tag the asked one begins.
    #[test]
    fn cc_module_get_object_id_by_tag_0x005ff580_folds_ascii_letters_only_and_needs_the_whole_tag() {
        let mut w = World::default();
        let m = w.module();
        let accented = w.add(ObjectType::Waypoint, "\u{e9}t\u{e9}", "", m, Vec3::ZERO);
        assert_eq!(w.get_object_id_by_tag("\u{c9}t\u{e9}", ObjectType::Waypoint, 0), None);
        assert_eq!(
            w.get_object_id_by_tag("\u{e9}T\u{e9}", ObjectType::Waypoint, 0),
            Some(accented)
        );
        let mut w = World::default();
        let m = w.module();
        let whole = w.add(ObjectType::Waypoint, "gate_north", "", m, Vec3::ZERO);
        assert_eq!(w.get_object_id_by_tag("gate", ObjectType::Waypoint, 0), None);
        assert_eq!(
            w.get_object_id_by_tag("GATE_NORTH", ObjectType::Waypoint, 0),
            Some(whole)
        );
    }

    /// PUSH 0x0 at 0x005FF89B: none skipped, so of the waypoints of a tag (matched without case) the newest registered is
    /// answered, and a SetTag to the same tag makes an older one the newest.
    #[test]
    fn cc_module_get_waypoint_id_by_tag_0x005ff890_finds_the_newest_waypoint_of_the_tag() {
        let mut w = World::default();
        let m = w.module();
        let older = w.add(ObjectType::Waypoint, "wp", "", m, Vec3::ZERO);
        let newest = w.add(ObjectType::Waypoint, "wp", "", m, Vec3::ZERO);
        assert_eq!(w.get_waypoint_id_by_tag("wP"), Some(newest));
        assert_eq!(w.get_waypoint_id_by_tag("wp"), Some(newest));
        w.retag(older, "wp");
        assert_eq!(w.get_waypoint_id_by_tag("wp"), Some(older));
    }

    /// The type byte from 0x00B59402 at 0x005FF890: only a waypoint is answered; a newer object of another type with the
    /// tag is passed over, and a tag only other types have finds none.
    #[test]
    fn cc_module_get_waypoint_id_by_tag_0x005ff890_only_a_waypoint_is_answered() {
        let mut w = World::default();
        let m = w.module();
        let wp = w.add(ObjectType::Waypoint, "spot", "", m, Vec3::ZERO);
        w.add(ObjectType::Placeable, "spot", "", m, Vec3::ZERO);
        w.add(ObjectType::Trigger, "spot", "", m, Vec3::ZERO);
        assert_eq!(w.get_waypoint_id_by_tag("spot"), Some(wp));
        w.add(ObjectType::Placeable, "chest", "", m, Vec3::ZERO);
        assert_eq!(w.get_waypoint_id_by_tag("chest"), None);
    }

    /// CALL 0x005FF580 then RET 0x4: GetObjectIdByTag's none is passed through for a tag no waypoint has.
    #[test]
    fn cc_module_get_waypoint_id_by_tag_0x005ff890_no_waypoint_of_the_tag_is_none() {
        let mut w = World::default();
        assert_eq!(w.get_waypoint_id_by_tag("wp_gate"), None);
        let m = w.module();
        w.add(ObjectType::Waypoint, "wp_other", "", m, Vec3::ZERO);
        assert_eq!(w.get_waypoint_id_by_tag("wp_gate"), None);
    }

    /// The index holds a tag cut to its first `TAG_INDEX_UNITS` units and GetObjectByTag (0x005FF450) cuts the asked one the
    /// same before `FindTagIndex` (0x005FF370): tags agreeing in those units find the same objects.
    #[test]
    fn find_tag_index_0x005ff370_only_the_first_64_units_are_compared() {
        let mut w = World::default();
        let m = w.module();
        let stem = "x".repeat(TAG_INDEX_UNITS);
        let o = w.add(ObjectType::Placeable, &format!("{stem}a"), "", m, Vec3::ZERO);
        assert_eq!(w.by_tag(&format!("{stem}b"), 0), Some(o));
        assert_eq!(w.by_tag(&stem, 0), Some(o));
        assert_eq!(w.by_tag(&stem[1..], 0), None);
    }

    /// `~CCItem` 0x00755F60 ends in `~CCObject` (0x0069A140, CALL 0x00756251): the item is gone and reported destroyed.
    #[test]
    fn cc_item_destructor_0x00755f60_the_item_is_gone_and_reported() {
        let mut w = World::default();
        let item = cc_item(&mut w, "x", OBJECT_INVALID);
        w.destroyed.clear();
        assert!(w.destroy(item).is_some());
        assert!(w.get(item).is_none());
        assert_eq!(w.destroyed, [item]);
    }

    /// `~CCItem` 0x00755F60: a held item destroyed leaves its holder (the possessor link +0x4E8 `CCItem::GetArea`
    /// 0x00753030 reads): out of the inventory and out of its slot.
    #[test]
    fn cc_item_destructor_0x00755f60_a_held_item_leaves_its_holder() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", OBJECT_INVALID, Vec3::ZERO);
        let packed = cc_item(&mut w, "packed", c);
        let worn = cc_item(&mut w, "worn", c);
        let kept = cc_item(&mut w, "kept", c);
        let o = w.get_mut(c).unwrap();
        o.inventory = vec![packed, kept];
        o.equipped.insert(crate::game::items::SLOT_MAIN, worn);
        w.destroy(packed);
        w.destroy(worn);
        let o = w.get(c).unwrap();
        assert_eq!(o.inventory, [kept]);
        assert!(!o.equipped.values().any(|&i| i == worn));
    }

    /// A world in explore whose controlled creature is in an area, and a living creature of group 1 (hostile to the party's)
    /// in it, its hostility cached as its grouping writes it.
    fn dialog_leave_scene() -> (World, u32) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "area", "area", w.module(), Vec3::ZERO);
        let hero = w.add(ObjectType::Creature, "hero", "hero", area, Vec3::new(500.0, 500.0, 0.0));
        crate::game::party::selection::select(&mut crate::scripting::functions::Functions::new(&mut w), hero, false);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.get_mut(c).unwrap().state.insert("group", 1);
        crate::game::combat::perception::cache_hostility(&mut w, c);
        w.set_dead_for_test(c, false);
        w.switch_mode(GameMode::Explore, true);
        (w, c)
    }

    /// `GameModeDialog::Leave` 0x006910D0: `ReactivateHostiles` (0x00691200) comes before the conversation's deletion
    /// (`~Conversation` at 0x006912D0), so the end action finds the hostiles the dialogue deactivated active again.
    #[test]
    fn game_mode_dialog_leave_0x006910d0_reactivates_the_hostiles_before_the_end_action() {
        let (mut w, c) = dialog_leave_scene();
        w.switch_mode(GameMode::Dialog, true);
        assert!(!w.get(c).unwrap().active, "the dialogue deactivated it");
        let mut during = None;
        w.leave_dialogue_with(|w| during = Some(w.get(c).unwrap().active));
        assert_eq!(during, Some(true));
        assert!(w.get(c).unwrap().active);
    }

    /// `GameModeDialog::Leave` 0x006910D0: the conversation is deleted (its end action run) inside the leave, once, with the
    /// mode still dialogue (4): before the next mode's enter, which the controller's switch makes after the leave returns.
    #[test]
    fn game_mode_dialog_leave_0x006910d0_runs_the_end_action_once_in_dialogue_mode() {
        let (mut w, _) = dialog_leave_scene();
        w.switch_mode(GameMode::Dialog, true);
        let mut modes = Vec::new();
        w.leave_dialogue_with(|w| modes.push(w.interface.game_mode));
        assert_eq!(modes, [GameMode::Dialog]);
        assert_eq!(
            w.interface.game_mode,
            GameMode::Explore,
            "the base mode entered after the leave"
        );
    }

    /// `GameModeCutscene::MarkFinished` 0x00691F40 sets +0xCC (0x00691FD7), which `IsFinished` (0x006922D0) reads: until then
    /// a screen asked during the cut waits on the stack; once set, the controller's take takes it before the base slot.
    #[test]
    fn mark_finished_0x00691f40_lets_the_take_have_the_stack_first() {
        let mut w = World::default();
        w.switch_mode(GameMode::Explore, true);
        w.switch_mode(GameMode::Cutscene, true);
        w.switch_mode(GameMode::Gui, false);
        assert_eq!(
            w.interface.game_mode,
            GameMode::Cutscene,
            "the cut takes no request while it plays"
        );
        w.leave_cutscene();
        assert_eq!(w.interface.game_mode, GameMode::Gui);
    }

    /// With the stack empty, the take at the cut's end has the standing base slot (`TakeRequest` 0x00640C60 with the mode
    /// finished): the explore the cut was asked from.
    #[test]
    fn mark_finished_0x00691f40_lets_the_take_have_the_base_slot_with_the_stack_empty() {
        let mut w = World::default();
        w.switch_mode(GameMode::Explore, true);
        w.switch_mode(GameMode::Cutscene, true);
        assert_eq!(w.interface.game_mode, GameMode::Cutscene);
        w.leave_cutscene();
        assert_eq!(w.interface.game_mode, GameMode::Explore);
    }

    /// `GameModeCutscene::IsFinished` 0x006922D0 answers +0xCC, clear until the cut ends: every request waits under a
    /// playing cut, a stack mode's, a base mode's and a second cut's alike.
    #[test]
    fn is_finished_0x006922d0_is_false_while_the_cut_plays_so_every_request_waits() {
        let mut w = World::default();
        w.switch_mode(GameMode::Explore, true);
        w.switch_mode(GameMode::Cutscene, true);
        for mode in [
            GameMode::Dialog,
            GameMode::Gui,
            GameMode::Cutscene,
            GameMode::Combat,
            GameMode::Explore,
        ] {
            assert!(w.mode_request_waits(mode), "{mode:?} waits");
        }
    }

    /// Unfinished, the cut keeps a stack request asked during it on the controller's stack, through the controller's update.
    #[test]
    fn is_finished_0x006922d0_keeps_a_stack_request_queued_while_the_cut_plays() {
        let mut w = World::default();
        w.switch_mode(GameMode::Explore, true);
        w.switch_mode(GameMode::Cutscene, true);
        w.switch_mode(GameMode::Gui, false);
        w.tick(w.now);
        assert_eq!(w.interface.game_mode, GameMode::Cutscene);
        assert_eq!(
            w.interface.mode_requests.iter().map(|r| r.mode).collect::<Vec<_>>(),
            [GameMode::Gui]
        );
    }

    /// Finished (the cut's end), the take has the stack first: the conversation asked during the cut, not the combat filed
    /// in the base slot meanwhile, which goes on waiting there.
    #[test]
    fn is_finished_0x006922d0_once_set_the_take_has_the_stack_before_the_base_slot() {
        let mut w = World::default();
        w.switch_mode(GameMode::Explore, true);
        w.switch_mode(GameMode::Cutscene, true);
        w.switch_mode(GameMode::Dialog, true);
        w.switch_mode(GameMode::Combat, false);
        assert_eq!(w.interface.game_mode, GameMode::Cutscene);
        w.leave_cutscene();
        assert_eq!(w.interface.game_mode, GameMode::Dialog);
        assert!(w.interface.mode_requests.is_empty());
        assert_eq!(w.interface.base_mode, GameMode::Combat, "the base slot still waits");
    }

    /// Finished with the stack empty, the take has the base slot: the base mode filed during the cut.
    #[test]
    fn is_finished_0x006922d0_once_set_with_the_stack_empty_the_take_has_the_filed_base() {
        let mut w = World::default();
        w.switch_mode(GameMode::Explore, true);
        w.switch_mode(GameMode::Cutscene, true);
        w.switch_mode(GameMode::Combat, false);
        assert_eq!(w.interface.game_mode, GameMode::Cutscene);
        assert_eq!(w.interface.base_mode, GameMode::Combat);
        w.leave_cutscene();
        assert_eq!(w.interface.game_mode, GameMode::Combat);
    }

    /// `GameModeCutscene::Leave` (0x00692450) runs the end script (0x006925E9) before it lets the world go (0x005D5540(0) at
    /// 0x006925F5): until the host's word at the cut's end the world is held and the mode is 5, which the script sees; after
    /// it the world runs again in the mode taken.
    #[test]
    fn leave_0x00692450_lets_the_world_go_after_the_end_script() {
        let mut w = World::default();
        w.switch_mode(GameMode::Explore, true);
        w.switch_mode(GameMode::Cutscene, true);
        assert!(w.world_held());
        assert_eq!(w.interface.game_mode, GameMode::Cutscene, "the script runs in mode 5");
        w.leave_cutscene();
        assert!(!w.world_held());
        assert_eq!(w.interface.game_mode, GameMode::Explore);
    }

    /// `GameModeCutscene::Enter` (0x00692980) holds the world (`SetWorldClocksStopped(1)` at 0x00692B17): explore holds
    /// nothing, the cut does, and a delayed event waits through it.
    #[test]
    fn enter_0x00692980_holds_the_world() {
        let mut w = World::default();
        w.switch_mode(GameMode::Explore, true);
        assert!(!w.world_held());
        w.switch_mode(GameMode::Cutscene, true);
        assert!(w.world_held());
        assert_eq!(w.interface.game_mode, GameMode::Cutscene);
    }

    /// The cutscene's enter runs the base `GameMode::Enter` (the CALL at 0x006929E2), which asks the band pass at once
    /// (0x00694B99).
    #[test]
    fn enter_0x00692980_asks_the_band_pass() {
        let mut w = World::default();
        w.switch_mode(GameMode::Explore, true);
        w.band_pass_due = false;
        w.switch_mode(GameMode::Cutscene, true);
        assert!(w.band_pass_due);
    }

    /// `CCParty::RemoveMembersAreaEntries` (0x006300B0) is called by the cutscene's enter (0x00692BFA) and the dialogue's
    /// (0x0068FE40), each time the mode is entered: once asked, the host's take answers it once; explore asks none.
    #[test]
    fn enter_0x00692980_lets_the_partys_area_slots_go_at_each_enter() {
        let mut w = World::default();
        w.switch_mode(GameMode::Explore, true);
        assert!(!w.take_area_entries_released(), "explore's enter asks none");
        w.switch_mode(GameMode::Cutscene, true);
        assert!(w.take_area_entries_released());
        assert!(!w.take_area_entries_released(), "taken once");
        // The cut takes no request while it plays: it is left first, for the standing base mode.
        w.leave_cutscene();
        assert_eq!(w.interface.game_mode, GameMode::Explore);
        assert!(
            !w.take_area_entries_released(),
            "explore's enter after the cut asks none"
        );
        w.switch_mode(GameMode::Dialog, true);
        assert_eq!(w.interface.game_mode, GameMode::Dialog);
        assert!(w.take_area_entries_released(), "the dialogue's enter asks it too");
    }

    /// A cut that follows a cut (5 to 5, the take at the first one's end) enters the mode again, and its enter lets the slots
    /// go again (0x00692BFA): the mode not changing does not spare it.
    #[test]
    fn enter_0x00692980_lets_the_slots_go_for_a_cut_following_a_cut() {
        let mut w = World::default();
        w.switch_mode(GameMode::Explore, true);
        w.load_cutscene("first".into(), Vec::new());
        w.tick(w.now);
        assert_eq!(w.interface.game_mode, GameMode::Cutscene);
        assert!(w.take_area_entries_released());
        w.load_cutscene("second".into(), Vec::new());
        w.tick(w.now);
        assert!(!w.take_area_entries_released(), "the second waits under the first");
        w.leave_cutscene();
        assert_eq!(w.cutscene.as_deref(), Some("second"));
        assert_eq!(w.interface.game_mode, GameMode::Cutscene);
        assert!(w.take_area_entries_released());
    }

    /// 0x006925F5 lets the world go unconditionally: a conversation the cut's end takes from the stack runs with the world
    /// let go too (the dialogue mode holds nothing).
    #[test]
    fn leave_0x00692450_lets_the_world_go_into_a_conversation_too() {
        let mut w = World::default();
        w.switch_mode(GameMode::Explore, true);
        w.switch_mode(GameMode::Cutscene, true);
        w.switch_mode(GameMode::Dialog, true);
        assert!(w.world_held());
        w.leave_cutscene();
        assert_eq!(w.interface.game_mode, GameMode::Dialog);
        assert!(!w.world_held());
    }

    /// `CClientExoApp::GetGameObjectById` (0x005D5840): an id the world holds gives that object itself, the pointer
    /// `GetGameObject` (0x00A58190) stored at 0x00A581CA and the `AND` at 0x005D5869 keeps.
    #[test]
    fn get_game_object_by_id_0x005d5840_gives_the_object_the_id_names() {
        let mut w = World::default();
        let a = w.add(ObjectType::Creature, "a", "a", OBJECT_INVALID, Vec3::new(1.0, 2.0, 3.0));
        let b = w.add(ObjectType::Placeable, "b", "b", OBJECT_INVALID, Vec3::ZERO);
        let found = w.get(a).expect("a creature the world holds");
        assert_eq!(
            (found.id, found.kind, found.tag.as_str()),
            (a, ObjectType::Creature, "a")
        );
        assert_eq!(found.position, Vec3::new(1.0, 2.0, 3.0));
        let found = w.get(b).expect("a placeable the world holds");
        assert_eq!(
            (found.id, found.kind, found.tag.as_str()),
            (b, ObjectType::Placeable, "b")
        );
    }

    /// 0x005D5840 does not cast through slot +0x18: the module, an area and the party are game objects and are found,
    /// where `GetObjectById` (0x005D5BE0, `World::object`) finds none of them.
    #[test]
    fn get_game_object_by_id_0x005d5840_finds_the_module_an_area_and_the_party() {
        let mut w = World::default();
        let module = w.add(ObjectType::Module, "m", "m", OBJECT_INVALID, Vec3::ZERO);
        let area = w.add(ObjectType::Area, "ar", "ar", module, Vec3::ZERO);
        let party = w.add(ObjectType::Party, "", "", OBJECT_INVALID, Vec3::ZERO);
        for (id, kind) in [
            (module, ObjectType::Module),
            (area, ObjectType::Area),
            (party, ObjectType::Party),
        ] {
            assert_eq!(w.get(id).map(|o| (o.id, o.kind)), Some((id, kind)), "{kind:?}");
            assert!(w.object(id).is_none(), "GetObjectById's cast leaves out {kind:?}");
        }
    }

    /// An id the world does not hold gives null: the out slot cleared (0x005D5850, 0x00A5819C) and the `FindObject` miss
    /// (`JZ` at 0x00A581B4) masked to 0 (0x005D585D..0x005D5869). OBJECT_INVALID and 0 name no object either.
    #[test]
    fn get_game_object_by_id_0x005d5840_gives_nothing_for_an_id_not_held() {
        let mut w = World::default();
        let a = w.add(ObjectType::Creature, "a", "a", OBJECT_INVALID, Vec3::ZERO);
        assert!(w.get(a).is_some());
        for id in [0x0012_3456, OBJECT_INVALID, 0, a + 1000] {
            assert!(w.get(id).is_none(), "id {id:#x}");
        }
    }

    /// The lookup changes nothing: the object `FindObject` takes is handed back (`ReleaseObjectPtr` 0x004D68B0 at
    /// 0x00A581D8), so the same id is found again, the same object, and the world holds as many objects as before.
    #[test]
    fn get_game_object_by_id_0x005d5840_leaves_the_object_to_be_found_again() {
        let mut w = World::default();
        let a = w.add(ObjectType::Creature, "a", "a", OBJECT_INVALID, Vec3::new(4.0, 5.0, 6.0));
        let count = w.objects.len();
        let first = w.get(a).map(|o| (o.id, o.kind, o.position));
        let second = w.get(a).map(|o| (o.id, o.kind, o.position));
        assert_eq!(first, Some((a, ObjectType::Creature, Vec3::new(4.0, 5.0, 6.0))));
        assert_eq!(first, second);
        assert_eq!(w.objects.len(), count);
    }

    /// `CClientExoApp::GetPlaceableById` (0x005D5B40) as its callers read it: the object `World::get` finds, kept only when
    /// its type byte is the placeable's (0x005D5B6F against 0x00B59400).
    fn placeable_by_id(w: &World, id: u32) -> Option<&Object> {
        w.get(id).filter(|o| o.kind == ObjectType::Placeable)
    }

    /// 0x005D5B40: an id naming a placeable gives that placeable itself (slot +0x24 at 0x005D5B7C, the `CCPlaceable` cast,
    /// answers the object). The type byte it compares, 10 (0x00B59400), is `OBJECT_TYPE_PLACEABLE`'s bit 1 << (10 - 1),
    /// as the module's 3 and an area's 4 are 4 and 8.
    #[test]
    fn get_placeable_by_id_0x005d5b40_gives_the_placeable_the_id_names() {
        assert_eq!(ObjectType::Placeable.bit(), 1 << (10 - 1));
        assert_eq!(ObjectType::Module.bit(), 1 << (3 - 1));
        assert_eq!(ObjectType::Area.bit(), 1 << (4 - 1));
        let mut w = World::default();
        let p = w.add(
            ObjectType::Placeable,
            "chest",
            "chest",
            OBJECT_INVALID,
            Vec3::new(1.0, 2.0, 3.0),
        );
        let found = placeable_by_id(&w, p).expect("a placeable the world holds");
        assert_eq!(
            (found.id, found.kind, found.tag.as_str()),
            (p, ObjectType::Placeable, "chest")
        );
        assert_eq!(found.position, Vec3::new(1.0, 2.0, 3.0));
    }

    /// 0x005D5B40: an id the world does not hold gives null (`GetGameObject` fails, `JNZ` at 0x005D5B63, EAX cleared at
    /// 0x005D5B82); OBJECT_INVALID and 0 too.
    #[test]
    fn get_placeable_by_id_0x005d5b40_gives_nothing_for_an_id_not_held() {
        let mut w = World::default();
        let p = w.add(ObjectType::Placeable, "chest", "chest", OBJECT_INVALID, Vec3::ZERO);
        for id in [0x0012_3456, OBJECT_INVALID, 0, p + 1000] {
            assert!(placeable_by_id(&w, id).is_none(), "id {id:#x}");
        }
    }

    /// 0x005D5B40: any object whose type byte is not the placeable's gives null (the `JNZ` at 0x005D5B75): the module, an
    /// area and the party, which `GetGameObjectById` (0x005D5840) does find, as much as any `CCObject` of another kind.
    #[test]
    fn get_placeable_by_id_0x005d5b40_gives_nothing_for_another_kind() {
        let mut w = World::default();
        for kind in [
            ObjectType::Module,
            ObjectType::Area,
            ObjectType::Party,
            ObjectType::Store,
            ObjectType::Creature,
            ObjectType::Item,
            ObjectType::Trigger,
            ObjectType::Waypoint,
            ObjectType::Sound,
            ObjectType::Projectile,
            ObjectType::AreaOfEffect,
            ObjectType::Map,
            ObjectType::MapPatch,
        ] {
            let id = w.add(kind, "x", "x", OBJECT_INVALID, Vec3::ZERO);
            assert!(w.get(id).is_some(), "{kind:?} is a game object");
            assert!(placeable_by_id(&w, id).is_none(), "{kind:?} is no placeable");
        }
    }

    /// `CClientExoApp::GetItemById` (0x005D5870) as its callers read it: the object `World::get` finds, kept only when its
    /// type byte is the item's (0x005D589F against 0x00B593FD); the slot +0x14 cast (0x005D58AC) answers the object.
    fn item_by_id(w: &World, id: u32) -> Option<&Object> {
        w.get(id).filter(|o| o.kind == ObjectType::Item)
    }

    /// An item as the template path makes it (`CreateFromTemplate`, items/inventory.rs): of type item, with its values.
    fn add_item(w: &mut World, tag: &str, owner: u32) -> u32 {
        let id = w.add(ObjectType::Item, tag, tag, OBJECT_INVALID, Vec3::ZERO);
        let mut data = crate::game::items::ItemData::of(&crate::game::items::ItemTemplate::default());
        data.owner = owner;
        w.get_mut(id).unwrap().item = Some(data);
        id
    }

    /// 0x005D5870: an id naming an item gives that item itself (both `JNZ`s, 0x005D5893 and 0x005D58A5, not taken). The
    /// type byte it compares, 7 (0x00B593FD), is `OBJECT_TYPE_ITEM`'s bit 1 << (7 - 1).
    #[test]
    fn get_item_by_id_0x005d5870_gives_the_item_the_id_names() {
        assert_eq!(ObjectType::Item.bit(), 1 << (7 - 1));
        let mut w = World::default();
        let i = add_item(&mut w, "gen_im_potion", OBJECT_INVALID);
        let found = item_by_id(&w, i).expect("an item the world holds");
        assert_eq!(
            (found.id, found.kind, found.tag.as_str()),
            (i, ObjectType::Item, "gen_im_potion")
        );
        assert!(found.item.is_some(), "the item carries its values");
    }

    /// 0x005D5870: an id the world does not hold gives null (`GetGameObject` fails, `JNZ` at 0x005D5893, EAX cleared at
    /// 0x005D58B2); OBJECT_INVALID and 0 too.
    #[test]
    fn get_item_by_id_0x005d5870_gives_nothing_for_an_id_not_held() {
        let mut w = World::default();
        let i = add_item(&mut w, "sword", OBJECT_INVALID);
        for id in [0x0012_3456, OBJECT_INVALID, 0, i + 1000] {
            assert!(item_by_id(&w, id).is_none(), "id {id:#x}");
            assert!(w.get(id).and_then(|o| o.item.as_ref()).is_none(), "id {id:#x}");
        }
    }

    /// 0x005D5870: any object whose type byte is not the item's gives null (the `JNZ` at 0x005D58A5): the module, an area
    /// and the party, which `GetGameObjectById` (0x005D5840) does find, as much as any `CCObject` of another kind.
    #[test]
    fn get_item_by_id_0x005d5870_gives_nothing_for_another_kind() {
        let mut w = World::default();
        for kind in [
            ObjectType::Module,
            ObjectType::Area,
            ObjectType::Party,
            ObjectType::Store,
            ObjectType::Creature,
            ObjectType::Placeable,
            ObjectType::Trigger,
            ObjectType::Waypoint,
            ObjectType::Sound,
            ObjectType::Projectile,
            ObjectType::AreaOfEffect,
            ObjectType::Map,
            ObjectType::MapPatch,
        ] {
            let id = w.add(kind, "x", "x", OBJECT_INVALID, Vec3::ZERO);
            assert!(w.get(id).is_some(), "{kind:?} is a game object");
            assert!(item_by_id(&w, id).is_none(), "{kind:?} is no item");
            assert!(
                w.get(id).and_then(|o| o.item.as_ref()).is_none(),
                "{kind:?} carries no item values"
            );
        }
    }

    /// A caller: UseAbility's given object 1 is fetched with `GetItemById` alone (0x0074413A): any item that exists,
    /// whoever holds it, is the one used; a creature's id gives none, with no fall back to the caster's backpack.
    #[test]
    fn get_item_by_id_0x005d5870_feeds_the_item_an_ability_is_used_from() {
        let mut w = World::default();
        let caster = w.add(ObjectType::Creature, "caster", "caster", OBJECT_INVALID, Vec3::ZERO);
        let other = w.add(ObjectType::Creature, "other", "other", OBJECT_INVALID, Vec3::ZERO);
        let held_elsewhere = add_item(&mut w, "gen_im_potion", other);
        assert_eq!(
            crate::game::combat::ability::item_for_use(&w, caster, 1, "gen_im_potion", held_elsewhere),
            Some(held_elsewhere)
        );
        assert_eq!(
            crate::game::combat::ability::item_for_use(&w, caster, 1, "gen_im_potion", other),
            None
        );
    }
}

/// The world's objects as a load and a save meet them: a placeable's saved roll, a creature's gore.
#[cfg(test)]
mod object_rule_tests {
    use crate::math::Vec3;
    use crate::test_support::world;
    use crate::world::ObjectType;

    /// `CCObject::SaveToStruct` (0x00697EE0): a model's orientation (`AnimBase::GetOrientation` 0x00A5CD00, called at 0x00697F57) where the
    /// holder answers one, else yaw and elevation of +0x130 with no roll (0x00697F5E..0x00697F81). A placeable with no model keeps no roll.
    #[test]
    fn a_placeable_without_a_model_is_saved_without_the_files_roll() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "bag", "bag", area, Vec3::ZERO);
        /// Fixture: a 30 degree roll about the model's forward axis (sin and cos of 15 degrees); the vector is the file's
        /// quaternion's Y axis.
        const ROLL_30_DEGREES: crate::math::Quat = crate::math::Quat::from_xyzw(0.0, 0.2588, 0.0, 0.9659);
        let roll = ROLL_30_DEGREES;
        w.get_mut(p).unwrap().load_rotation(roll);
        assert_eq!(
            w.get(p).unwrap().saved_rotation(),
            roll,
            "a model keeps the file's quaternion"
        );
        w.get_mut(p).unwrap().state.insert(crate::world::NO_MODEL, 1);
        let saved = w.get(p).unwrap().saved_rotation();
        /// Fixture: the largest Y component taken as no roll.
        const NO_ROLL: f32 = 1e-3;
        assert!(saved.y.abs() < NO_ROLL, "no model: no roll, {saved:?}");
    }

    /// `CCObject::SetFacingAngle` (0x00699EB0): the angle negated (0x00699EC0) and turned to radians by the double at
    /// 0x00AF14C0, then (sin r, cos r, 0) into +0x130: 0 is north, 90 west, 180 south, -90 east.
    #[test]
    fn set_facing_angle_0x00699eb0_writes_sin_and_cos_of_the_negated_angle() {
        let (mut w, area) = world();
        let wp = w.add(ObjectType::Waypoint, "wp", "wp", area, Vec3::ZERO);
        for (angle, expected) in [
            (0.0, Vec3::new(0.0, 1.0, 0.0)),
            (90.0, Vec3::new(-1.0, 0.0, 0.0)),
            (180.0, Vec3::new(0.0, -1.0, 0.0)),
            (-90.0, Vec3::new(1.0, 0.0, 0.0)),
        ] {
            w.get_mut(wp).unwrap().set_facing(angle);
            let v = w.get(wp).unwrap().orientation;
            assert!((v - expected).length() < 1e-5, "{angle}: {v:?}");
        }
    }

    /// `CCObject::SetFacingAngle` (0x00699EB0): z is 0 (`FLDZ` at 0x00699F00) and the vector unit, a tilted orientation
    /// before replaced whole.
    #[test]
    fn set_facing_angle_0x00699eb0_leaves_a_tilted_object_level_and_unit() {
        let (mut w, area) = world();
        let wp = w.add(ObjectType::Waypoint, "wp", "wp", area, Vec3::ZERO);
        w.get_mut(wp).unwrap().orientation = Vec3::new(0.0, 0.6, 0.8);
        w.get_mut(wp).unwrap().set_facing(30.0);
        let v = w.get(wp).unwrap().orientation;
        assert_eq!(v.z, 0.0);
        assert!((v.length() - 1.0).abs() < 1e-6, "{v:?}");
    }

    /// `CCObject::SetFacingAngle` (0x00699EB0) and `Vector3::ToAngle` (0x004EE570) are inverses: the angle set is the angle
    /// read back.
    #[test]
    fn set_facing_angle_0x00699eb0_reads_back_as_the_angle_set() {
        let (mut w, area) = world();
        let wp = w.add(ObjectType::Waypoint, "wp", "wp", area, Vec3::ZERO);
        for angle in [-170.0, -45.0, 0.0, 30.0, 135.0] {
            w.get_mut(wp).unwrap().set_facing(angle);
            let back = w.get(wp).unwrap().orientation.to_angle();
            assert!((back - angle).abs() < 1e-3, "{angle} read back as {back}");
        }
    }

    /// `CCObject::SetFacingAngle` (0x00699EB0): the radians are rounded to a float (0x00699ED5) before `FSINCOS`, and each
    /// result is rounded to a float: the vector is exactly the float sine and cosine of that float.
    #[test]
    fn set_facing_angle_0x00699eb0_rounds_the_radians_to_a_float_first() {
        let (mut w, area) = world();
        let wp = w.add(ObjectType::Waypoint, "wp", "wp", area, Vec3::ZERO);
        let angle = 37.0_f32;
        let r = (f64::from(-angle) * crate::math::angle::RADIANS_PER_DEGREE) as f32;
        let (s, c) = f64::from(r).sin_cos();
        w.get_mut(wp).unwrap().set_facing(angle);
        assert_eq!(w.get(wp).unwrap().orientation, Vec3::new(s as f32, c as f32, 0.0));
    }

    /// Fixture: a quaternion with a yaw, a pitch and a roll, not of unit length (|q|² = 0.95).
    const TILTED: crate::math::Quat = crate::math::Quat::from_xyzw(0.1, 0.2, 0.3, 0.9);

    fn close(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-6
    }

    /// `CCObject::LoadPlacementFromStruct` (0x00697B50): field 5's four floats are copied into +0x140 as they are read
    /// (0x00697BAD to 0x00697BC7), x, y, z and w, not normalized.
    #[test]
    fn load_placement_from_struct_0x00697b50_keeps_the_files_quaternion() {
        let (mut w, area) = world();
        let wp = crate::world::area::add_waypoint(&mut w, area, None, "wp", "wp", Vec3::ZERO, true, TILTED);
        assert_eq!(w.get(wp).unwrap().rotation, TILTED);
    }

    /// `CCObject::LoadPlacementFromStruct` (0x00697B50): +0x130 is the kept quaternion's Y axis (`Quaternion::GetYAxis`
    /// 0x004CBD30 into `SetOrientation` 0x00694CE0), (2(xy - wz), 1 - 2(x² + z²), 2(zy + xw)): left tilted and not of unit
    /// length, whatever the object faced before.
    #[test]
    fn load_placement_from_struct_0x00697b50_gives_the_orientation_the_raw_y_axis() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.get_mut(p).unwrap().orientation = Vec3::new(1.0, 0.0, 0.0);
        w.get_mut(p).unwrap().load_rotation(TILTED);
        let v = w.get(p).unwrap().orientation;
        // x: 2(0.02 - 0.27), y: 1 - 2(0.01 + 0.09), z: 2(0.06 + 0.09).
        assert!(close(v, Vec3::new(-0.5, 0.8, 0.3)), "{v:?}");
    }

    /// `CCObject::LoadPlacementFromStruct` (0x00697B50): field 4 is handed to `SetPosition` (0x00697B93): the object stands
    /// where the struct puts it.
    #[test]
    fn load_placement_from_struct_0x00697b50_places_the_object_at_the_files_position() {
        let (mut w, area) = world();
        let at = Vec3::new(1.0, 2.0, 3.0);
        let wp = crate::world::area::add_waypoint(&mut w, area, None, "wp", "wp", at, true, TILTED);
        assert_eq!(w.get(wp).unwrap().position, at);
    }

    /// `CCObject::LoadPlacementFromStruct` (0x00697B50): field 5 is read with +0x140 as its default (0x00697B98 to
    /// 0x00697BA8), so a struct without it keeps the rotation the object has, and +0x130 is still made its Y axis: an
    /// object never loaded keeps the constructor's identity (0x006997E3) and faces (0, 1, 0).
    #[test]
    fn load_placement_from_struct_0x00697b50_without_a_quaternion_keeps_the_rotation_it_has() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let o = w.get_mut(p).unwrap();
        assert_eq!(o.rotation, crate::math::Quat::IDENTITY);
        o.orientation = Vec3::new(1.0, 0.0, 0.0);
        let kept = o.rotation;
        o.load_rotation(kept);
        assert_eq!(o.rotation, crate::math::Quat::IDENTITY);
        assert_eq!(o.orientation, Vec3::new(0.0, 1.0, 0.0));
    }

    /// `CAppearance::SetGore` (0x00747C40) belongs to a creature's appearance. Anything but a creature has none and takes no gore,
    /// so its gore stays 0.
    #[test]
    fn appearance_set_gore_0x00747c40_a_non_creature_takes_none() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.get_mut(p).unwrap().set_gore(1.0);
        assert_eq!(w.get(p).unwrap().gore, 0.0, "a placeable has no appearance to take it");
    }

    /// A creature's gore after `CAppearance::SetGore` (0x00747C40) is given `gore`.
    fn gore_after(gore: f32) -> f32 {
        let (mut w, area) = world();
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.get_mut(c).unwrap().set_gore(gore);
        w.get(c).unwrap().gore
    }

    /// `CAppearance::SetGore` (0x00747C40): a gore within 0 and 1 is kept as given (0x00747C93), and -0.0 stays -0.0: it compares
    /// equal to 0.0 at 0x00747C61, so it is never replaced.
    #[test]
    fn appearance_set_gore_0x00747c40_keeps_a_gore_within_0_and_1() {
        assert_eq!([0.0, 0.25, 0.5, 0.999].map(gore_after), [0.0, 0.25, 0.5, 0.999]);
        let neg_zero = gore_after(-0.0);
        assert_eq!(neg_zero, 0.0);
        assert!(neg_zero.is_sign_negative());
    }

    /// `CAppearance::SetGore` (0x00747C40): a gore of 1 or more is stored as 1.0 (the `JP` at 0x00747C4D, the store at 0x00747C89).
    #[test]
    fn appearance_set_gore_0x00747c40_makes_1_and_above_1() {
        assert_eq!([1.0, 1.5, 2.0, f32::INFINITY].map(gore_after), [1.0; 4]);
    }

    /// `CAppearance::SetGore` (0x00747C40): a gore below 0 is stored as 0.0 (the FLDZ at 0x00747C72).
    #[test]
    fn appearance_set_gore_0x00747c40_makes_below_0_zero() {
        assert_eq!([-0.001, -1.0, f32::NEG_INFINITY].map(gore_after), [0.0; 3]);
    }

    /// `CAppearance::SetGore` (0x00747C40): a NaN is stored as 1.0. Its unordered compare with 1 takes the `JP` at 0x00747C4D
    /// and fails the `JNP` at 0x00747C85.
    #[test]
    fn appearance_set_gore_0x00747c40_makes_a_nan_1() {
        assert_eq!(gore_after(f32::NAN), 1.0);
    }
}

#[cfg(test)]
mod facing_tests {
    use super::*;

    /// `Vector3::ToAngle` (0x004EE570) makes degrees by the double at 0x00AF0E50 and `FromAngle` (0x004EAE30) radians by the
    /// one at 0x00AF14C0, neither pi's own to the last place: an object along +x faces just past -90, and one faced 90 has
    /// a y just above 0.
    #[test]
    fn a_facing_is_the_exes_to_angle_and_from_angle() {
        let mut w = World::default();
        let id = w.add(ObjectType::Creature, "c", "c", OBJECT_INVALID, Vec3::ZERO);
        let o = w.get_mut(id).unwrap();
        o.orientation = Vec3::X;
        assert_eq!(o.facing(), Vec3::X.to_angle());
        assert!(o.facing() < -90.0, "{}", o.facing());
        o.set_facing(90.0);
        assert_eq!(o.orientation, Vec3::from_angle(90.0));
        assert!(o.orientation.y > 0.0, "{}", o.orientation.y);
    }
}

#[cfg(test)]
mod saved_tests {
    use super::*;
    use crate::math::{Quat, Vec3};

    /// `ScriptVariableTable::WriteToSave` (0x00705A70) writes a variable only when its changed byte is set, and only the
    /// five types of `GetSaveLabelForType` (0x007024A0): a variable never set stays out, and a player or item-property
    /// variable is not written at all, however it was set.
    #[test]
    fn only_changed_variables_of_the_five_types_are_written() {
        use crate::scripting::value::Value;
        let mut l = Locals::default();
        l.ints.declare("DECLARED".into(), 5);
        l.floats.insert("F".into(), 1.5);
        l.strings.insert("S".into(), "x".into());
        l.objects.insert("O".into(), 7);
        l.resources.insert("R".into(), "res".into());
        l.players.insert("P".into(), Value::Int(1));
        l.item_properties.insert("IP".into(), Value::Int(2));
        l.set_int("SET", 3);
        let vars = l.write_to_save();
        let names: Vec<&str> = vars.iter().map(|v| v.0.as_str()).collect();
        assert_eq!(
            names,
            ["F", "O", "R", "S", "SET"],
            "DECLARED was never set; P and IP are not of the five types, so nothing writes them"
        );
        assert_eq!(vars[0].1, SavedVar::Float(1.5));
        assert_eq!(vars[4].1, SavedVar::Int(3));
    }

    /// The one variable `name` of these locals as the save writes it.
    fn written(l: &Locals, name: &str) -> Option<SavedVar> {
        l.write_to_save().into_iter().find(|v| v.0 == name).map(|v| v.1)
    }

    /// `WriteValueField` (0x00702BC0), type 1 (0x00702BDE-0x00702BF3): an int's 32 bits as a signed int, unchanged.
    #[test]
    fn write_value_field_0x00702bc0_an_int_is_written_as_its_signed_value() {
        let mut l = Locals::default();
        l.set_int("NEG", -7);
        l.set_int("MIN", i32::MIN);
        assert_eq!(written(&l, "NEG"), Some(SavedVar::Int(-7)));
        assert_eq!(written(&l, "MIN"), Some(SavedVar::Int(i32::MIN)));
    }

    /// `WriteValueField` (0x00702BC0), type 2 (0x00702BFB-0x00702C08): the float as it is held.
    #[test]
    fn write_value_field_0x00702bc0_a_float_is_written_as_its_value() {
        let mut l = Locals::default();
        l.floats.insert("F".into(), -0.25);
        assert_eq!(written(&l, "F"), Some(SavedVar::Float(-0.25)));
    }

    /// `WriteValueField` (0x00702BC0), type 3 (0x00702C2D-0x00702C3A): a string's text.
    #[test]
    fn write_value_field_0x00702bc0_a_string_is_written_as_its_text() {
        let mut l = Locals::default();
        l.strings.insert("S".into(), "some text".into());
        assert_eq!(written(&l, "S"), Some(SavedVar::Text("some text".into())));
    }

    /// `WriteValueField` (0x00702BC0), type 0xC: the jump table's slot of type 3, the string write, so a resource's name;
    /// it keeps its resource kind, not becoming a string variable.
    #[test]
    fn write_value_field_0x00702bc0_a_resource_is_written_as_its_name_of_kind_resource() {
        let mut l = Locals::default();
        l.resources.insert("R".into(), "some_res".into());
        assert_eq!(written(&l, "R"), Some(SavedVar::Resource("some_res".into())));
    }

    /// `WriteValueField` (0x00702BC0), type 4 (0x00702C10-0x00702C25): the object id as an unsigned 32-bit value, a high
    /// one (the invalid object) included.
    #[test]
    fn write_value_field_0x00702bc0_an_object_is_written_as_its_unsigned_id() {
        let mut l = Locals::default();
        l.objects.insert("O".into(), 42);
        l.objects.insert("NONE".into(), OBJECT_INVALID);
        assert_eq!(written(&l, "O"), Some(SavedVar::Object(42)));
        assert_eq!(written(&l, "NONE"), Some(SavedVar::Object(OBJECT_INVALID)));
    }

    /// `WriteValueField` (0x00702BC0): any type off the switch's five (0x00702BCE, the jump table's default 0x00702C3F)
    /// writes no value: a location, event, effect, command, player or item-property local is not written.
    #[test]
    fn write_value_field_0x00702bc0_other_types_write_nothing() {
        use crate::scripting::value::Value;
        let mut l = Locals::default();
        l.locations.insert("L".into(), Location::default());
        l.events.insert("E".into(), EventData::new(1));
        l.effects.insert("FX".into(), EffectData::default());
        l.commands.insert("C".into(), CommandData::default());
        l.players.insert("P".into(), Value::Int(1));
        l.item_properties.insert("IP".into(), Value::Int(2));
        assert!(l.write_to_save().is_empty());
    }

    /// In the exe the engine's own writes go through the same table setters as a script's, so an engine-set value (here the
    /// ambient pattern `restore_ambient` files) has its changed byte set and is saved.
    #[test]
    fn an_engine_written_variable_is_saved() {
        let mut world = World::default();
        let c = world.add(ObjectType::Creature, "c", "c", 0, Vec3::ZERO);
        assert!(crate::conversation::restore_ambient(&mut world, c, 4));
        let names: Vec<String> = world
            .get(c)
            .unwrap()
            .locals
            .write_to_save()
            .into_iter()
            .map(|v| v.0)
            .collect();
        assert_eq!(names, ["AMBIENT_ANIM_PATTERN", "AMBIENT_SYSTEM_STATE"]);
    }

    /// A variable a load stored has its changed byte set (0x00705E90, 0x007053D0), so the next save writes it again.
    #[test]
    fn a_loaded_variable_is_written_again() {
        let mut l = Locals::default();
        l.ints.declare("TEMPLATE".into(), 1);
        l.read_from_save("LOADED", SavedVar::Int(2));
        let names: Vec<String> = l.write_to_save().into_iter().map(|v| v.0).collect();
        assert_eq!(names, ["LOADED"]);
    }

    /// `CAppearance::SetGender` (0x00747B50): 1, 2 and 3 are kept as given (`SUB DL, 1`, `CMP DL, 2` / `JA`, 0x00747B56 to
    /// 0x00747B5E).
    #[test]
    fn set_gender_0x00747b50_keeps_1_to_3() {
        assert_eq!([1, 2, 3].map(set_gender), [1, 2, 3]);
    }

    /// `CAppearance::SetGender` (0x00747B50): any other byte becomes 1 (0x00747B64). 0 wraps to 255 under the subtract and fails
    /// the range test, and so do 4 to 255.
    #[test]
    fn set_gender_0x00747b50_makes_any_other_byte_1() {
        assert_eq!([0, 4, 5, 128, 254, 255].map(set_gender), [1; 6]);
    }

    /// `CAppearance::SetGender` (0x00747B50) reads the argument's low byte alone (`MOV AL, byte ptr [ESP + 0x4]`, 0x00747B50).
    /// 0x102 is kept as 2, 0x104 becomes 1, and -1 (low byte 255) becomes 1.
    #[test]
    fn set_gender_0x00747b50_reads_the_low_byte_alone() {
        assert_eq!(set_gender(0x102), 2);
        assert_eq!(set_gender(0x301), 1);
        assert_eq!(set_gender(0x104), 1);
        assert_eq!(set_gender(-1), 1);
        assert_eq!(set_gender(-253), 3);
    }

    /// The loader's orientation is the saved quaternion's Y axis (0x00698F7C) and a creature faces along its `ToAngle`:
    /// a turn about z gives its angle, and a quaternion tilted about x keeps the bearing of its turned +Y.
    #[test]
    fn a_loaded_creature_faces_along_the_quaternions_y_axis() {
        let turned = Quat::from_yaw_pitch_roll(40.0, 0.0, 0.0);
        assert!((Object::loaded_facing(turned) - 40.0).abs() < 1e-3);
        let tilted = Quat::from_yaw_pitch_roll(40.0, 30.0, 0.0);
        assert!((Object::loaded_facing(tilted) - 40.0).abs() < 1e-3);
        assert_eq!(Object::loaded_facing(tilted), tilted.y_axis().to_angle());
    }

    /// `GameModeDialog::IsParticipant` (0x0068CC30) with a conversation open: `Conversation::HasParticipant` (0x007F0930), a
    /// creature on its participant list named, one not on it not.
    #[test]
    fn is_participant_0x0068cc30_names_the_conversations_participants() {
        let mut w = World::default();
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "", w.module(), Vec3::ZERO);
        w.switch_mode(GameMode::Dialog, true);
        w.frozen.insert(a);
        assert!(w.is_participant(a));
        assert!(!w.is_participant(b));
        assert!(w.object_in_dialog_or_cutscene(a));
    }

    /// `HasParticipant` (0x007F0930) answers false while the conversation is being deleted (+0x94): a listed creature is not
    /// named then.
    #[test]
    fn is_participant_0x0068cc30_names_none_while_the_conversation_is_deleted() {
        let mut w = World::default();
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        w.frozen.insert(a);
        w.conversation_ending = true;
        assert!(!w.is_participant(a));
        w.conversation_ending = false;
        assert!(w.is_participant(a));
    }

    /// 0x0068CC32: the mode's +0x308, set over all of `Leave` (0x006910D0, 0x006910FE to 0x006913BA): nothing is named while
    /// the dialogue mode is being left, and the answer is back once it is.
    #[test]
    fn is_participant_0x0068cc30_names_none_while_the_mode_is_left() {
        let mut w = World::default();
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        w.switch_mode(GameMode::Explore, true);
        w.switch_mode(GameMode::Dialog, true);
        w.frozen.insert(a);
        w.scene_bound.insert(a);
        assert!(w.is_participant(a));
        let mut during = None;
        w.leave_dialogue_with(|w| during = Some((w.is_participant(a), w.object_in_dialog_or_cutscene(a))));
        assert_eq!(during, Some((false, false)));
        assert!(w.is_participant(a));
    }

    /// 0x0068CC4A..0x0068CC56: with no conversation open, an object the dialogue's cutscene player has bound is named
    /// (`CutscenePlayer::IsObjectBound` 0x007D05B0), one it has not is not.
    #[test]
    fn is_participant_0x0068cc30_names_the_dialogues_cut_actors_with_no_conversation() {
        let mut w = World::default();
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "", w.module(), Vec3::ZERO);
        w.switch_mode(GameMode::Dialog, true);
        w.scene_bound.insert(a);
        assert!(w.is_participant(a));
        assert!(!w.is_participant(b));
        assert!(w.object_in_dialog_or_cutscene(a));
    }

    /// `GameModeCutscene::HasActor` (0x00691EE0) asks the cutscene's player (`CutscenePlayer::IsObjectBound` 0x007D05B0):
    /// in a cutscene an object it has bound is in it, one it has not is not, and with nothing bound none is.
    #[test]
    fn object_in_dialog_or_cutscene_0x007d05b0_names_the_cutscenes_bound_objects() {
        let mut w = World::default();
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "", w.module(), Vec3::ZERO);
        w.switch_mode(GameMode::Cutscene, true);
        assert!(!w.object_in_dialog_or_cutscene(a));
        w.scene_bound.insert(a);
        assert!(w.object_in_dialog_or_cutscene(a));
        assert!(!w.object_in_dialog_or_cutscene(b));
    }

    /// `IsObjectInDialogOrCutscene` (0x005D5600) in dialogue mode (mode 4, 0x005D561D) is `GameModeDialog::IsParticipant`'s
    /// answer (tail jump at 0x005D5629): a participant is named, another object not, and nothing while the conversation is
    /// being deleted, as `IsParticipant` (0x0068CC30) answers.
    #[test]
    fn object_in_dialog_or_cutscene_0x005d5600_in_dialogue_is_is_participant() {
        let mut w = World::default();
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "", w.module(), Vec3::ZERO);
        w.switch_mode(GameMode::Dialog, true);
        w.frozen.insert(a);
        assert!(w.object_in_dialog_or_cutscene(a));
        assert!(!w.object_in_dialog_or_cutscene(b));
        w.conversation_ending = true;
        assert_eq!(w.object_in_dialog_or_cutscene(a), w.is_participant(a));
        assert!(!w.object_in_dialog_or_cutscene(a));
    }

    /// `IsObjectInDialogOrCutscene` (0x005D5600) in cutscene mode (mode 5, 0x005D561F) asks only the cutscene's bound
    /// objects (`HasActor`, tail jump at 0x005D5624): a dialogue participant list's object that is not bound is not named.
    #[test]
    fn object_in_dialog_or_cutscene_0x005d5600_in_a_cutscene_asks_only_the_bound_objects() {
        let mut w = World::default();
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "", w.module(), Vec3::ZERO);
        w.interface.game_mode = GameMode::Cutscene;
        w.frozen.insert(a);
        w.scene_bound.insert(b);
        assert!(!w.object_in_dialog_or_cutscene(a));
        assert!(w.object_in_dialog_or_cutscene(b));
    }

    /// `IsObjectInDialogOrCutscene` (0x005D5600) in any mode but dialogue and cutscene answers false (`JNZ` at 0x005D5622 to
    /// `XOR AL,AL`), even for an object on a participant list or bound to a cutscene player.
    #[test]
    fn object_in_dialog_or_cutscene_0x005d5600_is_false_in_any_other_mode() {
        let mut w = World::default();
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        w.frozen.insert(a);
        w.scene_bound.insert(a);
        for mode in [
            GameMode::Explore,
            GameMode::Combat,
            GameMode::Dead,
            GameMode::Gui,
            GameMode::FlyCam,
            GameMode::Fixed,
            GameMode::Pregame,
            GameMode::Loading,
            GameMode::Movie,
        ] {
            w.interface.game_mode = mode;
            assert!(!w.object_in_dialog_or_cutscene(a), "{mode:?}");
        }
        w.interface.game_mode = GameMode::Dialog;
        assert!(w.object_in_dialog_or_cutscene(a));
    }

    /// 0x0068CC45: with a conversation open the answer is its list's alone (`HasParticipant` 0x007F0930 over
    /// `FindParticipant` 0x007EF400), so a participant is named from its `AddParticipant` (0x007F19E0) and no longer once its
    /// record is erased (`RemoveMarked` 0x007F12E0), in the same frame.
    #[test]
    fn is_participant_0x0068cc30_follows_the_list_as_a_record_is_erased() {
        use crate::conversation::participants::{Participants, admit, erase};
        let mut w = World::default();
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "", w.module(), Vec3::ZERO);
        w.switch_mode(GameMode::Dialog, true);
        let mut list = Participants::default();
        admit(&mut w, &mut list, a);
        admit(&mut w, &mut list, b);
        assert!(w.is_participant(a) && w.is_participant(b));
        erase(&mut w, &[a]);
        assert!(!w.is_participant(a) && !w.object_in_dialog_or_cutscene(a));
        assert!(w.is_participant(b));
    }

    /// `HasParticipant` (0x007F0930) asks `FindParticipant` (0x007EF400) alone, never the record's bound or marked state: a
    /// participant is named once bound, and still once released (`ReleaseParticipant` 0x007F0790 leaves it listed, unbound
    /// and marked), until its record is erased.
    #[test]
    fn has_participant_0x007f0930_names_a_listed_record_bound_or_released() {
        use crate::conversation::participants::{Participants, admit, erase, let_go};
        let mut w = World::default();
        let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
        w.switch_mode(GameMode::Dialog, true);
        let mut list = Participants::default();
        admit(&mut w, &mut list, a);
        assert!(w.is_participant(a));
        assert!(list.bind_participant(a));
        assert!(w.is_participant(a));
        let released = list.release(a).expect("a bound record is released");
        let_go(&mut w, &released);
        assert_eq!(list.ids(), [a]);
        assert!(w.is_participant(a));
        let (_, erased) = list.remove_marked();
        erase(&mut w, &erased);
        assert!(!w.is_participant(a));
    }

    /// `CCModule::SetNamedSlot` (0x00602650): the entry holds the tag and the object's id (0x006026CC), so the object is
    /// found by its tag once its tag is set.
    #[test]
    fn set_named_slot_0x00602650_lists_the_object_under_its_tag() {
        let mut w = World::default();
        let a = w.add(ObjectType::Placeable, "first", "p", w.module(), Vec3::ZERO);
        w.retag(a, "chest");
        assert_eq!(w.by_tag("chest", 0), Some(a));
        assert_eq!(w.tagged("chest"), vec![a]);
    }

    /// The entry goes in at its tag's lower bound (`FindTagIndex` 0x005FF370, inserted at 0x00602724): before every entry
    /// of the same tag, so the newest is found first and the older after it.
    #[test]
    fn set_named_slot_0x00602650_puts_the_newest_first_among_equal_tags() {
        let mut w = World::default();
        let a = w.add(ObjectType::Creature, "guard", "a", w.module(), Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "guard", "b", w.module(), Vec3::ZERO);
        assert_eq!(w.tagged("guard"), vec![b, a]);
        w.retag(a, "guard");
        assert_eq!(w.by_tag("guard", 0), Some(a));
        assert_eq!(w.by_tag("guard", 1), Some(b));
        assert_eq!(w.by_tag("guard", 2), None);
    }

    /// `ECString::Left` with 0x40 (0x00602689..0x00602699): only the tag's first 64 units are kept, so two tags agreeing
    /// in them are one key, the newer first, and a longer tag is found by its first 64 units.
    #[test]
    fn set_named_slot_0x00602650_keeps_the_first_64_units_of_the_tag() {
        let mut w = World::default();
        let base = "t".repeat(TAG_INDEX_UNITS);
        let a = w.add(ObjectType::Placeable, &format!("{base}x"), "a", w.module(), Vec3::ZERO);
        let b = w.add(ObjectType::Placeable, &format!("{base}yz"), "b", w.module(), Vec3::ZERO);
        assert_eq!(w.tagged(&base), vec![b, a]);
        assert_eq!(w.by_tag(&format!("{base}x"), 0), Some(b));
        assert_eq!(w.by_tag(&"t".repeat(TAG_INDEX_UNITS - 1), 0), None);
    }

    /// `FindTagIndex` (0x005FF370) compares the raw units: a tag that differs only by case is another key.
    #[test]
    fn set_named_slot_0x00602650_files_the_tag_with_its_case() {
        let mut w = World::default();
        let a = w.add(ObjectType::Placeable, "p", "a", w.module(), Vec3::ZERO);
        w.retag(a, "Chest");
        assert_eq!(w.by_tag("Chest", 0), Some(a));
        assert_eq!(w.by_tag("chest", 0), None);
        assert_eq!(w.by_tag("CHEST", 0), None);
    }

    /// A tag no entry has (the lower bound at the count, pushed at the end, 0x0060271C..0x00602730) is still listed, and
    /// the entries already there keep their place.
    #[test]
    fn set_named_slot_0x00602650_lists_a_tag_no_entry_has() {
        let mut w = World::default();
        let a = w.add(ObjectType::Placeable, "aaa", "a", w.module(), Vec3::ZERO);
        let b = w.add(ObjectType::Placeable, "p", "b", w.module(), Vec3::ZERO);
        w.retag(b, "zzz");
        assert_eq!(w.by_tag("zzz", 0), Some(b));
        assert_eq!(w.by_tag("aaa", 0), Some(a));
    }
}

/// `GameModeExplore::Enter` (0x0070E820), which `GameModeCombat::Enter` (0x0076E5B0) runs too, as the mode switch makes it.
#[cfg(test)]
mod explore_enter_tests {
    use super::*;

    /// Fixture: a training session's number (the tutorial control's +0x88).
    const SESSION: i32 = 3;

    /// 0x0070EA35, 0x0070EA46: entering explore with a training under way pauses the game (`SetPaused(1, 0)`).
    #[test]
    fn game_mode_explore_enter_0x0070e820_pauses_the_game_for_a_training_under_way() {
        let mut w = World::default();
        w.switch_mode(GameMode::Combat, false);
        assert!(!w.paused());
        w.interface.training_mode = SESSION;
        w.switch_mode(GameMode::Explore, false);
        assert!(w.paused());
    }

    /// The combat mode's enter runs the explore mode's (0x0076E5B0): its training pause too.
    #[test]
    fn game_mode_explore_enter_0x0070e820_pauses_the_combat_entry_for_a_training_too() {
        let mut w = World::default();
        w.interface.training_mode = SESSION;
        w.switch_mode(GameMode::Combat, false);
        assert!(w.paused());
    }

    /// With the tutorial control's +0x88 at 0 the JZ at 0x0070EA3B skips the pause: a running game stays running.
    #[test]
    fn game_mode_explore_enter_0x0070e820_leaves_the_game_running_without_a_training() {
        let mut w = World::default();
        w.switch_mode(GameMode::Combat, false);
        w.switch_mode(GameMode::Explore, false);
        assert!(!w.paused());
    }

    /// The enter's pause is `SetPaused` with byPlayer 0: while the session lasts the host's unpause is refused (0x005D6780),
    /// so the game stays paused.
    #[test]
    fn game_mode_explore_enter_0x0070e820_training_pause_refuses_the_hosts_unpause() {
        let mut w = World::default();
        w.switch_mode(GameMode::Combat, false);
        w.interface.training_mode = SESSION;
        w.switch_mode(GameMode::Explore, false);
        assert!(!w.set_paused(false));
        assert!(w.paused());
    }

    /// `TutorialControl::SetEnabled(1)` (0x0070E89C) on every entry into explore or combat, whatever turned it off.
    #[test]
    fn game_mode_explore_enter_0x0070e820_turns_the_tutorials_on() {
        let mut w = World::default();
        w.interface.tutorials.enabled = false;
        w.switch_mode(GameMode::Combat, false);
        assert!(w.interface.tutorials.enabled);
        w.interface.tutorials.enabled = false;
        w.switch_mode(GameMode::Explore, false);
        assert!(w.interface.tutorials.enabled);
    }

    /// `AutoLevelUpParty` (0x0070D760) runs where +0x5C is not 1 (0x0070E95E): the explore mode's enter, not the combat mode's.
    #[test]
    fn game_mode_explore_enter_0x0070e820_auto_levels_the_party_in_explore_only() {
        let mut w = World::default();
        let hero = w.hero();
        w.interface.can_level_up.insert(hero);
        w.interface.auto_level_up.insert(hero, 1);
        w.switch_mode(GameMode::Combat, false);
        assert!(w.interface.auto_level_requests.is_empty());
        w.switch_mode(GameMode::Explore, false);
        assert_eq!(w.interface.auto_level_requests, vec![hero]);
    }

    /// `GameMode::Enter` (0x00694AE0, called first at 0x0070E849) asks for the band pass.
    #[test]
    fn game_mode_explore_enter_0x0070e820_runs_game_mode_enter_which_asks_the_band_pass() {
        let mut w = World {
            band_pass_due: false,
            ..Default::default()
        };
        w.switch_mode(GameMode::Combat, false);
        assert!(w.band_pass_due);
    }
}

#[cfg(test)]
mod finish_movie_tests {
    use super::*;
    use crate::gui::sound::SoundRequest;

    fn stop_on_movie() -> SoundRequest {
        SoundRequest::Stop {
            event: crate::audio::ON_MOVIE.into(),
        }
    }

    /// A world in the movie mode, as `ForScript_PlayMovie` (0x006DC680) leaves it once the controller has taken it, its sounds
    /// heard.
    fn in_movie() -> World {
        let mut w = World::default();
        w.interface.play_movie();
        w.tick(1.0);
        assert_eq!(w.interface.game_mode, GameMode::Movie, "fixture: the movie mode");
        w.interface.sounds.clear();
        w
    }

    /// `GameModeMovie::Finish` (0x006DC040), queue empty: `ForScript_StopSound("audio_categories/ducking/OnMovie")` (CALL at
    /// 0x006DC0DC), the full path, at each call: `Update` (0x006DC200) calls it each frame the queue is empty.
    #[test]
    fn finish_movie_0x006dc040_stops_the_on_movie_ducking_at_each_call() {
        let mut w = in_movie();
        w.finish_movie();
        assert_eq!(w.interface.sounds, [stop_on_movie()]);
        w.finish_movie();
        assert_eq!(w.interface.sounds, [stop_on_movie(), stop_on_movie()]);
    }

    /// `GameModeMovie::Finish` (0x006DC040), queue empty: +0x84 cleared (0x006DC0F9), so `IsFinished` (0x006DC3A0) answers
    /// true and the controller's update (0x00641F9A) takes the request waiting; before it the mode takes none.
    #[test]
    fn finish_movie_0x006dc040_clears_the_not_finished_byte_and_the_update_takes_the_request() {
        let mut w = in_movie();
        w.switch_mode(GameMode::Gui, false);
        w.tick(w.now);
        assert_eq!(w.interface.game_mode, GameMode::Movie, "+0x84 set: the request waits");
        w.finish_movie();
        assert!(!w.interface.movie.active);
        w.tick(w.now);
        assert_eq!(w.interface.game_mode, GameMode::Gui);
    }

    /// `GameModeMovie::Finish` (0x006DC040), queue empty, +0x98 set: the flag cleared (0x006DC102) and `ReturnToStartMenu(0)`
    /// (0x006DC111): unpaused, GM_PREGAME filed unforced with the scene -1; a second Finish asks nothing more.
    #[test]
    fn finish_movie_0x006dc040_returns_to_the_start_menu_once_for_the_start_up_list() {
        let mut w = in_movie();
        w.interface.movie.return_to_start_menu = true;
        w.set_paused(true);
        w.interface.pregame_scene = 7;
        w.finish_movie();
        assert!(!w.interface.movie.return_to_start_menu);
        assert!(!w.paused());
        assert_eq!(w.interface.pregame_scene, -1);
        assert_eq!(
            w.interface.game_mode,
            GameMode::Movie,
            "filed, not switched (0x005DD51F)"
        );
        assert_eq!(w.interface.mode_requests.len(), 1);
        assert_eq!(w.interface.mode_requests[0].mode, GameMode::Pregame);
        assert!(!w.interface.mode_requests[0].force);
        w.finish_movie();
        assert_eq!(w.interface.mode_requests.len(), 1, "+0x98 cleared: asked once");
        w.tick(w.now);
        assert_eq!(w.interface.game_mode, GameMode::Pregame);
    }

    /// `GameModeMovie::Finish` (0x006DC040), queue empty, +0x98 clear (the JZ at 0x006DC100): no start menu, but the ducking
    /// stopped and +0x84 cleared all the same.
    #[test]
    fn finish_movie_0x006dc040_without_the_start_up_flag_asks_no_start_menu() {
        let mut w = in_movie();
        w.set_paused(true);
        w.finish_movie();
        assert!(w.interface.mode_requests.is_empty());
        assert!(w.paused(), "ReturnToStartMenu's unpause not run");
        assert_eq!(w.interface.sounds, [stop_on_movie()]);
        assert!(!w.interface.movie.active);
    }
}
