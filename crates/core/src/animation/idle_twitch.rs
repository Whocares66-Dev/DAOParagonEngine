//! The idle twitch: a creature that stands in its pause with nothing to do now and then shifts its weight, scratches,
//! looks about. It is a countdown on the creature that runs down while it stands idle, near the party, and queues one
//! of the five twitch rows as a PlayAnimation command when it runs out.
//!
//! What this holds: each creature's countdown, [`TwitchCountdown`] (`CCCreature+0x7E0`), a component of the creature's
//! entity from its first roll.
//!
//! What happens, in order, at a creature's twitch pass ([`update`]; `CCCreature::UpdateIdleTwitch` 0x006AB6E0):
//! 1. A countdown is rolled where the creature has none yet (its load's) and where a command of it ended since.
//! 2. Out of combat, in the pause (row 1) with no command, and near the party (or at AI level 2 and up), the countdown
//!    runs down by the time since the creature's last update.
//! 3. Run out, it queues the twitch (and first the unarmed exit while the combat trees are on), unless a blend-tree
//!    ability is on or the weapons need drawing or are drawn, turns the look-at back to neutral, and is rolled again.
//!
//! The countdown, as `CCCreature::ResetTwitchCountdown` (0x006A59D0) sets it (DAOLib dev/ANIMATION.md 1.2):
//!
//! The countdown (+0x7E0, milliseconds) is `v + rand() % ftol(v * 0.5) + initial`, `v` a `globals.gda` row's `Value`:
//! the GUI game mode's row 15 (`IDLE_TIME_GUI_MS`) whoever the creature is, else a party member's row 12, a creature
//! hostile to the controlled one's row 13 and any other's row 14. It is set at the creature's load
//! (`CCCreature::OnCreated`, 0x006C2118, with [`load_offset_ms`]), at every command's end (`EndShared` 0x00746900,
//! initial 0) and when it has run out (`CCCreature::UpdateIdleTwitch` 0x006AB6E0 at 0x006AB8E0, initial 0, on every
//! path out of the expired countdown).

use crate::game::commands::{CommandData, PLAY_ANIMATION};
use crate::gui::GameMode;
use crate::random::Randoms;
use crate::world::World;
use crate::world::game::Data;

/// A creature's idle twitch countdown, milliseconds (`CCCreature+0x7E0`): rolled at its first twitch pass and at every
/// command's end, run down while it stands idle ([`update`]). A component of the creature's entity from its first roll;
/// none before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::component::Component)]
pub struct TwitchCountdown(pub i32);

/// A creature one of whose commands ended since its last twitch pass (`EndShared` 0x00746900 calls
/// `ResetTwitchCountdown` 0x006A59D0 at 0x00746A90): its next pass rolls the countdown again first
/// ([`Frame::command_ended`]). The exe rolls it inside the end; the roll reads the tables (the countdown's base) that
/// the end's world does not hold, so the pass does it. A marker of the creature's entity until that pass takes it
/// ([`World::take_twitch_reset`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, bevy_ecs::component::Component)]
pub struct TwitchReset;

impl World {
    /// A command of the object of id `id` ended: its next twitch pass rolls the countdown again ([`TwitchReset`]);
    /// nothing for an id naming no object.
    pub(crate) fn reset_twitch(&mut self, id: u32) {
        self.insert_part(id, TwitchReset);
    }

    /// Whether the next twitch pass of the object of id `id` rolls its countdown again ([`TwitchReset`]).
    pub fn twitch_reset_due(&self, id: u32) -> bool {
        self.part::<TwitchReset>(id).is_some()
    }

    /// Whether the next twitch pass rolls the countdown again ([`TwitchReset`]), taken by the pass.
    pub fn take_twitch_reset(&mut self, id: u32) -> bool {
        self.remove_part::<TwitchReset>(id).is_some()
    }

    /// The idle twitch countdown of the object of id `id`; none before its first roll and for an id naming no object.
    pub fn twitch_countdown(&self, id: u32) -> Option<&TwitchCountdown> {
        self.part(id)
    }

