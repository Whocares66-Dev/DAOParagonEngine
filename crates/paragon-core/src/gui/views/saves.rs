//! Save and hero records, selection, and metadata lookups.

use super::RACES_TABLE;

/// One save of the list the save and load screens show (`SaveLoad.SaveFileList.<n>.*`), a `SaveFileInfo` of the
/// indexed-pointer list attribute (members named by their decimal index, `GetMemberName` 0x006CD870).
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

/// One character of the hero list (`SaveLoad.HeroList.<n>.*`). The fields are the attributes `HeroInfo::HeroInfo`
/// 0x006CCF30 registers by name (Level, Name, Class, ClassID, Race, Gender, Background, LastPlayed, TimePlayed,
/// LastLocation, Screenshot), read from the newest save's `.das.met` (`ReadMetaName` 0x006CC090, the name at 0x41A7);
/// the list is an indexed-pointer attribute whose members are named by their decimal index
/// (`IndexedPointerMemberLookup::GetMemberName` 0x006CDA80), which the tree's path segments are.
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
    /// Load key (`<folder>/<slot>` or `own:<folder>/<slot>`) of the newest save that populated this hero's metadata,
    /// allowing hero-list highlight previews to load that save directly without rescanning all of the hero's slots.
    pub newest_load: String,
}

/// The entry of the save or character list the console's movie highlighted ([`SaveView::highlight`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Highlighted {
    /// `SaveLoad.SaveFileWithLoadedMetaData`: its place in the list.
    pub index: usize,
    /// The file of its picture, or none, which the movie loads as `img://imgmem/savegame_screenshot.dds`.
    pub picture: String,
    /// How often one was highlighted: the same entry again is news to the movie, which waits for it.
    pub times: crate::gui::tree::attribute::Notices,
}

/// What `SaveLoadProxy` holds for the screens.
#[derive(Clone, Debug, Default)]
pub struct SaveView {
    /// `SaveLoad.Mode`: 1 save, 2 load, 0 none.
    pub mode: i32,
    pub hero: String,
    pub heroes: Vec<HeroEntry>,
    pub files: Vec<SaveEntry>,
    /// `SaveLoad.OpenSlot`: the next free slot, 0 where there is none. `SaveLoadProxy` +0x6C (the attribute the
    /// constructor 0x006D2230 registers by that name, 0x006D2437), -1 once the saves are cleared
    /// ([`SaveView::clear_saves`]).
    pub open_slot: i32,
    /// `SaveLoad.ImportItemIssues` (`SaveLoadProxy` +0x170, a bool attribute with observer notice registered by that
    /// name in `SaveLoadProxy::SaveLoadProxy` 0x006D2230, false at first, 0x006D23C9): an item of a hero imported in
    /// character creation could not be made from its template (`ItemLocation::LoadItemList` 0x007626C0, the call at
    /// 0x00762880).
    pub import_item_issues: bool,
    /// `SaveLoad.CanImportCharacter`: console `gp_chargen.gfx` (`HeroImportScene`) gates both the hero/save summary
    /// fields (`HeroDescription_mc`) and confirming an import (**A**) on this boolean attribute.
    pub can_import_character: bool,
    /// The save or character the console's movie highlighted last, once it did.
    pub highlighted: Option<Highlighted>,
    /// `SaveLoad.CurrentHero` (+0xBC) where `ChooseHero` (0x006CBF10) gave it the party's hero's own name (`Set`
    /// through slot 0x54 at 0x006CC016); none where it holds a listed hero's Name, which [`SaveView::current_hero`]
    /// finds by the folder chosen.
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
    /// `SaveLoad.SaveHighlighted <n>` and `SaveLoad.HeroHighlighted <n>` (`heroes`): the console read the entry's
    /// details and its picture from the disc then, and said when it had them. The list here has them already.
    pub fn highlight(&mut self, n: usize, heroes: bool) {
        let picture = if heroes {
            self.heroes.get(n).map(|h| &h.screenshot)
        } else {
            self.files.get(n).map(|f| &f.screenshot)
        };
        self.highlighted = Some(Highlighted {
            index: n,
            picture: picture.cloned().unwrap_or_default(),
            times: self
                .highlighted
                .as_ref()
                .map_or_else(Default::default, |h| h.times)
                .next(),
        });
    }

