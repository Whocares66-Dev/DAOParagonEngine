use super::{Consume, GameMode, Tutorial};
use crate::world::World;
use crate::world::plots::flags::set_plot_flag;
use crate::world::plots::plot::{PlotData, PlotFlagData};

/// plottypes (worksheet 108): rows 13 and 15 are tutorials.
fn tut() -> crate::test_support::Fixture {
    crate::test_support::Fixture::default().tables(
        crate::test_support::TableRows::default()
            .int(108, "IsTutorial", 13, 1)
            .int(108, "IsTutorial", 15, 1)
            .int(108, "IsTutorial", crate::test_support::ANY, 0),
    )
}

/// The plots "tut" (type 13, pausing), "calm" (a tutorial plot, type 15, whose PlotAllowPausing (13023) is 0) and
/// "quest" (type 1).
fn tut_plots() -> crate::test_support::Plots {
    let flag = |id: i32| PlotFlagData {
        id,
        name: format!("F{id}"),
        journal: 100 + id as u32,
        ..PlotFlagData::default()
    };
    crate::test_support::Plots::default()
        .plot(PlotData {
            resref: "tut".into(),
            guid: "AA".into(),
            name: 7,
            entry_type: 13,
            allow_pausing: true,
            flags: vec![flag(0), flag(1), flag(2), flag(4)],
            ..PlotData::default()
        })
        .plot(PlotData {
            resref: "calm".into(),
            guid: "CC".into(),
            name: 8,
            entry_type: 15,
            allow_pausing: false,
            flags: vec![flag(0)],
            ..PlotData::default()
        })
        .plot(PlotData {
            resref: "quest".into(),
            guid: "BB".into(),
            entry_type: 1,
            flags: vec![flag(0), flag(1)],
            ..PlotData::default()
        })
}

/// The flag set TRUE as a script sets it, the tutorial plots entered on the world's first set.
fn set(world: &mut World, plot: &str, flag: i32) {
    if world.plots().manager.plot("tut").is_none() {
        tut_plots().enter(world);
    }
    let data = tut();
    let mut f = crate::scripting::delivery::functions(world);
    f.game.tables = &data;
    set_plot_flag(&mut f.game, plot, flag, true, 0, false);
}

#[test]
fn a_tutorial_flag_adds_its_page_and_the_following_pages() {
    let mut world = World::default();
    set(&mut world, "tut", 0);
    let list = &world.interface().tutorials;
    let pages: Vec<_> = list
        .entries
        .iter()
        .map(|e| (e.title, e.text, e.codex.as_str()))
        .collect();
    // Flag 0, 1 and 2 are pages (3 is not a flag of the plot: the chain stops).
    assert_eq!(pages, [(7, 100, "tut"), (7, 101, "tut"), (7, 102, "tut")]);
    assert!(list.paused);
    assert!(world.plots().manager.stored_flag("AA", 2));
    assert!(!world.plots().manager.stored_flag("AA", 4));
    // A plot of another type adds nothing.
    set(&mut world, "quest", 0);
    assert_eq!(world.interface().tutorials.entries.len(), 3);
}

#[test]
fn a_flag_set_again_adds_nothing() {
    // SetPlotFlag's tail runs only when the new value differs from the old (0x0075FC78, DAOLib dev/PLOTS.md, #183):
    // a second combat's WR_SetPlotFlag of the same tutorial flag queues nothing, though the pages were consumed.
    let mut world = World::default();
    set(&mut world, "tut", 0);
    world
        .interface_mut()
        .tutorials
        .consume_in(Consume::All, GameMode::Explore);
    assert!(!world.interface().tutorials.paused);
    set(&mut world, "tut", 0);
    assert!(world.interface().tutorials.entries.is_empty());
    assert!(!world.interface().tutorials.paused);
    // The flag read back as set.
    assert!(world.plots().manager.stored_flag("AA", 0));
}