    /// The idle twitch countdown of the object of id `id` set to `ms`, made where it had none; nothing for an id naming
    /// no object.
    pub fn insert_twitch_countdown(&mut self, id: u32, ms: i32) {
        if let Some(countdown) = self.made_part(id, || TwitchCountdown(ms)) {
            countdown.0 = ms;
        }
    }
}

/// The `Value` column of `globals.gda` (the hash `CRules::GetGlobalFloat` is given at 0x006A5A42) and the rows of
/// `IDLE_TIME_PARTY_MEMBERS_MS`, `IDLE_TIME_HOSTILES_MS`, `IDLE_TIME_FRIENDLIES_MS` and `IDLE_TIME_GUI_MS`.
const VALUE_COLUMN: i32 = 0x3FC1_3DE1;
const PARTY_ROW: i32 = 12;
const HOSTILE_ROW: i32 = 13;
const FRIENDLY_ROW: i32 = 14;
const GUI_ROW: i32 = 15;

/// A row's value as the exe reads it: `GetGlobalFloat(row, Value, 0.0)` truncated to an int.
fn row_ms(data: &dyn Data, row: i32) -> i32 {
    crate::global_float(Some(data), row, VALUE_COLUMN, 0.0) as i32
}

/// The row's value the countdown starts from: mode 3 (GUI) first, then party membership, then hostility to the
/// controlled creature (0x006A5A02 to 0x006A5A77).
pub fn base_ms(data: &dyn Data, mode: GameMode, in_party: bool, hostile_to_controlled: bool) -> i32 {
    row_ms(
        data,
        if mode == GameMode::Gui {
            GUI_ROW
        } else if in_party {
            PARTY_ROW
        } else if hostile_to_controlled {
            HOSTILE_ROW
        } else {
            FRIENDLY_ROW
        },
    )
}

/// `v + rand() % ftol(v * 0.5) + initial`; a row that is not above 0 gives `initial` alone. `rand` is the draw.
pub fn countdown_ms(base: i32, rand: u32, initial: i32) -> i32 {
    let spread = (base as f32 * 0.5) as i32;
    if base > 0 && spread > 0 {
        base + (rand % spread as u32) as i32 + initial
    } else {
        initial + base.max(0)
    }
}

/// The `initial` of a creature's load (`CCCreature::OnCreated` 0x006C2010, at 0x006C2118; its other parts are
/// [`crate::world::creature::model_loaded::on_created`]'s): `rand() % 5000` for one not hostile to the controlled
/// creature, so the friendlies of an area do not twitch together; the hostile row's value, negated (-6000), for a
/// hostile, so a spawned hostile twitches within 0 to 3 s.
pub fn load_offset_ms(data: &dyn Data, hostile_to_controlled: bool, rand: u32) -> i32 {
    if hostile_to_controlled {
        -row_ms(data, HOSTILE_ROW)
    } else {
        (rand % 5000) as i32
    }
}

/// abi_base, the abilities' table (`CRules::GetString(1, ...)`, 0x0071A530).
pub const ABILITIES_TABLE: i32 = 1;

/// The first twitch row, anim_base 640 (`pausetwitch_v1`); the pick adds `rand() % 5` (`PickPauseTwitchAnimation`,
/// 0x006A01E0).
pub const TWITCH_FIRST: i32 = 640;
/// anim_base 111 `unarmed_exit`, queued before a twitch while the combat trees are on (0x006AB7EC).
pub const UNARMED_EXIT: i32 = 111;

/// Whether any of a creature's active modal abilities has an abi_base `BlendTree` (hash 0x70F463FA) that is not empty
/// (`CCreatureStats::HasActiveBlendTreeAbility`, 0x0071A530, over the stats' modal list at +0xF8): such a creature does
/// not twitch, as its blend tree is on. `blend_tree` reads the column of an ability.
pub fn has_blend_tree_ability(modal: &[i32], blend_tree: impl Fn(i32) -> Option<String>) -> bool {
    modal.iter().any(|&a| blend_tree(a).is_some_and(|t| !t.is_empty()))
}