    /// The open slot of a cleared list (`PUSH -0x1` at 0x006CF4EC).
    pub const CLEARED_SLOT: i32 = -1;

    /// `GUI::GUISaveLoad::Close` 0x0072DFB0, the save and load screen's close after the scene's own (`GUIScene::Close`
    /// 0x00A55910, the scene hooks' work): `SaveLoadProxy::SetMode(0)` (0x006D1A50, the call at 0x0072DFC2), which
    /// stores the mode (0x006D1A65) and, the mode being 0, clears the saves (0x006D1AA4 not taken,
    /// [`SaveView::clear_saves`]). The hero chosen and the hero list are not touched. The mode attribute's notice to
    /// its observers (slot +0x24, 0x006D1A6E) is the movie's reading of `SaveLoad.Mode`.
    pub fn gui_save_load_close(&mut self) {
        // Mode 0 neither chooses a hero nor lists the saves, so neither is given.
        self.set_mode(crate::gui::panels::saves::MODE_NONE, None, |_| {});
    }

    /// `SaveLoadProxy::SetMode` 0x006D1A50: `mode` is stored (0x006D1A65), then by the mode read back
    /// ([`crate::gui::panels::saves::mode_effect`]): the load and save modes (0x006D1A7A, 0x006D1A86) choose the hero
    /// (`ChooseHero` 0x006CBF10, the call at 0x006D1A8A, [`SaveView::choose_hero`] with `party_hero`) and then list the
    /// saves again (`RefreshSaves` 0x006D1160, the call at 0x006D1A91, `refresh_saves`), the two calls
    /// [`SaveView::choose_hero_and_refresh_saves`] makes; mode 0 clears the saves ([`SaveView::clear_saves`],
    /// 0x006D1AA8); another mode does nothing more. `party_hero` and `refresh_saves` are used by the load and save
    /// modes alone.
    ///
    /// Not carried: the mode attribute's notice to its observers (slot +0x24 at 0x006D1A6E) is the movie's reading of
    /// `SaveLoad.Mode`, which the tree reads from `mode` itself; the three reads of the attribute (0x006D1A72,
    /// 0x006D1A7E, 0x006D1A9D) all return the value just stored and are one match here.
    pub fn set_mode(&mut self, mode: i32, party_hero: Option<PartyHero>, refresh_saves: impl FnOnce(&mut Self)) {
        use crate::gui::panels::saves::{ModeEffect, mode_effect};
        self.mode = mode;
        match mode_effect(self.mode) {
            ModeEffect::Refresh => self.choose_hero_and_refresh_saves(party_hero, refresh_saves),
            ModeEffect::Clear => self.clear_saves(),
            ModeEffect::Nothing => {}
        }
    }

    /// `SaveLoadProxy::HandleMessage_SetSaveLoadModeMessage` 0x006D1C40: the message's mode (its dword at +4,
    /// 0x006D1C44) handed to [`SaveView::set_mode`] (`SetMode` 0x006D1A50, the call at 0x006D1C48), `party_hero` and
    /// `refresh_saves` passed on as SetMode takes them; the message is handled whatever the mode (`MOV AL, 0x1` at
    /// 0x006D1C4D).
    pub fn handle_message_set_save_load_mode_message(
        &mut self,
        mode: i32,
        party_hero: Option<PartyHero>,
        refresh_saves: impl FnOnce(&mut Self),
    ) -> bool {
        self.set_mode(mode, party_hero, refresh_saves);
        true
    }

