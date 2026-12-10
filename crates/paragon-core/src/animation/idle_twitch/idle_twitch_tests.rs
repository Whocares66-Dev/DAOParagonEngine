//! The idle twitch's contracts (`CCCreature::UpdateIdleTwitch` 0x006AB6E0): which twitch an expired countdown plays and
//! how the C runtime's `rand()` stream is drawn for it, which later draws of the same stream depend on.

use crate::animation::idle_twitch::{Frame, Party, TWITCH_FIRST, base_ms, countdown_ms, run as update};
use crate::math::Vec3;
use crate::random::Randoms;
use crate::tables::GLOBAL_VALUE_COLUMN;
use crate::test_support::{creature, world};
use crate::{game::commands::PLAY_ANIMATION, gui::GameMode};

/// globals.gda's rows 12 to 15, the idle waits, in its Value column (0x3FC13DE1): the shipped 12000, 6000,
/// 10000, 5000.
fn no_tables() -> crate::test_support::TableRows {
    crate::test_support::TableRows::default()
        .float_hashed(crate::TABLE_GLOBAL, GLOBAL_VALUE_COLUMN, 12, 12_000.0)
        .float_hashed(crate::TABLE_GLOBAL, GLOBAL_VALUE_COLUMN, 13, 6_000.0)
        .float_hashed(crate::TABLE_GLOBAL, GLOBAL_VALUE_COLUMN, 14, 10_000.0)
        .float_hashed(crate::TABLE_GLOBAL, GLOBAL_VALUE_COLUMN, 15, 5_000.0)
}

/// What one expired countdown did: the rows it queued, the countdown after, the stream as it was before, and the
/// row the countdown is taken from (the creature is no party member; `hostile` its hostility to the controlled
/// creature).
struct Expired {
    rows: Vec<i32>,
    countdown: i32,
    look_at_disabled: bool,
    before: Randoms,
    base: i32,
    world: crate::world::World,
    creature: u32,
}

/// A creature in its pause, idle, its countdown run out, the hero beside it; the twitch's update run once in
/// `mode`. It passes every test before the twitch as the exe has them: not in the combat state (0x006AB70F), the
/// pause playing (0x006AB71F), no current command (0x006AB738), below AI level 2 (0x006AB747) with the party there
/// (0x006AB752) and a member within 50 m (0x006AB77E), the countdown out (0x006AB799), no blend-tree ability
/// (0x006AB7B8), the weapons as the template has them (0x006AB7C9) and sheathed (0x006AB7DC), the combat trees off
/// (0x006AB7EA).
fn expire(mode: GameMode) -> Expired {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let hero = w.hero();
    let party = Party { controlled: hero, mode };
    let frame = Frame {
        elapsed_ms: 1,
        playing: Some(crate::game::performing::PAUSE_ROW),
        combat_trees: false,
        command_ended: false,
    };
    let base = base_ms(&no_tables(), mode, false, crate::game::combat::hostile_to(&w, c, hero));
    let before = *w.random();
    let mut countdown = Some(0);
    update(&mut w, c, party, &frame, &mut countdown, &no_tables());
    let rows = w
        .orders(c)
        .unwrap()
        .commands
        .iter()
        .filter(|q| q.kind == PLAY_ANIMATION)
        .map(|q| q.ints[0])
        .collect();
    Expired {
        rows,
        countdown: countdown.unwrap(),
        look_at_disabled: crate::test_support::look_at_switches(&w, c).contains(&false),
        before,
        base,
        world: w,
        creature: c,
    }
}

/// The twitch's `LookAt::Disable` (0x006AB8D7) and `CCCreature::SetAnimationPaused`'s (0x0069F590: `Disable` at
/// 0x0069F5AC, `LookAt::Enable` 0x006CAB00 at 0x0069F5B6) act on the same look-at, each at its call: a resume after
/// a twitch's disable leaves the look-at enabled.
#[test]
fn update_idle_twitch_disable_and_set_animation_paused_0x0069f590_keep_their_order() {
    let mut e = expire(GameMode::Explore);
    let c = e.creature;
    assert_eq!(crate::test_support::look_at_switches(&e.world, c), [false]);
    crate::world::creature::setters::set_animation_paused(&mut e.world, c, false);
    assert_eq!(crate::test_support::look_at_switches(&e.world, c), [false, true]);
}

/// `UpdateIdleTwitch` 0x006AB83F: in the explore, combat and GUI modes the twitch's pick
/// (`PickPauseTwitchAnimation` 0x006A01E0, `rand() % 5`) is drawn first and the next countdown
/// (`ResetTwitchCountdown` 0x006AB8E0) second, from the same stream: the twitch is the first draw's row and the
/// countdown the second draw's. The twitch disables the look-at (0x006AB8D7 `LookAt::Disable`).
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