/// Whether `PickPauseTwitchAnimation` (0x006A01E0) gives a twitch: in the explore, combat and GUI modes, 0 (none) in
/// any other.
pub fn picks_twitch(mode: GameMode) -> bool {
    matches!(mode, GameMode::Explore | GameMode::Combat | GameMode::Gui)
}

/// What an expired countdown queues for a creature that passes `UpdateIdleTwitch`'s tests (0x006AB7E2 to 0x006AB8C5),
/// at the back of its queue, in order:
/// - while the combat trees are on (the mover's byte +0xF9, creature +0xB29, which `SetCombatTrees` sets through
///   `MovementController::SetCombatSpeed` 0xA631D0), a PlayAnimation 111 `unarmed_exit` with flag 3 set;
/// - the twitch `row`, `pick_pause_twitch`'s, where it is not 0 (0x006AB848): a PlayAnimation with int 2 (nLoops) -1,
///   int 5 (the lead) 400 ms, flag 4 (play next) and flag 7 (interruptible) set. Here the commands' ints are
///   [animation, nLoops, play next, blend in, next, lead] (`PlayingAnimation::new`).
pub fn queued_commands(combat_trees: bool, row: i32) -> Vec<CommandData> {
    let mut queued = Vec::new();
    if combat_trees {
        let mut flags = vec![false; 4];
        flags[3] = true;
        queued.push(CommandData {
            kind: PLAY_ANIMATION,
            ints: vec![UNARMED_EXIT],
            flags,
            // `QueueNewCommand`'s last argument 0 (`PUSH 0x0` before 0x006AB838): its end sends no COMMAND_COMPLETE.
            silent: true,
            ..CommandData::default()
        });
    }
    if row != 0 {
        let mut flags = vec![false; 8];
        flags[crate::game::commands::queue::PLAY_INTERRUPTIBLE_FLAG] = true;
        queued.push(CommandData {
            kind: PLAY_ANIMATION,
            // `UpdateIdleTwitch` 0x006AB6E0 (0x006AB866-0x006AB8C5): int 2 -1, int 5 400.
            ints: vec![row, -1, 1, 1, 0, 400],
            flags,
            // `QueueNewCommand`'s last argument 0 (`PUSH 0x0` before 0x006AB8C5): its end sends no COMMAND_COMPLETE.
            silent: true,
            ..CommandData::default()
        });
    }
    queued
}

/// `PickPauseTwitchAnimation` (0x006A01E0): in the explore, combat and GUI modes (0, 1 and 3) row 640 + `rand() % 5`,
/// the C runtime's draw taken only then; 0 in any other mode, with no draw.
pub fn pick_pause_twitch_animation(mode: GameMode, random: &mut crate::random::Randoms) -> i32 {
    if picks_twitch(mode) {
        // 0x006A01E0: `rand() % 5 + 0x280`.
        TWITCH_FIRST + (random.crt_rand() % 5) as i32
    } else {
        0
    }
}

/// What the host knows of one creature's frame for [`update`]: the milliseconds since its last pass, its playing
/// animation (`GetPlayingAnimation` 0x006956B0, the row `SetCurrentAnimation` 0x00A5FCC0 recorded: the movement
/// controller's 0 while it moves, a death's row once dead), whether its combat trees are on, whether a command of it
/// ended since the last pass ([`TwitchReset`]). Which of its two calls this is (the ambient branch's or the statue
/// block's) is the turn's (`crate::world_update::Turn`), not the twitch's.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub elapsed_ms: i32,
    pub playing: Option<i32>,
    pub combat_trees: bool,
    pub command_ended: bool,
}