    /// `SaveLoadProxy::ClearSaves` 0x006CF4E0: the open slot (+0x6C) is set to [`SaveView::CLEARED_SLOT`] (0x006CF4EC)
    /// and the save list (+0x134) is emptied (`DestroyAll` 0x006CF534), whose notice (slot +0x24, 0x006CF541) is the
    /// movie's reading of `SaveLoad.SaveFileList`. The three slot attributes beside it (+0x7C, +0x8C, +0x9C, set at
    /// 0x006CF4F9, 0x006CF50C and 0x006CF51F) have no name the movie reads and are not kept here.
    pub fn clear_saves(&mut self) {
        self.open_slot = Self::CLEARED_SLOT;
        self.files.clear();
    }

    /// The open slot `RefreshSaves` (0x006D1160) sets once a hero is chosen, before the listing (`PUSH 0x1` at
    /// 0x006D11B4): what OpenSlot keeps where the hero's folder is empty and nothing is gathered.
    pub const REFRESHED_SLOT: i32 = 1;

    /// `SaveLoadProxy::RefreshSaves` (0x006D1160): the saves of the hero chosen listed again.
    /// - The saves are cleared first ([`SaveView::clear_saves`], 0x006D1191); with no current hero (CurrentHero +0xBC
    ///   empty, [`SaveView::current_hero`], 0x006D11A5) nothing more: the list empty, OpenSlot -1.
    /// - OpenSlot is set to [`SaveView::REFRESHED_SLOT`] (0x006D11B6).
    /// - Where the hero's folder (CurrentHeroDir +0xE4, [`SaveView::hero`]) is not empty (0x006D1200), `gather` lists
    ///   its saves (`GatherSaves` 0x006D0A50), and OpenSlot takes the free manual slot of those listed, the kind 0 ones
    ///   ([`crate::gui::panels::saves::free_manual_slot`], kind 0's gather at 0x006D1217, set at 0x006D122A), in every
    ///   mode: `gather`'s flag is false in the save mode, which lists the manual saves alone (kind 0, 0x006D123A), true
    ///   in another, which lists the autosaves, quicksave and post-campaign save too (kinds 1 to 3, 0x006D124D,
    ///   0x006D126F, 0x006D1290). A profile's saves, which Paragon lists under kinds of 10 more and never writes, take
    ///   no slot here.
    /// - In the save mode (0x006D12B1), `new_save` (the "New Save" entry, slot -1, made at 0x006D1302, given the
    ///   folder) goes first in the list (`InsertAt` 0x006CE860 at index 0), with or without a folder.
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

    /// `SaveLoadProxy::SetFlag_0x170` (0x006CBA90): ImportItemIssues (+0x170) takes `value` (0x006CBAA2), then the
    /// attribute tells its observers (vtable slot +0x24, 0x006CBAAB), whose notice is the movie's reading of
    /// `SaveLoad.ImportItemIssues`.
    pub fn set_flag_0x170(&mut self, value: bool) {
        self.import_item_issues = value;
    }

    /// `SaveLoadProxy::ResetForPregame` (0x006D0720), the start menu's hero choice once the list is made again:
    /// CurrentHero (+0xBC) and CurrentHeroDir (+0xE4) are both emptied first (`Attribute<ECString>::Set` through slot
    /// 0x54, 0x006D077C and 0x006D07BA), then the list's first hero becomes the current one, its name and its folder
    /// (0x006D086F). An empty list (0x006D07DB, 0x006D07E9 taken) leaves the choice empty, not the one chosen before as
    /// `ChooseHero` would. `hero` holds the folder the list is keyed by (HeroInfo +0x98, set into CurrentHeroDir at
    /// 0x006D086F); CurrentHero takes the entry's Name (HeroInfo +0x70's string, assigned at 0x006D0824), which
    /// [`SaveView::current_hero`] answers. `RefreshHeroes(0)` (0x006D074B) is the caller's here: it reads the install,
    /// and the list is given made again.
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
    /// `ResetForPregame` (0x006D0720) and `ChooseHero` (0x006CBF10) copy the first entry's Name attribute (HeroInfo
    /// +0x70, its string at +0x7C, `wstring::operator=` at 0x006D0824) beside its folder (+0x98 into CurrentHeroDir at
    /// 0x006D086F); the folder itself where no listed hero has it. Where `ChooseHero` gave it the party's hero's own
    /// name ([`SaveView::hero_name`]), that name.
    pub fn current_hero(&self) -> &str {
        if let Some(name) = &self.hero_name {
            return name;
        }
        self.heroes
            .iter()
            .find(|h| h.folder == self.hero)
            .map_or(&self.hero, |h| &h.name)
    }