/// `UpdateIdleTwitch` 0x006AB848 (`PickPauseTwitchAnimation` 0x006A01E0 answering 0): in any other mode no twitch
/// is queued, the look-at is left (0x006AB8D3 not reached) and the pick draws nothing, so the countdown takes the
/// stream's first draw.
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
/// `SetCurrentAnimation` recorded) to be the pause, row 1. The movement controller's own row (0, while a creature
/// moves) or a death's row is not, so neither twitches, with no test of moving or dead of its own.
#[test]
fn update_idle_twitch_0x006ab6e0_needs_the_recorded_pause() {
    /// Fixture: a death row the creature last played.
    const DEATH_ROW: i32 = 250;
    for playing in [None, Some(0), Some(DEATH_ROW)] {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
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
        update(&mut w, c, party, &frame, &mut countdown, &no_tables());
        assert!(w.orders(c).unwrap().commands.is_empty(), "{playing:?}");
        assert_eq!(countdown, Some(0), "{playing:?}: the countdown waits");
    }
}

/// The countdown's first roll (`CCCreature::OnCreated` 0x006C2010), a creature with no countdown yet, its pause not
/// playing (so nothing after the roll draws): what the roll gave, the stream before and after.
fn first_roll(hostile: bool) -> (i32, Randoms, Randoms) {
    let (mut w, area) = world();
    let hero = w.hero();
    w.standing_mut(hero).unwrap().allegiance.group = 0;
    let c = creature(&mut w, area, 1, Vec3::ZERO);
    w.standing_mut(c)
        .unwrap()
        .allegiance
        .set_reaction_override(i32::from(hostile));
    assert_eq!(crate::game::combat::hostile_to(&w, c, hero), hostile);
    let party = Party {
        controlled: hero,
        mode: GameMode::Explore,
    };
    let frame = Frame {
        elapsed_ms: 0,
        playing: None,
        combat_trees: false,
        command_ended: false,
    };
    let before = *w.random();
    let mut countdown = None;
    update(&mut w, c, party, &frame, &mut countdown, &no_tables());
    (countdown.unwrap(), before, *w.random())
}

/// 0x006C20E9-0x006C2118: one not hostile to the controlled creature starts from `rand() % 5000`, the stream's
/// first draw, and the countdown's own draw (`ResetTwitchCountdown` 0x006A59D0) is the second.
#[test]
fn on_created_0x006c2010_a_friendly_offset_is_the_first_draw_mod_5000() {
    let (countdown, before, after) = first_roll(false);
    let mut stream = before;
    let offset = crate::animation::idle_twitch::load_offset_ms(&no_tables(), false, stream.crt_rand());
    assert!((0..5000).contains(&offset));
    let base = base_ms(&no_tables(), GameMode::Explore, false, false);
    assert_eq!(countdown, countdown_ms(base, stream.crt_rand(), offset));
    assert_eq!(after, stream, "two draws");
}

/// 0x006C20F9-0x006C2118: a hostile starts from minus its row 13 value (`GetGlobalFloat(13, Value, 0.0)` truncated,
/// NEG at 0x006C2113) with no `rand()` of its own: the countdown's draw is the stream's first, and only one is
/// taken.
#[test]
fn on_created_0x006c2010_a_hostile_offset_draws_nothing() {
    let (countdown, before, after) = first_roll(true);
    let mut stream = before;
    let base = base_ms(&no_tables(), GameMode::Explore, false, true);
    assert_eq!(
        crate::animation::idle_twitch::load_offset_ms(&no_tables(), true, 12_345),
        -base
    );
    assert_eq!(countdown, countdown_ms(base, stream.crt_rand(), -base));
    assert_eq!(after, stream, "one draw");
    assert!((0..base / 2).contains(&countdown));
}

/// [`no_tables`]'s globals, with every ability given a non-empty abi_base `BlendTree`.
fn blend_trees() -> crate::test_support::TableRows {
    no_tables().text(
        crate::animation::idle_twitch::ABILITIES_TABLE,
        "BlendTree",
        crate::test_support::ANY,
        "tree",
    )
}

/// One pass of the twitch: a creature beside the hero, set up by `setup`, its pause playing, in the explore mode;
/// what the pass left.
struct Pass {
    world: crate::world::World,
    creature: u32,
    countdown: Option<i32>,
    before: Randoms,
    base: i32,
}

