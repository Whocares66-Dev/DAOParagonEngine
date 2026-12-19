//! The conversations' files and talk tables: read, kept, their lines and voices. The talk tables themselves are
//! paragon-data's (`paragon_data::talk_tables::Talks`); [`Talks`] here is the app's resource around them, with the
//! conversation's own texts (a reply's text and icon).

use crate::audio::{VoiceClip, Voices};
#[cfg(feature = "gui")]
use crate::conversation::dialogue::text::CONTINUE;
use bevy::prelude::*;
use paragon_core::conversation as rules;
use paragon_data::tables::Tables;
use std::sync::Arc;

/// The game's talk tables as the app's resource: paragon-data's tables (`paragon_data::talk_tables::Talks`, which this
/// derefs to: a string by its id, a template's text, the tables themselves), shared with the scripts' host
/// (`GetStringByStringId`, `GetTlkTableString`), so cheap to clone. A reading that fails is logged here.
#[derive(Resource, Clone, Default)]
pub struct Talks(paragon_data::talk_tables::Talks);

impl std::ops::Deref for Talks {
    type Target = paragon_data::talk_tables::Talks;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

/// The log's line for talk tables that could not be read.
fn warn_unread(unread: Option<paragon_assets::Error>) {
    if let Some(e) = unread {
        warn!("talk tables: {e}");
    }
}

impl Talks {
    /// The journal entry exactly as the screen reads it.
    #[cfg(any(feature = "gui", feature = "remote"))]
    pub(crate) fn quest(
        &self,
        e: &paragon_core::world::plots::journal::JournalEntry,
    ) -> paragon_core::gui::tree::QuestView {
        paragon_core::gui::tree::QuestView {
            resref: e.resref.clone(),
            parent: e.parent.clone(),
            group: e.group.clone(),
            // A plot whose name has no text is named by its resref (`SetPlotFlag` 0x0075F7E0: `name.SetText(resref)` where
            // the name's text is empty).
            name: match e.title {
                Some(t) => self.string(t).unwrap_or_default(),
                None => e.resref.clone(),
            },
            description: e.text.and_then(|t| self.string(t)).unwrap_or_default(),
            completed: e.completed,
            updated: e.updated,
            area: e.area.clone(),
            offer_id: e.offer_id.clone(),
        }
    }

    /// The game's tables for the install the index reads, in load order (`CTlkTable::LoadTables` 0x004E5A80) until
    /// `set_gender` reorders them.
    pub fn new(index: Arc<paragon_assets::Index>) -> Self {
        let (tables, unread) = paragon_data::talk_tables::Talks::new(index);
        warn_unread(unread);
        Self(tables)
    }

    /// Reloads all talk tables from `index` in place so every clone (including active movie hooks) immediately
    /// observes the new campaign's `.tlk` tables and `Index`.
    pub fn reload(&self, index: Arc<paragon_assets::Index>) {
        warn_unread(self.0.reload(index));
    }

    #[cfg(test)]
    pub(crate) fn from_tables(tables: paragon_formats::talk_tables::TalkTables) -> Self {
        Self(paragon_data::talk_tables::Talks::from_tables(tables))
    }

    /// A reply icon's label (`GameModeDialog::GetReplyIconLabel` 0x0068CD80, core's `text::reply_icon_label`), its row
    /// of table 202 `toolset_dlgicons` read here: the StrRef and the Name, none without the table. Every row of the
    /// shipped table has a StrRef: "Persuade" for 3.
    #[cfg(feature = "gui")]
    fn icon_label(&self, icon: i32) -> Option<String> {
        const TABLE: &str = "toolset_dlgicons.gda";
        let index = self.index()?;
        let row = index.table_rows(TABLE).is_ok().then(|| {
            let text = |column| index.table_cell(TABLE, icon, column).ok();
            let strref = text("StrRef").and_then(|c| c.number()).unwrap_or(0.0) as u32;
            (strref, text("Name").and_then(|c| c.text().map(str::to_owned)))
        });
        Some(rules::text::reply_icon_label(row, |id| self.string(id)))
    }