    /// `SaveLoadProxy::ChooseHero` (0x006CBF10), the first call of `ChooseHeroAndRefreshSaves` (0x006D15D0), on the
    /// hero list as it stands (it is not made again):
    /// - the list's first hero where there is one (0x006CBF35): its Name into CurrentHero (0x006CBF74) and its folder
    ///   into CurrentHeroDir (+0x98, 0x006CBFCA); an empty list leaves both as chosen before;
    /// - then, where the party and its hero object exist (0x006CBFD9, 0x006CBFF2), `party_hero` over it: the hero
    ///   object's name into CurrentHero (0x006CC016) and the save game's folder into CurrentHeroDir (0x006CC036).
    ///
    /// The hero list is left as it is.
    ///
    /// Not carried:
    /// - the list's Name is assigned straight into CurrentHero's string with the Name attribute's +8 word beside it
    ///   (0x006CBF74, 0x006CBF87), not through `Set`, so no notice goes out; the tree is read on demand
    ///   ([`SaveView::current_hero`]) and keeps neither the word nor a notice;
    /// - the list's default entry (0x00C357C8 at 0x006CBF59 and 0x006CBFAD) and `_invalid_parameter_noinfo`
    ///   (0x006CBF4F, 0x006CBFA3) are not reachable: the tests at 0x006CBF27 and 0x006CBF35 have already left for an
    ///   empty list;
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
    /// [`SaveView::choose_hero`] with `party_hero`), then `RefreshSaves` (0x006D1160, the tail jump at 0x006D15DB) on
    /// the same proxy, `refresh_saves`, which lists the saves of the hero just chosen. The hero list is not made again
    /// (no `RefreshHeroes` 0x006CFB60) and the mode is not touched.
    pub fn choose_hero_and_refresh_saves(
        &mut self,
        party_hero: Option<PartyHero>,
        refresh_saves: impl FnOnce(&mut Self),
    ) {
        self.choose_hero(party_hero);
        refresh_saves(self);
    }

