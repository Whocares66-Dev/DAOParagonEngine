use crate::game::Game;
use crate::scripting::delivery::through_functions;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;

/// One quest of the board, as the movie reads it (`Journal.ChanterBoard.ChanterEntries.<i>.*`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChanterEntry {
    pub plot_name: String,
    pub journal_text: String,
    pub plot_res_ref: String,
    pub accepted: bool,
    /// The plot flag Accept sets (not shown to the movie).
    pub accepted_flag: i32,
}

/// The board ShowChantersGUI built (`Journal.ChanterBoard`): its header text and its quests.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChanterBoard {
    pub id: i32,
    pub header: String,
    pub label: String,
    pub texture: String,
    pub entries: Vec<ChanterEntry>,
}

/// The Chanter's board ShowChantersGUI built, for the screen; none until then and after it is cleared. A resource of
/// the rules' world, reached through [`World::chanter_board`](crate::world::World::chanter_board).
#[derive(Clone, Debug, Default, PartialEq, Eq, bevy_ecs::resource::Resource)]
pub struct ChanterBoardKept(pub Option<ChanterBoard>);

impl World {
    /// The Chanter's board kept for the screen ([`ChanterBoardKept`]): none until ShowChantersGUI builds one.
    pub fn chanter_board(&self) -> &Option<ChanterBoard> {
        &self.ecs().resource::<ChanterBoardKept>().0
    }

    /// [`Self::chanter_board`], to change it.
    pub fn chanter_board_mut(&mut self) -> &mut Option<ChanterBoard> {
        &mut self.ecs_mut().resource_mut::<ChanterBoardKept>().into_inner().0
    }
}

impl ChanterBoard {
    /// `ChanterBoard::AddEntry` (0x006F3370): the plot found by its resref exactly (`ForScript_GetPlotGUID` 0x0075CB30,
    /// at 0x006F33DA) and its visible flag set (`PlotManager::GetPlotFlag` 0x0075EA60, no script call, owner -1, at
    /// 0x006F33F6), else no entry. The entry: PlotName the plot's name (`GetPlotName` 0x0075ED50), JournalText the
    /// visible flag's journal text (`GetFlagJournalText` 0x0075F520), PlotResRef the reference as given (0x006F34AB),
    /// Accepted as the caller gives it (0x006F34C4) and the AcceptedFlag (+0xF8, 0x006F34CA), put at the end of the
    /// entries.
    pub fn add_entry(
        &mut self,
        game: &mut Game<'_>,
        plot_ref: &str,
        visible_flag: i32,
        accepted_flag: i32,
        accepted: bool,
    ) {
        self.add_entry_with(game, plot_ref, visible_flag, accepted_flag, accepted, str::to_owned);
    }

    /// [`Self::add_entry`] taking an already-owned `plot_ref` so [`super::build_chanter_board`] avoids cloning it.
    pub(super) fn add_entry_owned(
        &mut self,
        game: &mut Game<'_>,
        plot_ref: String,
        visible_flag: i32,
        accepted_flag: i32,
        accepted: bool,
    ) {
        let Some((plot_name, journal_text)) = resolve_entry_texts(game, &plot_ref, visible_flag) else {
            return;
        };
        self.entries.push(ChanterEntry {
            plot_name,
            journal_text,
            plot_res_ref: plot_ref,
            accepted,
            accepted_flag,
        });
    }

    fn add_entry_with(
        &mut self,
        game: &mut Game<'_>,
        plot_ref: &str,
        visible_flag: i32,
        accepted_flag: i32,
        accepted: bool,
        into_owned: impl FnOnce(&str) -> String,
    ) {
        let Some((plot_name, journal_text)) = resolve_entry_texts(game, plot_ref, visible_flag) else {
            return;
        };
        self.entries.push(ChanterEntry {
            plot_name,
            journal_text,
            plot_res_ref: into_owned(plot_ref),
            accepted,
            accepted_flag,
        });
    }
}

fn resolve_entry_texts(game: &mut Game<'_>, plot_ref: &str, visible_flag: i32) -> Option<(String, String)> {
    let guid = game.world.plots().manager.guid_by_resref(plot_ref)?.to_owned();
    if !through_functions(game, |f| f.plot_flag(&guid, visible_flag, OBJECT_INVALID, false)) {
        return None;
    }
    let (name_strref, journal_strref) = game
        .world
        .plots()
        .manager
        .plot(&guid)
        .map_or((u32::MAX, u32::MAX), |p| {
            (p.name, p.flag(visible_flag).map_or(u32::MAX, |flag| flag.journal))
        });
    Some((text_of(game, name_strref), text_of(game, journal_strref)))
}

fn text_of(game: &Game<'_>, strref: u32) -> String {
    if strref == u32::MAX {
        return String::new();
    }
    game.tables.and_then(|d| d.string(strref as i32)).unwrap_or_default()
}