    /// An empty response (a reply with no text, or the vector's -1): icon 0, and "(Continue.)" when `continue_text`.
    #[cfg(feature = "gui")]
    pub(super) fn empty_reply(&self, continue_text: bool) -> (String, i32) {
        let shown = if continue_text {
            self.text(CONTINUE)
        } else {
            String::new()
        };
        (shown, 0)
    }

    /// A reply's text and icon as `GameModeDialog::AddResponse` (0x00690810, core's `text::reply_text`) gives them to
    /// the movie, "(Continue.)" being string 181162 when `continue_text` (dialog +0x1B4).
    #[cfg(feature = "gui")]
    pub(super) fn reply(&self, text: u32, inline: Option<&str>, icon: i32, continue_text: bool) -> (String, i32) {
        rules::text::reply_text(
            self.line_text(text, inline),
            icon,
            |icon| self.icon_label(icon),
            || self.empty_reply(continue_text).0,
        )
    }

    pub(crate) fn npc_text(&self, mode: &rules::dialogue_mode::DialogueMode) -> String {
        let (text, inline) = mode.npc_text();
        self.line_text(text, inline)
    }

    pub(super) fn line_text(&self, id: u32, inline: Option<&str>) -> String {
        if let Some(s) = inline
            && !s.is_empty()
        {
            return s.to_owned();
        }
        self.text(id)
    }