    /// `SaveLoadProxy::ImportHeroFromSave` (0x006D1850, `ret 0x10`: the hero's and the save's places in the lists,
    /// whether only the looks are taken, whether the saves are listed again): creation's ImportHero and
    /// UpdateHeroAppearance.
    /// - ImportItemIssues (+0x170) is cleared first, whatever follows (`MOV byte ptr [EAX], 0x0` at 0x006D1863 and the
    ///   attribute's notice through slot +0x24 at 0x006D186D, as [`SaveView::set_flag_0x170`] does).
    /// - The hero list's entry becomes the current hero, its name and its folder (CurrentHero +0xC8, CurrentHeroDir
    ///   +0xE4, 0x006D18B4 and 0x006D1903; `hero` here is the folder the list is keyed by). An index past the list
    ///   reads through the list's default pointer (0x006D1891 taken: 0x00C357C8, no entry), which nothing the movie
    ///   sends reaches; the current hero is left.
    /// - `refresh` lists that hero's saves again (`RefreshSaves` 0x006D1160, 0x006D190A not taken).
    /// - An empty save list or an index past it answers false with nothing loaded (0x006D1925, 0x006D192F, 0x006D193E,
    ///   0x006D194E).
    /// - Else the entry's save is loaded and put in creation's hero (`import`: `LoadFromSlot` 0x006461B0, `ParseData`
    ///   0x006488A0 and `CreateHeroFromChargen` 0x0069DF10, the call at 0x006D19E4, each failing at 0x006D19C5,
    ///   0x006D19D0, 0x006D19EB); `import` answers the folder the imported hero is given (`CreateCharacterFolder`
    ///   0x00645FC0 on the save's emptied folder name, 0x006D1A00), which becomes the current hero (0x006D1A2C), or
    ///   none where it failed.
    ///
    /// Not carried:
    /// - CurrentHero's own string (+0xC8, assigned at 0x006D18B4 with the Name attribute's word beside it, 0x006D18C7)
    ///   keeps the listed hero's Name after a done import, while CurrentHeroDir is the new folder;
    ///   [`SaveView::current_hero`] answers by the folder, so the new folder's name there. Nothing reads it so: the
    ///   load and save screen, whose movie reads `SaveLoad.CurrentHero`, opens through `SetMode` (0x006D1A50), whose
    ///   `ChooseHero` (0x006CBF10) writes both again (0x006CBF74, 0x006CC016) with a hero listed or a party's hero, and
    ///   creation has the party's hero.
    /// - The two bytes at +0x180 and +0x181 (0x006D1957, 0x006D1960) say which import runs and are cleared before the
    ///   return (0x006D1A37, 0x006D1A3E): they hold nothing once the call is over.
    /// - The client's `SaveGame` (+0x14C, the test at 0x006D197A) is made with the client and is never null here.
    pub fn import_hero_from_save(
        &mut self,
        hero: usize,
        save: usize,
        refresh: bool,
        refresh_saves: impl FnOnce(&mut Self),
        import: impl FnOnce(&SaveEntry) -> Option<String>,
    ) -> bool {
        self.set_flag_0x170(false);
        if let Some(h) = self.heroes.get(hero) {
            self.hero.clone_from(&h.folder);
            // CurrentHero takes the entry's Name (0x006D18B4), not a name `ChooseHero` gave it.
            self.hero_name = None;
        }
        if refresh {
            refresh_saves(self);
        }
        let Some(entry) = self.files.get(save) else {
            return false;
        };
        let Some(folder) = import(entry) else {
            return false;
        };
        self.hero = folder;
        true
    }

