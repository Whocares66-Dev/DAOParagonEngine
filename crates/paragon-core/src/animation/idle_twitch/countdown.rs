//! The countdown component, world access and timer rolls.

use crate::gui::GameMode;
use crate::random::Randoms;
use crate::tables::GLOBAL_VALUE_COLUMN;
use crate::world::World;
use crate::world::game::Data;

/// A creature's idle twitch countdown, milliseconds (`CCCreature+0x7E0`): rolled at its first twitch pass and at every
/// command's end, run down while it stands idle ([`super::update`]). A component of the creature's entity from its
/// first roll; none before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::component::Component)]
pub struct TwitchCountdown(pub i32);

/// A creature one of whose commands ended since its last twitch pass (`EndShared` 0x00746900 calls
/// `ResetTwitchCountdown` 0x006A59D0 at 0x00746A90): its next pass rolls the countdown again first
/// ([`super::Frame::command_ended`]). The exe rolls it inside the end; the roll reads the tables (the countdown's base) that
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

/// The `globals.gda` rows of
/// `IDLE_TIME_PARTY_MEMBERS_MS`, `IDLE_TIME_HOSTILES_MS`, `IDLE_TIME_FRIENDLIES_MS` and `IDLE_TIME_GUI_MS`.
const PARTY_ROW: i32 = 12;
const HOSTILE_ROW: i32 = 13;
const FRIENDLY_ROW: i32 = 14;
const GUI_ROW: i32 = 15;

/// A row's value as the exe reads it: `GetGlobalFloat(row, Value, 0.0)` truncated to an int.
fn row_ms(data: &dyn Data, row: i32) -> i32 {
    crate::global_float(data, row, GLOBAL_VALUE_COLUMN, 0.0) as i32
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
            .float_hashed(crate::TABLE_GLOBAL, GLOBAL_VALUE_COLUMN, 12, 12_000.0)
            .float_hashed(crate::TABLE_GLOBAL, GLOBAL_VALUE_COLUMN, 13, 6_000.0)
            .float_hashed(crate::TABLE_GLOBAL, GLOBAL_VALUE_COLUMN, 14, 10_000.0)
            .float_hashed(crate::TABLE_GLOBAL, GLOBAL_VALUE_COLUMN, 15, 5_000.0)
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

    /// ResetTwitchCountdown (0x006A59D0) truncates globals.gda's Value and selects GUI before
    /// party membership, then hostility. Fractions distinguish truncation from rounding.
    #[test]
    fn idle_wait_selects_the_first_applicable_row() {
        let rows = crate::test_support::TableRows::default()
            .float_hashed(crate::TABLE_GLOBAL, GLOBAL_VALUE_COLUMN, 12, 100.9)
            .float_hashed(crate::TABLE_GLOBAL, GLOBAL_VALUE_COLUMN, 13, 200.9)
            .float_hashed(crate::TABLE_GLOBAL, GLOBAL_VALUE_COLUMN, 14, 300.9)
            .float_hashed(crate::TABLE_GLOBAL, GLOBAL_VALUE_COLUMN, 15, 400.9);
        for (party, hostile, wait, shipped) in [
            (false, false, 300, 10_000),
            (false, true, 200, 6_000),
            (true, false, 100, 12_000),
            (true, true, 100, 12_000),
        ] {
            assert_eq!(base_ms(&rows, GameMode::Gui, party, hostile), 400);
            assert_eq!(base_ms(&rows, GameMode::Explore, party, hostile), wait);
            assert_eq!(base_ms(&globals(), GameMode::Gui, party, hostile), 5_000);
            assert_eq!(base_ms(&globals(), GameMode::Explore, party, hostile), shipped);
        }
        assert_eq!(load_offset_ms(&rows, true, 9999), -200);
        assert_eq!(load_offset_ms(&rows, false, 9999), 4999);
    }

    /// OnCreated (0x006C2010) draws a friendly offset before the wait. A hostile subtracts
    /// row 13 without drawing. The CRT stream seeded with 1 begins 41, 18467, 6334 (0x008E6A8E).
    #[test]
    fn initial_countdown_draws_an_offset_only_for_friendlies() {
        for (hostile, base, expected, next_draw) in [(true, 6_000, 41, 18_467), (false, 10_000, 13_508, 6334)] {
            let mut random = Randoms::default();
            assert_eq!(initial_countdown(&globals(), base, hostile, &mut random).0, expected);
            assert_eq!(random.crt_rand(), next_draw);
        }
    }

    /// A hostile that has just loaded is due within 0 to 3 s, a friendly up to 5 s later (0x006C2118).
    #[test]
    fn a_load_staggers_the_friendlies_and_hurries_the_hostiles() {
        assert_eq!(countdown_ms(6_000, 2_999, load_offset_ms(&globals(), true, 123)), 2_999);
        assert_eq!(countdown_ms(10_000, 0, load_offset_ms(&globals(), false, 0)), 10_000);
        assert_eq!(
            countdown_ms(10_000, 0, load_offset_ms(&globals(), false, 4_999)),
            14_999
        );
    }

    /// 0x006A59D0 adds the offset after the half-base remainder. Nonpositive rows give only the offset.
    #[test]
    fn countdown_adds_the_initial_offset_after_the_draw() {
        for (base, draw, offset, expected) in [
            (100, 0, -20, 80),
            (100, 49, -20, 129),
            (100, 50, -20, 80),
            (100, 32767, -20, 97),
            (-100, 99, 17, 17),
            (0, 99, 17, 17),
            (0, 77, 250, 250),
        ] {
            assert_eq!(countdown_ms(base, draw, offset), expected, "{base}, {draw}");
        }
    }
}
