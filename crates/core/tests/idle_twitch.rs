//! The idle twitch's contracts (`CCCreature::UpdateIdleTwitch` 0x006AB6E0): which twitch an expired countdown plays and
//! how the C runtime's `rand()` stream is drawn for it, which later draws of the same stream depend on.

mod common;

use common::{creature, world};
use paragon_core::idle_twitch::{Frame, Party, TWITCH_FIRST, base_ms, countdown_ms, update};
use paragon_core::random::Randoms;
use paragon_core::{GameMode, PLAY_ANIMATION};

struct NoTables;

impl paragon_core::Data for NoTables {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    // globals.gda's rows 12 to 15, the idle waits, in its Value column (0x3FC13DE1): the shipped 12000, 6000, 10000, 5000.
    fn m2da_float_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<f32> {
        (table == paragon_core::TABLE_GLOBAL && column_hash == 0x3FC1_3DE1)
            .then(|| [12_000.0, 6_000.0, 10_000.0, 5_000.0].get((row - 12) as usize).copied())
            .flatten()
    }
}

/// What one expired countdown did: the rows it queued, the countdown after, the stream as it was before, and the row the
/// countdown is taken from (the creature is no party member; `hostile` its hostility to the controlled creature).
struct Expired {
    rows: Vec<i32>,
    countdown: i32,
    look_at_disabled: bool,
    before: Randoms,
    base: i32,
}

/// A creature in its pause, idle, its countdown run out, the hero beside it; the twitch's update run once in `mode`. It
/// passes every test before the twitch as the exe has them: not in the combat state (0x006AB70F), the pause playing
/// (0x006AB71F), no current command (0x006AB738), below AI level 2 (0x006AB747) with the party there (0x006AB752) and a
/// member within 50 m (0x006AB77E), the countdown out (0x006AB799), no blend-tree ability (0x006AB7B8), the weapons as the
/// template has them (0x006AB7C9) and sheathed (0x006AB7DC), the combat trees off (0x006AB7EA).
fn expire(mode: GameMode) -> Expired {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, [0.0; 3]);
    let hero = w.hero();
    let party = Party { controlled: hero, mode };
    let frame = Frame {
        elapsed_ms: 1,
        playing: Some(paragon_core::performing::PAUSE_ROW),
        combat_trees: false,
        command_ended: false,
    };
    let base = base_ms(&NoTables, mode, false, paragon_core::hostile_to(&w, c, hero));
    let before = w.random;
    let mut countdown = Some(0);
    update(&mut w, c, &party, &frame, &mut countdown, &NoTables);
    let rows = w
        .get(c)
        .unwrap()
        .commands
        .iter()
        .filter(|q| q.kind == PLAY_ANIMATION)
        .map(|q| q.ints[0])
        .collect();
    Expired {
        rows,
        countdown: countdown.unwrap(),
        look_at_disabled: w.look_at_disabled.contains(&c),
        before,
        base,
    }
}

/// `UpdateIdleTwitch` 0x006AB83F: in the explore, combat and GUI modes the twitch's pick (`PickPauseTwitchAnimation`
/// 0x006A01E0, `rand() % 5`) is drawn first and the next countdown (`ResetTwitchCountdown` 0x006AB8E0) second, from the same
/// stream: the twitch is the first draw's row and the countdown the second draw's. The twitch disables the look-at
/// (0x006AB8D7 `LookAt::Disable`).
#[test]
fn update_idle_twitch_draws_the_pick_before_the_countdown() {
    for mode in [GameMode::Explore, GameMode::Combat, GameMode::Gui] {
        let e = expire(mode);
        let mut stream = e.before;
        let pick = TWITCH_FIRST + (stream.crt_rand() % 5) as i32;
        assert_eq!(e.rows, [pick], "{mode:?}");
        assert!(e.look_at_disabled, "{mode:?}");
        assert_eq!(e.countdown, countdown_ms(e.base, stream.crt_rand(), 0), "{mode:?}");
    }
}

/// `UpdateIdleTwitch` 0x006AB848 (`PickPauseTwitchAnimation` 0x006A01E0 answering 0): in any other mode no twitch is
/// queued, the look-at is left (0x006AB8D3 not reached) and the pick draws nothing, so the countdown takes the stream's
/// first draw.
#[test]
fn update_idle_twitch_draws_no_pick_outside_its_modes() {
    for mode in [GameMode::Dialog, GameMode::Cutscene, GameMode::Dead] {
        let e = expire(mode);
        let mut stream = e.before;
        assert!(e.rows.is_empty(), "{mode:?}");
        assert!(!e.look_at_disabled, "{mode:?}");
        assert_eq!(e.countdown, countdown_ms(e.base, stream.crt_rand(), 0), "{mode:?}");
    }
}

/// `UpdateIdleTwitch` 0x006AB71F: the twitch needs the playing animation (`GetPlayingAnimation` 0x006956B0, the row
/// `SetCurrentAnimation` recorded) to be the pause, row 1. The movement controller's own row (0, while a creature moves) or a
/// death's row is not, so neither twitches, with no test of moving or dead of its own.
#[test]
fn update_idle_twitch_0x006ab6e0_needs_the_recorded_pause() {
    /// Fixture: a death row the creature last played.
    const DEATH_ROW: i32 = 250;
    for playing in [None, Some(0), Some(DEATH_ROW)] {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, [0.0; 3]);
        let party = Party {
            controlled: w.hero(),
            mode: GameMode::Explore,
        };
        let frame = Frame {
            elapsed_ms: 1,
            playing,
            combat_trees: false,
            command_ended: false,
        };
        let mut countdown = Some(0);
        update(&mut w, c, &party, &frame, &mut countdown, &NoTables);
        assert!(w.get(c).unwrap().commands.is_empty(), "{playing:?}");
        assert_eq!(countdown, Some(0), "{playing:?}: the countdown waits");
    }
}