/// The controlled creature and the game mode, which every creature's twitch reads. The party's members are read from
/// the world where the twitch asks for them (0x006AB749), not per creature beforehand.
#[derive(Clone, Copy, Debug)]
pub struct Party {
    pub controlled: u32,
    pub mode: GameMode,
}

/// The AI level from which a creature twitches with no party member near (`CMP EAX, 0x2` at 0x006AB744, `JGE` past the
/// search).
const TWITCH_ALWAYS_LEVEL: i32 = 2;

/// The squared range the twitch asks `CCParty::FindMemberWithinRange2D` for: the float 2500.0 at 0x00B0FC58 (loaded at
/// 0x006AB758), 50 m.
const TWITCH_RANGE_SQUARED: f32 = 2500.0;

/// The engine's idle twitch (lib-agent-2, animidle 1.2: `CCCreature::UpdateIdleTwitch`, 0x006AB6E0): a creature out of
/// combat, in its pause (base animation row 1) with no current command, plays one of the twitches when its countdown
/// has run out.
///
/// The tests are the exe's, in its order (0x006AB708 to 0x006AB793): not in the combat state (0x006A2580), the pause
/// the base animation (0x006956B0 == 1), no current command (0x0073C600), and below AI level 2 a party member within 50
/// m on the ground (0x006AB749: 0x00630120, squared 2500); the countdown ([`countdown_ms`], `ResetTwitchCountdown`
/// 0x006A59D0) then runs down by the frame's time, so what it keeps while the creature is busy is not lost. It is
/// called only where the creature's turn calls it
/// ([`crate::world_update::Turn::twitch_in_ambient`](crate::frame::Turn::twitch_in_ambient),
/// [`crate::world_update::Turn::twitch_in_statue_block`](crate::frame::Turn::twitch_in_statue_block)), and tests none
/// of the update's own conditions. `elapsed_ms` is the update's `ObjectTimer` milliseconds, all the time since its last
/// update.
///
/// The countdown is rolled at the creature's load (`OnCreated` 0x006C2118, its initial offset), at every command's end
/// (`EndShared`, [`TwitchReset`]) and when it runs out, whatever else happens then (0x006AB8DC). When it runs out and
/// the creature has no active ability with a blend tree (0x0071A530), the weapons are first brought to the area's
/// WeaponsDrawn (0x006A8580(0, 0), read 2026-10-23: a Sheathing queued at the back, a draw (int 0 = 1) where
/// WeaponsDrawn says so, else the toggle (2), with no delay, and no twitch follows); a creature with a weapon drawn
/// (0x007C34C0) stays; else the commands [`queued_commands`] gives are queued at the back, a PlayAnimation 111 while
/// the combat trees are on and the twitch itself, which then runs as any PlayAnimation does. `rand()` is the C
/// runtime's (`Randoms::crt_rand`), a stream of its own.
pub fn update(world: &mut World, object: u32, party: &Party, frame: &Frame, data: &dyn Data) {
    let mut countdown = world.twitch_countdown(object).map(|c| c.0);
    run(world, object, *party, frame, &mut countdown, data);
    if let Some(left) = countdown {
        world.insert_twitch_countdown(object, left);
    }
}