#[test]
fn with_show_tutorials_off_nothing_is_added_but_the_later_flags_are_set() {
    let mut world = World::default();
    world.interface_mut().tutorials.show = false;
    set(&mut world, "tut", 0);
    assert!(world.interface().tutorials.entries.is_empty());
    assert!(!world.interface().tutorials.paused);
    assert!((0..=2).all(|flag| world.plots().manager.stored_flag("AA", flag)));
}

/// When a tutorial page that allows pausing is added in explore or combat, the game shall be paused at once; when a
/// consume empties the list the control had paused it for, it shall be unpaused at once. [AddTutorial 0x00693F10:
/// `SetPaused(1, 0)` at 0x006940EC; ConsumeTutorial 0x00693630: `SetPaused(0, 0)` at 0x006936FA]
#[test]
fn a_pausing_tutorial_pauses_the_game_and_its_consume_unpauses_it() {
    let mut world = World::default();
    set(&mut world, "tut", 0);
    assert!(world.paused(), "the page added");
    world.consume_tutorial(Consume::Head);
    assert!(world.paused(), "pages left");
    world.consume_tutorial(Consume::All);
    assert!(!world.paused(), "the list emptied");
}

#[test]
fn a_pause_the_player_lifts_leaves_the_tutorial_no_longer_holding_it() {
    // GameMode::OnPausedChanged (0x006946E0): the game going on clears the control's +0x84, so the popup's later
    // consume does not unpause a game the player has paused again meanwhile.
    let mut world = World::default();
    set(&mut world, "tut", 0);
    world.set_paused(true, false);
    assert!(world.interface().tutorials.paused, "pausing leaves the flag");
    world.set_paused(false, false);
    assert!(!world.interface().tutorials.paused);
    world.set_paused(true, false);
    let lifts = world
        .interface_mut()
        .tutorials
        .consume_in(Consume::All, GameMode::Explore);
    assert!(!lifts, "nothing of the control's to lift");
}

/// Under a full-screen screen the add's pause test reads the GUI mode: no pause.
#[test]
fn a_tutorial_added_under_a_full_screen_screen_does_not_pause() {
    let mut world = World::default();
    world.enter_gui_mode(false);
    set(&mut world, "tut", 0);
    assert_eq!(world.interface().tutorials.entries.len(), 3);
    assert!(!world.interface().tutorials.paused);
}

/// The page is the plot's name, the set flag's journal text and the plot's resref (0x0075ED50, 0x0075F520 with the
/// flag, 0x0075F070), and the plot's AllowPausing (`GetPlotAllowPausing` 0x0075F350: its 13023 byte set answers
/// true, 0x0075C5EF) pauses in explore; a page of a later flag carries that flag's text.
#[test]
fn a_page_is_the_plots_name_the_flags_text_and_the_plots_resref() {
    let mut world = World::default();
    world.ask_and_take(GameMode::Explore, false);
    set(&mut world, "tut", 2);
    let t = &world.interface().tutorials;
    assert_eq!(
        t.entries,
        [Tutorial {
            title: 7,
            text: 102,
            codex: "tut".into(),
            allow_pausing: true,
        }]
    );
    assert!(t.paused);
}

/// A plot whose 13023 byte is 0 answers false: its page is added, in explore, without a pause.
#[test]
fn a_plot_that_does_not_allow_pausing_adds_its_page_without_a_pause() {
    let mut world = World::default();
    world.ask_and_take(GameMode::Explore, false);
    set(&mut world, "calm", 0);
    let t = &world.interface().tutorials;
    assert_eq!(t.entries.len(), 1);
    assert!(!t.entries[0].allow_pausing);
    assert_eq!(t.entries[0].codex, "calm");
    assert!(!t.paused);
}

/// No plot (FindPlot null, 0x0075F389) answers false: no pause, and no page, the tail stopping at the missing plot.
#[test]
fn a_missing_plot_neither_pauses_nor_adds() {
    let mut world = World::default();
    world.ask_and_take(GameMode::Explore, false);
    set(&mut world, "nothing", 0);
    assert!(world.interface().tutorials.entries.is_empty());
    assert!(!world.interface().tutorials.paused);
}