fn pass(
    at: Vec3,
    countdown: i32,
    elapsed_ms: i32,
    combat_trees: bool,
    data: &dyn crate::world::game::Data,
    setup: impl FnOnce(&mut crate::world::World, u32),
) -> Pass {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, at);
    setup(&mut w, c);
    let hero = w.hero();
    let party = Party {
        controlled: hero,
        mode: GameMode::Explore,
    };
    let frame = Frame {
        elapsed_ms,
        playing: Some(crate::game::performing::PAUSE_ROW),
        combat_trees,
        command_ended: false,
    };
    let base = base_ms(
        &no_tables(),
        GameMode::Explore,
        false,
        crate::game::combat::hostile_to(&w, c, hero),
    );
    let before = *w.random();
    let mut countdown = Some(countdown);
    update(&mut w, c, party, &frame, &mut countdown, data);
    Pass {
        world: w,
        creature: c,
        countdown,
        before,
        base,
    }
}

impl Pass {
    fn queued(&self) -> Vec<crate::game::commands::CommandData> {
        self.world
            .orders(self.creature)
            .unwrap()
            .commands
            .iter()
            .cloned()
            .collect()
    }
    /// The countdown rolled again with initial 0 from the stream's first draw (no pick drawn before it).
    fn rerolled_first(&self) -> i32 {
        let mut stream = self.before;
        countdown_ms(self.base, stream.crt_rand(), 0)
    }
}

/// 0x006AB70F: a creature in the combat state (`IsInCombat` 0x006A2580, the combat data's state 1) neither twitches
/// nor runs its countdown down.
#[test]
fn update_idle_twitch_skips_a_creature_in_combat() {
    let p = pass(Vec3::ZERO, 0, 100, false, &no_tables(), |w, c| {
        w.creature_data_mut(c)
            .combat
            .set_state(crate::game::combat::combat_data::CombatState::InCombat);
    });
    assert!(p.queued().is_empty());
    assert_eq!(p.countdown, Some(0));
    assert!(crate::test_support::look_at_switches(&p.world, p.creature).is_empty());
}

/// 0x006AB738: a creature with a current command (`GetCurrentCommandType` 0x0073C600 not 0) neither twitches nor
/// runs its countdown down.
#[test]
fn update_idle_twitch_skips_a_creature_with_a_command() {
    let p = pass(Vec3::ZERO, 0, 100, false, &no_tables(), |w, c| {
        w.orders_mut(c).unwrap().current = Some(crate::game::commands::CommandData {
            kind: crate::game::commands::WAIT,
            ..Default::default()
        });
    });
    assert_eq!(p.queued().len(), 0);
    assert_eq!(p.countdown, Some(0));
    assert_eq!(
        p.world.orders(p.creature).unwrap().current.as_ref().map(|c| c.kind),
        Some(crate::game::commands::WAIT)
    );
}

/// 0x006AB744-0x006AB77E: below AI level 2 a creature needs a party member strictly within 50 m on the ground
/// (squared 2500.0, 0x00B0FC58); without one its countdown waits. At AI level 2 the search is skipped, and it
/// twitches anyway.
#[test]
fn update_idle_twitch_below_ai_level_2_needs_a_member_within_50_m() {
    let far = Vec3::new(50.0, 0.0, 0.0);
    for level in [-1, 0, 1] {
        let p = pass(far, 0, 100, false, &no_tables(), |w, c| {
            w.activity_mut(c).unwrap().ai_level.level = level;
        });
        assert!(p.queued().is_empty(), "{level}");
        assert_eq!(p.countdown, Some(0), "{level}");
    }
    // Just within: 49.9 m on the ground, whatever the height.
    let near = pass(Vec3::new(49.9, 0.0, 30.0), 0, 100, false, &no_tables(), |w, c| {
        w.activity_mut(c).unwrap().ai_level.level = 1;
    });
    assert_eq!(near.queued().len(), 1);
    let always = pass(far, 0, 100, false, &no_tables(), |w, c| {
        w.activity_mut(c).unwrap().ai_level.level = 2;
    });
    assert_eq!(always.queued().len(), 1);
}

/// 0x006AB784-0x006AB799: the frame's milliseconds come off the countdown; while it stays above 0 nothing is queued
/// and nothing is drawn. At exactly 0 it has run out.
#[test]
fn update_idle_twitch_runs_the_countdown_down_by_the_frame() {
    let p = pass(Vec3::ZERO, 500, 200, false, &no_tables(), |_, _| {});
    assert_eq!(p.countdown, Some(300));
    assert!(p.queued().is_empty());
    assert_eq!(*p.world.random(), p.before);
    let out = pass(Vec3::ZERO, 200, 200, false, &no_tables(), |_, _| {});
    assert_eq!(out.queued().len(), 1);
    assert!(out.countdown.unwrap() > 0);
}