/// [`update`] over the creature's countdown (`CCCreature` +0x7E0, milliseconds; none before the load's roll).
fn run(world: &mut World, object: u32, party: Party, frame: &Frame, countdown: &mut Option<i32>, data: &dyn Data) {
    // The countdown's base (`ResetTwitchCountdown` 0x006A59D0): the mode, the party membership and the hostility to the
    // controlled creature, read where a countdown is rolled.
    let base = |world: &World| {
        let hostile = crate::game::combat::hostile_to(world, object, party.controlled);
        (
            base_ms(
                data,
                party.mode,
                crate::game::party::membership::in_party(world, object),
                hostile,
            ),
            hostile,
        )
    };
    // Set at the creature's load (OnCreated: the load's offset) and at a command's end (initial 0).
    if countdown.is_none() {
        let (base, hostile) = base(world);
        // `rand()` is drawn for one not hostile alone (0x006C20E9); a hostile's offset is its row's (0x006C20F9).
        *countdown = Some(initial_countdown(data, base, hostile, world.random_mut()).0);
    }
    if frame.command_ended {
        let (base, _) = base(world);
        *countdown = Some(reset_countdown(base, world.random_mut()).0);
    }
    if world.get(object).is_none() {
        return;
    }
    // The tests in the exe's order, each returning (0x006AB708 to 0x006AB793): out of combat by the combat state
    // (0x006A2580), not by the stance (a drawn creature keeps the combat trees); the pause the base animation; no
    // command.
    if !can_tick_countdown(world.creature(object), world.orders(object), frame.playing) {
        return;
    }
    // Below AI level 2, a party member within 50 m on the ground (`CCParty::FindMemberWithinRange2D` 0x00630120, CALL
    // at 0x006AB777): the party's list is read here, the one place the twitch needs it.
    let Some(at) = world.place(object).map(|p| p.position) else {
        return;
    };
    let near = crate::ai::ai_level::ai_level(world, object) >= TWITCH_ALWAYS_LEVEL
        || crate::game::creature_update::member_within_range_2d(world, at, TWITCH_RANGE_SQUARED).is_some(); // CALL 0x006AB777
    if !near {
        return;
    }
    let mut clock = TwitchCountdown(countdown.unwrap_or(0));
    let expired = tick_countdown(&mut clock, frame.elapsed_ms);
    *countdown = Some(clock.0);
    if !expired {
        return;
    }
    let Some(o) = world.creature(object) else { return };
    let drawn = o.combat.weapons_drawn();
    let blend_tree = has_blend_tree_ability(&o.modal, |a| data.m2da_string(ABILITIES_TABLE, "BlendTree", a, ""));
    // 0x006AB7B8 no blend-tree ability; 0x006AB7C9 `0x006A8580(0, 0)`, the weapons brought back to the template's state
    // (the twitch waits for the next countdown); 0x006AB7DC no weapon drawn. Then the queuing, the twitch's pick drawn
    // after the 111 is queued and before the reload (0x006AB83F).
    if !blend_tree
        && crate::world::creature::drawn_weapons::recheck_weapons_drawn(world, object, false)
            == crate::world::creature::drawn_weapons::Recheck::Same
        && !drawn
    {
        let row = pick_pause_twitch_animation(party.mode, world.random_mut());
        for command in queued_commands(frame.combat_trees, row) {
            world.add_command(object, command);
        }
        // A queued twitch disables the creature's look-at (0x006AB8CC `GetLookAt`, 0x006AB8D7 `LookAt::Disable`): it
        // goes back to neutral for the twitch. No twitch (0x006AB848), no disable.
        if row != 0
            && let Some(look) = world.look_at(object)
        {
            look.disable();
        }
    }
    // Every path out of the expired countdown reloads it last (0x006AB8E0), so its draw follows the pick's.
    let (base, _) = base(world);
    *countdown = Some(reset_countdown(base, world.random_mut()).0);
}

/// Roll the countdown at creature creation, including its initial load offset.
pub fn initial_countdown(data: &dyn Data, base: i32, hostile: bool, random: &mut Randoms) -> TwitchCountdown {
    let offset_draw = if hostile { 0 } else { random.crt_rand() };
    let offset = load_offset_ms(data, hostile, offset_draw);
    TwitchCountdown(countdown_ms(base, random.crt_rand(), offset))
}

/// Roll the countdown after a command ends or an idle twitch is attempted.
pub fn reset_countdown(base: i32, random: &mut Randoms) -> TwitchCountdown {
    TwitchCountdown(countdown_ms(base, random.crt_rand(), 0))
}