    /// Previews a highlighted hero's newest save (`SaveLoad.HeroHighlighted` in console `gp_chargen.gfx`) without
    /// rescanning every save slot when [`HeroEntry::newest_load`] is already known, falling back to `refresh_saves`
    /// when it is empty.
    pub fn preview_hero_newest(
        &mut self,
        hero: usize,
        refresh_saves: impl FnOnce(&mut Self),
        import: impl FnOnce(&str) -> Option<String>,
    ) -> bool {
        self.set_flag_0x170(false);
        let newest_load = if let Some(h) = self.heroes.get(hero) {
            self.hero.clone_from(&h.folder);
            self.hero_name = None;
            (!h.newest_load.is_empty()).then(|| h.newest_load.clone())
        } else {
            None
        };
        let load = if let Some(load) = newest_load {
            load
        } else {
            refresh_saves(self);
            let Some(entry) = self.files.first() else {
                return false;
            };
            entry.load.clone()
        };
        let Some(folder) = import(&load) else {
            return false;
        };
        self.hero = folder;
        true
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

/// `HeroInfo::ReadMetaName` (0x006CC090): a hero's `Name` is the `.das.met`'s character name (its field 0x41A7, read
/// with the empty string as the default, 0x006CC0B3), `character` here, the empty string where the file has none. The
/// caller, `SaveLoadProxy::AddHero` (0x006CEA00), gives a name left empty, by that or by no `.das.met` at all, the
/// character's folder (0x006CEEFF, 0x006CEF0E).
pub fn read_meta_name(character: &str, folder: &str) -> String {
    if character.is_empty() { folder } else { character }.to_owned()
}

/// The genders' table (m2da_base 92), the one `HeroInfo::ReadMetaGender` asks `GdaStore::FindTable` for (`PUSH 0x5c` at
/// 0x006CC630).
pub const GENDERS_TABLE: i32 = 0x5C;

/// The hash of the name of the genders' `Name` column, the immediate `HeroInfo::ReadMetaGender` hands the table's
/// getter (`PUSH 0xb22d0123` at 0x006CC647).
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
/// the GFF through its template view (0x004D54D0, 0x004D5230, 0x004E4300), here by paragon-formats' reader. The table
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

/// The classes' table (m2da_base 3), the one `SaveLoadProxy::ReadMetaClass` asks `GdaStore::FindTable` for (`PUSH 0x3`
/// at 0x006CC3C9).
pub const CLASSES_TABLE: i32 = crate::tables::cla_data::ID;

/// The hash of the name of the classes' `NameStrRef` column, the immediate `SaveLoadProxy::ReadMetaClass` hands the
/// table's getter (`PUSH 0x3273f70d` at 0x006CC3E3).
pub const CLASS_NAME_HASH: u32 = 0x3273_F70D;

/// `SaveLoadProxy::ReadMetaClass` (0x006CC300): a hero's `Class` is the text of the string the classes' table
/// ([`CLASSES_TABLE`]) names in its `NameStrRef` column ([`CLASS_NAME_HASH`]) at the row whose ID is the `.das.met`'s
/// class (its field 0x41A3, read as a dword with 0 as the default, 0x006CC37A to 0x006CC3B2, which is also handed back
/// as the class ID, 0x006CC3BE), `class` here. The name is first made the empty string (0x006CC325 to 0x006CC375) and
/// stays so where the install has no such table (`JZ` at 0x006CC3D2) or the table's int getter by row ID and column
/// hash (its slot +0x28, `CALL EDX` at 0x006CC3EB) answers false, no such row or cell (`JZ` at 0x006CC3EF); else it is
/// the string of the id the getter wrote (0x006CC3F1 to 0x006CC40D). `name`: that getter, by table, row ID and column
/// hash; `string`: the talk table's text of an id.
///
/// Left: the exe keeps the string's id in the LocString (0x004D1C70, 0x00401E90) for the interface to resolve, where
/// the hero list here holds the text itself, the empty string where the talk table has none. The field is read from
/// the GFF through its template view (0x004D54D0, 0x004D5230, 0x004E4300), here by paragon-formats' reader. The table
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
/// labelled: the races' table ([`RACES_TABLE`], `PUSH 0x5` at 0x006CC7A1) gives its `Label` ([`RACE_LABEL_HASH`]) at
/// the row whose ID is the `.das.met`'s race (field 0x41A5, 0x006CC72E to 0x006CC75C), `race` here, by its string
/// getter by row ID and column hash (its slot +0x20, `CALL EDX` at 0x006CC7FA); the label has its A to Z lowered
/// (`String::ToLowerAscii` 0x004C3970, at 0x006CC809) and its UTF-16 text hashed (`Crc32Wide` 0x004CA9A0 through
/// 0x004C1150, at 0x006CC820), and that hash is the column the names' table's int getter (its slot +0x28, `CALL EDX` at
/// 0x006CC82C) is asked for. The background is first made the empty string (0x006CC6DC to 0x006CC71B) and stays so
/// where the install lacks either table (`JZ` at 0x006CC7C2 and 0x006CC7CA), the race has no label (`JZ` at 0x006CC7FE)
/// or the names' table has no such row or cell (`JZ` at 0x006CC846); else it is the string of the id the getter wrote
/// (0x006CC848 to 0x006CC861). `label`: the string getter and `name`: the int getter, each by table, row ID and column
/// hash; `string`: the talk table's text of an id.
///
/// Left: the exe keeps the string's id in the LocString (0x004D1C70, 0x00401E90) for the interface to resolve, where
/// the hero list here holds the text itself, the empty string where the talk table has none. The fields are read from
/// the GFF through its template view (0x004D54D0, 0x004D5230, 0x004E4300), here by paragon-formats' reader. The table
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
                paragon_formats::gda::crc32_wide(lowered.iter().copied()),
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