    /// Talk-table text for `id` (`LocString::GetText` 0x004D1EB0 / `CTlkTable::GetString` 0x004E4990):
    /// empty for `u32::MAX` or any string id absent from the loaded talk tables so empty continue replies
    /// in modules without `.tlk` tables (e.g. `PC_GAMER_TALE`) are treated as empty rather than `<id>`.
    pub(super) fn text(&self, id: u32) -> String {
        if id == u32::MAX {
            return String::new();
        }
        self.string(id).unwrap_or_default()
    }
}

/// The talk tables' markup (`dialog_tags`, table 143: DialogTag, MarkupTag, in row order).
pub fn dialog_tags(install: &paragon_assets::Index) -> Vec<(String, String)> {
    install
        .worksheet_rows(143)
        .unwrap_or_default()
        .into_iter()
        .map(|row| {
            let cell = |c: &str| {
                install
                    .worksheet_cell(143, row, c)
                    .ok()
                    .and_then(|c| c.text().map(str::to_owned))
                    .unwrap_or_default()
            };
            (cell("DialogTag"), cell("MarkupTag"))
        })
        .collect()
}

/// A line's voice (`ShowLine` 0x0068E89C, `CAmbientDialogManager::PlayLine` 0x006FE4A0: `BuildVoiceOverName` of the
/// bank and the text, the female variant first for a female party leader), none for a line marked to play without one
/// in the game.
pub(super) fn voice_of(
    voices: &Voices,
    world: &paragon_core::world::World,
    bank: &str,
    text: u32,
    no_vo_in_game: bool,
) -> Option<VoiceClip> {
    if no_vo_in_game {
        return None;
    }
    let female = rules::voice::voice_female(world);
    voices.voice(bank, text, female)
}

/// Makes every `CTlkTable::SetGender` call the rules told (`ForScript_SetPartyLeader` 0x006361D5 and the leader's
/// `CCCreature::SetGender` 0x006A68C0) in call order. The rules tell a call only where the script world's machine held
/// no talk tables to order inside it (`membership::order_talk_tables`: a world not yet the app's, a machine installed
/// before these tables were read); a call the machine took is ordered there, inside the script's command
/// (`InstallData::set_talk_gender`), and is not told, so no call is made twice.
pub(super) fn talk_tables_follow_hero(
    mut genders: MessageReader<paragon_core::game::party::TalkGender>,
    talks: Res<Talks>,
) {
    for gender in genders.read() {
        talks.set_gender(gender.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_formats::{talk_tables, tlk};

    fn entry(name: &str, female: bool, strings: &[(u32, Option<&str>)]) -> talk_tables::Entry {
        talk_tables::Entry {
            name: name.to_owned(),
            file: name.to_owned(),
            female,
            table: Arc::new(tlk::Table::parse(tlk::encode(strings)).unwrap()),
        }
    }

    /// Two plain tables and two female ones, each answering string 1 with its own name.
    fn tables() -> talk_tables::TalkTables {
        let mut tables = talk_tables::TalkTables::new();
        tables.push(entry("core", false, &[(1, Some("core_m"))]));
        tables.push(entry("sp", false, &[(1, Some("sp_m"))]));
        tables.push(entry("core_f", true, &[(1, Some("core_f"))]));
        tables.push(entry("sp_f", true, &[(1, Some("sp_f"))]));
        tables
    }

    /// `ForScript_SetPartyLeader` (0x00636180) calls `CTlkTable::SetGender` inside itself (0x006361D5): with the script
    /// world's machine installed over the app's talk tables, the string read straight after the call is the new
    /// leader's gender's, nothing is told, and the frame after makes no second call (which would move the female
    /// tables again and put `core_f` in front).
    #[test]
    fn a_leader_named_through_the_installed_machine_orders_the_tables_at_once_and_once() {
        use paragon_core::game::party::TalkGender;
        use paragon_core::game::party::membership::for_script_set_party_leader;
        let string_1 = |app: &App| app.world().resource::<Talks>().string(1);

        let mut app = App::new();
        paragon_core::world::World::install(app.world_mut());
        let index = paragon_assets::Index::build(&std::env::temp_dir().join("talk_gender_host"), None, None).unwrap();
        app.insert_resource(crate::world::level::Install(Arc::new(index)));
        app.insert_resource(crate::scripting::ScriptCache::default());
        app.insert_resource(Talks::from_tables(tables()));
        app.add_systems(PreUpdate, talk_tables_follow_hero);
        crate::scripting::refresh_script_host_now(app.world_mut());
        assert_eq!(string_1(&app).as_deref(), Some("core_m"));

        let rules = paragon_core::world::World::from_ecs_mut(app.world_mut());
        let hero = rules.hero();
        rules.creature_mut(hero).expect("the hero").identity.gender = paragon_core::gui::portrait::GENDER_FEMALE;
        for_script_set_party_leader(rules, hero);
        let told = rules.told::<TalkGender>();
        assert!(told.is_empty(), "ordered inside the call, not told: {told:?}");
        assert_eq!(string_1(&app).as_deref(), Some("sp_f"), "before the call returns");
        app.update();
        let after = string_1(&app);
        assert_eq!(after.as_deref(), Some("sp_f"), "no second call the frame after");

        // Without the app's tables behind the machine the call is told, and the frame's system makes it, once.
        app.world_mut().remove_resource::<Talks>();
        crate::scripting::refresh_script_host_now(app.world_mut());
        app.insert_resource(Talks::from_tables(tables()));
        let rules = paragon_core::world::World::from_ecs_mut(app.world_mut());
        for_script_set_party_leader(rules, hero);
        assert_eq!(rules.told::<TalkGender>(), [TalkGender(true)]);
        assert_eq!(string_1(&app).as_deref(), Some("core_m"), "not ordered inside the call");
        app.update();
        assert_eq!(string_1(&app).as_deref(), Some("sp_f"));
    }

    #[test]
    fn repeated_same_gender_messages_reorder_tables_every_call() {
        let mut app = App::new();
        paragon_core::world::World::install(app.world_mut());
        app.insert_resource(Talks::from_tables(tables()));
        app.add_systems(PreUpdate, talk_tables_follow_hero);

        // One male call reverses plain tables -> sp_m wins.
        paragon_core::world::World::from_ecs_mut(app.world_mut()).tell(paragon_core::game::party::TalkGender(false));
        app.update();
        assert_eq!(app.world().resource::<Talks>().string(1).as_deref(), Some("sp_m"));

        // A second male call reverses plain tables again -> core_m wins.
        paragon_core::world::World::from_ecs_mut(app.world_mut()).tell(paragon_core::game::party::TalkGender(false));
        app.update();
        assert_eq!(app.world().resource::<Talks>().string(1).as_deref(), Some("core_m"));

        // Two female calls in one frame each run in order: sp_f then reversed back to core_f.
        let rules = paragon_core::world::World::from_ecs_mut(app.world_mut());
        rules.tell(paragon_core::game::party::TalkGender(true));
        rules.tell(paragon_core::game::party::TalkGender(true));
        app.update();
        assert_eq!(app.world().resource::<Talks>().string(1).as_deref(), Some("core_f"));
    }
}