/// Whether the creature's combat, animation and orders let its idle countdown run.
/// The caller also checks range for creatures at low AI levels.
pub fn can_tick_countdown(
    creature: Option<&crate::game::combat::CreatureData>,
    orders: Option<&crate::game::commands::queue::Orders>,
    playing: Option<i32>,
) -> bool {
    !creature.is_some_and(|c| c.combat.is_in_combat())
        && playing == Some(crate::game::performing::PAUSE_ROW)
        && orders.is_some_and(|q| q.current.is_none() && q.commands.is_empty())
}

/// Advance the idle countdown by the creature's elapsed milliseconds and report whether it is due.
pub fn tick_countdown(countdown: &mut TwitchCountdown, elapsed_ms: i32) -> bool {
    countdown.0 -= elapsed_ms;
    countdown.0 <= 0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A globals.gda holding the shipped rows 12 to 15 (12000, 6000, 10000, 5000 ms) in its Value column.
    fn globals() -> crate::test_support::TableRows {
        crate::test_support::TableRows::default()
            .float_hashed(crate::TABLE_GLOBAL, VALUE_COLUMN, 12, 12_000.0)
            .float_hashed(crate::TABLE_GLOBAL, VALUE_COLUMN, 13, 6_000.0)
            .float_hashed(crate::TABLE_GLOBAL, VALUE_COLUMN, 14, 10_000.0)
            .float_hashed(crate::TABLE_GLOBAL, VALUE_COLUMN, 15, 5_000.0)
    }

    /// The wait is never shorter than its row and never longer than half again (0x006A59D0), for every kind of
    /// creature.
    #[test]
    fn a_countdown_is_its_row_plus_up_to_half_again() {
        for rand in [0, 1, 4_999, 32_767, u32::MAX] {
            for (mode, party, hostile) in [
                (GameMode::Explore, true, false),
                (GameMode::Explore, false, true),
                (GameMode::Combat, false, false),
                (GameMode::Gui, false, false),
            ] {
                let base = base_ms(&globals(), mode, party, hostile);
                let t = countdown_ms(base, rand, 0);
                assert!(t >= base && t < base + base / 2, "{mode:?} {party} {hostile}: {t}");
            }
        }
    }

    /// The GUI mode shortens everyone's wait, a party member's included; out of it a party member waits longest and a
    /// hostile shortest.
    #[test]
    fn the_gui_mode_overrides_who_the_creature_is() {
        assert_eq!(base_ms(&globals(), GameMode::Gui, true, false), 5_000);
        assert_eq!(base_ms(&globals(), GameMode::Gui, false, true), 5_000);
        assert!(
            base_ms(&globals(), GameMode::Explore, true, true) > base_ms(&globals(), GameMode::Explore, false, false)
        );
        assert!(
            base_ms(&globals(), GameMode::Explore, false, false) > base_ms(&globals(), GameMode::Explore, false, true)
        );
    }

    /// A hostile that has just loaded is due within 0 to 3 s (its first wait less its own row), a friendly later than a
    /// plain wait by up to 5 s, so the area's friendlies are staggered (0x006C2118).
    #[test]
    fn a_load_staggers_the_friendlies_and_hurries_the_hostiles() {
        let hostile = countdown_ms(6_000, 2_999, load_offset_ms(&globals(), true, 123));
        assert!((0..3_000).contains(&hostile), "{hostile}");
        let a = countdown_ms(10_000, 0, load_offset_ms(&globals(), false, 0));
        let b = countdown_ms(10_000, 0, load_offset_ms(&globals(), false, 4_999));
        assert_eq!(b - a, 4_999);
    }

    /// The BlendTree of ability 7 is "x.anb"; every other row's is empty (a test's own column).
    fn tree_on_seven(a: i32) -> String {
        if a == 7 { "x.anb".to_string() } else { String::new() }
    }

    /// An active ability whose BlendTree is not empty makes it true (the length's test 0x0071A5C7, AL = 1 at
    /// 0x0071A5E4), wherever it stands in the list (0x0071A575 to 0x0071A5D1); with every BlendTree empty the loop runs
    /// off the list's end, false (0x0071A5CE, 0x0071A5F9); with no active modal ability it is false without reading the
    /// table (0x0071A57D, 0x0071A58C); and an ability abi_base has no cell for (GetString 0x00A2CC40 returns 0, the
    /// string stays empty) has no blend tree, one after it that has a tree still counting.
    #[test]
    fn has_active_blend_tree_ability_finds_a_named_tree_anywhere_in_the_list() {
        let tree = |a: i32| if a == 9 { None } else { Some(tree_on_seven(a)) };
        let lists: [(&[i32], bool); 8] = [
            (&[7], true),
            (&[7, 3, 4], true),
            (&[3, 7, 4], true),
            (&[3, 4, 7], true),
            (&[3, 4, 5], false),
            (&[9], false),
            (&[9, 3], false),
            (&[9, 7], true),
        ];
        for (list, has) in lists {
            assert_eq!(has_blend_tree_ability(list, tree), has, "{list:?}");
        }
        assert!(!has_blend_tree_ability(&[], |_| panic!("no ability is read")));
    }

    /// The twitch is one of the five rows, a one-shot that gives way to a clear and ends once its play-next step
    /// starts; it is queued only in the modes that have one; and a creature still in its combat trees first plays the
    /// unarmed exit (0x006AB7E2 to 0x006AB8C5, 0x006A01E0).
    #[test]
    fn a_twitch_is_queued_in_its_modes_after_the_unarmed_exit_where_the_combat_trees_are_on() {
        let mut random = crate::random::Randoms::default();
        for _ in 0..40 {
            let q = queued_commands(false, pick_pause_twitch_animation(GameMode::Explore, &mut random));
            assert_eq!(q.len(), 1);
            assert!((640..645).contains(&q[0].ints[0]));
            assert!(q[0].flag(crate::game::commands::queue::PLAY_INTERRUPTIBLE_FLAG));
            assert_eq!(q[0].ints[1], -1);
        }
        let q = queued_commands(true, TWITCH_FIRST + 3);
        assert_eq!(q.iter().map(|c| c.ints[0]).collect::<Vec<_>>(), [UNARMED_EXIT, 643]);
        for mode in [GameMode::Dead, GameMode::Dialog, GameMode::Cutscene, GameMode::Invalid] {
            assert!(queued_commands(false, pick_pause_twitch_animation(mode, &mut random)).is_empty());
        }
    }

    /// A row at 0 or less gives no wait of its own: the offset alone (the function's other branch).
    #[test]
    fn a_row_not_above_zero_waits_only_the_offset() {
        assert_eq!(countdown_ms(0, 77, 250), 250);
    }
}

