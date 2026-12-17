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

mod commands;
mod countdown;
#[cfg(test)]
mod idle_twitch_tests;

pub use commands::{
    ABILITIES_TABLE, TWITCH_FIRST, UNARMED_EXIT, has_blend_tree_ability, pick_pause_twitch_animation, picks_twitch,
    queued_commands,
};
pub use countdown::{
    TwitchCountdown, TwitchReset, base_ms, countdown_ms, initial_countdown, load_offset_ms, reset_countdown,
    tick_countdown,
};

use crate::gui::GameMode;
use crate::world::World;
use crate::world::game::Data;

/// What the host knows of one creature's frame for [`update`]: the milliseconds since its last pass, its playing
/// animation (`GetPlayingAnimation` 0x006956B0, the row `SetCurrentAnimation` 0x00A5FCC0 recorded: the movement
/// controller's 0 while it moves, a death's row once dead), and whether its combat trees are on.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub elapsed_ms: i32,
    pub playing: Option<i32>,
    pub combat_trees: bool,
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
    update_with(world, object, party, frame, || data);
}

/// Like [`update`], acquiring the tables only for an initial roll, reset or expiry.
pub fn update_with<'a>(world: &mut World, object: u32, party: &Party, frame: &Frame, data: impl Fn() -> &'a dyn Data) {
    let before = world.twitch_countdown(object).map(|c| c.0);
    let mut countdown = before;
    run(world, object, *party, frame, &mut countdown, data);
    if let Some(left) = countdown
        && countdown != before
    {
        world.insert_twitch_countdown(object, left);
    }
}

/// [`update`] over the creature's countdown (`CCCreature` +0x7E0, milliseconds; none before the load's roll).
fn run<'a>(
    world: &mut World,
    object: u32,
    party: Party,
    frame: &Frame,
    countdown: &mut Option<i32>,
    data: impl Fn() -> &'a dyn Data,
) {
    // The countdown's base (`ResetTwitchCountdown` 0x006A59D0): the mode, the party membership and the hostility to the
    // controlled creature, read where a countdown is rolled.
    let base = |world: &World| {
        let hostile = crate::game::combat::hostile_to(world, object, party.controlled);
        (
            base_ms(
                data(),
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
        *countdown = Some(initial_countdown(data(), base, hostile, world.random_mut()).0);
    }
    if world.twitch_reset_due(object) && world.take_twitch_reset(object) {
        let (base, _) = base(world);
        *countdown = Some(reset_countdown(base, world.random_mut()).0);
    }
    if world.get(object).is_none() {
        return;
    }
    // The tests in the exe's order, each returning (0x006AB708 to 0x006AB793): out of combat by the combat state
    // (0x006A2580), not by the stance (a drawn creature keeps the combat trees); the pause the base animation; no
    // command.
    if !can_tick_countdown(world, object, frame.playing) {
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
    let blend_tree = has_blend_tree_ability(&o.modal, |a| Some(crate::tables::abi_base::blend_tree(data(), a)));
    // 0x006AB7B8 no blend-tree ability; 0x006AB7C9 `0x006A8580(0, 0)`, the weapons brought back to the template's state
    // (the twitch waits for the next countdown); 0x006AB7DC no weapon drawn. Then the queuing, the twitch's pick drawn
    // after the 111 is queued and before the reload (0x006AB83F).
    if !blend_tree
        && crate::world::creature::drawn_weapons::recheck_weapons_drawn(world, object, false)
            == crate::world::creature::drawn_weapons::Recheck::Same
        && !drawn
    {
        let row = pick_pause_twitch_animation(party.mode, world.random_mut());
        for command in commands::iter_commands(frame.combat_trees, row) {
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

/// Whether the creature's combat, animation and orders let its idle countdown run.
/// The caller also checks range for creatures at low AI levels.
fn can_tick_countdown(world: &World, object: u32, playing: Option<i32>) -> bool {
    world.creature(object).is_some_and(|c| !c.combat.state().is_in_combat())
        && playing == Some(crate::game::performing::PAUSE_ROW)
        && crate::game::commands::current_command_type(world, object) == 0
}