/// 0x006AB7B8: an active ability with a blend tree (`HasActiveBlendTreeAbility` 0x0071A530) stops the twitch and
/// the weapons' recheck; the countdown is still rolled again (0x006AB8E0), from the stream's first draw.
#[test]
fn update_idle_twitch_a_blend_tree_ability_queues_nothing_and_rerolls() {
    let p = pass(Vec3::ZERO, 0, 100, false, &blend_trees(), |w, c| {
        w.creature_data_mut(c).modal = vec![7];
        // A template drawn and the weapons sheathed: a recheck would queue a Sheathing.
        w.creature_data_mut(c).combat.set_keeps_weapons_drawn(true);
    });
    assert!(p.queued().is_empty());
    assert!(crate::test_support::look_at_switches(&p.world, p.creature).is_empty());
    assert_eq!(p.countdown, Some(p.rerolled_first()));
}

/// 0x006AB7C9: weapons not as the template has them get `RecheckWeaponsDrawn(0, 0)`'s Sheathing (int 0 1, a draw,
/// for a drawn template) and no twitch; the countdown is rolled again.
#[test]
fn update_idle_twitch_a_recheck_queues_the_sheathing_instead_of_a_twitch() {
    let p = pass(Vec3::ZERO, 0, 100, false, &no_tables(), |w, c| {
        w.creature_data_mut(c).combat.set_keeps_weapons_drawn(true);
    });
    let q = p.queued();
    assert_eq!(
        q.iter().map(|c| c.kind).collect::<Vec<_>>(),
        [crate::game::commands::SHEATHING]
    );
    assert_eq!(q[0].ints[0], 1);
    assert!(crate::test_support::look_at_switches(&p.world, p.creature).is_empty());
    assert_eq!(p.countdown, Some(p.rerolled_first()));
}

/// 0x006AB7DC: a creature with its weapons drawn (`WeaponsDrawn` 0x007C34C0), as its template has them, queues
/// nothing; the countdown is rolled again.
#[test]
fn update_idle_twitch_a_drawn_weapon_queues_nothing() {
    let p = pass(Vec3::ZERO, 0, 100, false, &no_tables(), |w, c| {
        w.creature_data_mut(c).combat.set_keeps_weapons_drawn(true);
        w.creature_data_mut(c)
            .combat
            .set_weapons_drawn(true, crate::game::combat::combat_data::DrawnHand::Both);
    });
    assert!(p.queued().is_empty());
    assert!(crate::test_support::look_at_switches(&p.world, p.creature).is_empty());
    assert_eq!(p.countdown, Some(p.rerolled_first()));
}

/// 0x006AB7E2-0x006AB8C5: with the combat trees on, the silent PlayAnimation 111 with flag 3 is queued first, then
/// the twitch: its row, nLoops -1, play next, the 400 ms lead, interruptible (flag 7), silent.
#[test]
fn update_idle_twitch_queues_the_unarmed_exit_then_the_twitch() {
    let p = pass(Vec3::ZERO, 0, 100, true, &no_tables(), |_, _| {});
    let q = p.queued();
    assert_eq!(q.len(), 2);
    assert_eq!(q[0].kind, PLAY_ANIMATION);
    assert_eq!(q[0].ints[0], crate::animation::idle_twitch::UNARMED_EXIT);
    assert!(q[0].flag(3));
    assert!(q[0].silent);
    let mut stream = p.before;
    let row = TWITCH_FIRST + (stream.crt_rand() % 5) as i32;
    assert_eq!(q[1].kind, PLAY_ANIMATION);
    assert_eq!(q[1].ints[0], row);
    assert_eq!(q[1].ints[1], -1);
    assert_eq!(q[1].ints[2], 1);
    assert_eq!(q[1].ints[5], 400);
    assert!(q[1].flag(crate::game::commands::queue::PLAY_INTERRUPTIBLE_FLAG));
    assert!(q[1].silent);
    assert_eq!(crate::test_support::look_at_switches(&p.world, p.creature), [false]);
    assert_eq!(p.countdown, Some(countdown_ms(p.base, stream.crt_rand(), 0)));
    // With the combat trees off, the twitch alone.
    let alone = pass(Vec3::ZERO, 0, 100, false, &no_tables(), |_, _| {});
    assert_eq!(alone.queued().iter().map(|c| c.ints[0]).collect::<Vec<_>>(), [row]);
}