#[cfg(test)]
// The idle twitch's contracts (`CCCreature::UpdateIdleTwitch` 0x006AB6E0): which twitch an expired countdown plays and
// how the C runtime's `rand()` stream is drawn for it, which later draws of the same stream depend on.
mod idle_twitch_tests {
    use crate::animation::idle_twitch::{Frame, Party, TWITCH_FIRST, base_ms, countdown_ms, run as update};
    use crate::math::Vec3;
    use crate::random::Randoms;
    use crate::test_support::{creature, world};
    use crate::{game::commands::PLAY_ANIMATION, gui::GameMode};

    /// globals.gda's rows 12 to 15, the idle waits, in its Value column (0x3FC13DE1): the shipped 12000, 6000,
    /// 10000, 5000.
    fn no_tables() -> crate::test_support::TableRows {
        crate::test_support::TableRows::default()
            .float_hashed(crate::TABLE_GLOBAL, 0x3FC1_3DE1, 12, 12_000.0)
            .float_hashed(crate::TABLE_GLOBAL, 0x3FC1_3DE1, 13, 6_000.0)
            .float_hashed(crate::TABLE_GLOBAL, 0x3FC1_3DE1, 14, 10_000.0)
            .float_hashed(crate::TABLE_GLOBAL, 0x3FC1_3DE1, 15, 5_000.0)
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
}
