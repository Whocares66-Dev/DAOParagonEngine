//! Personal space and reach: `CCCreature::PersonalSpace`, `CCObject::PersonalSpaces`, `InStrikingReach`, a ranged
//! attack's range and projectile row.

use crate::TABLE_APPEARANCE;
use crate::game::Game;
use crate::game::combat::melee_ring;
use crate::game::combat::perception;
use crate::scripting::delivery::through_functions;
use crate::world::World;
use crate::world::game::Data;

/// A creature's personal space where its appearance row gives none: `CAppearance::SizeFromAprBase` (0x00748A40) reads
/// apr_base's `PerSpace` over this default (`MOV [ESP + local_4], 0x3f19999a`, 0.6) and keeps it where the cell is not found
/// (`CRules::GetFloat` writes only what it finds, and nothing with no rules object).
pub const APPEARANCE_RADIUS: f32 = 0.6;

/// What melee reach adds to both personal spaces, between centres (the exe's slot 33,
/// `0x006A3D00`; DAOLib dev/TURN_BASED.md, "How close a melee attack strikes from").
pub const MELEE_REACH: f32 = 1.2;

/// The most a ranged attack's range is (`0x0069F330`, DAOLib dev/TURN_BASED.md), metres.
pub const RANGED_CAP: f32 = 60.0;

/// A creature's personal space, `CCCreature::PersonalSpace` (slot 39, 0x006A21A0): its appearance record's radius (+0x60 of
/// `[+0x7B0]`, 0x006A21A8 not taken: the record exists with the creature), as `CAppearance::SizeFromAprBase` (0x00748A40) and
/// `SetRadius` (0x007484A7 `FST [ESI + 0x60]`) stored it: apr_base's `PerSpace` as the cell holds it, a 0 kept, else
/// [`APPEARANCE_RADIUS`], with no tables too. The record null (0x006A21A8 taken, `FLDZ`) is a creature not yet given an
/// appearance, none in the script world.
pub fn per_space(world: &World, tables: Option<&dyn Data>, object: u32) -> f32 {
    let appearance = world.get(object).map_or(0, |o| o.appearance);
    per_space_of(tables, appearance)
}

/// [`per_space`] of an appearance row, over the data tables alone.
pub fn per_space_of(data: Option<&dyn Data>, appearance: i32) -> f32 {
    data.and_then(|d| d.m2da_float(TABLE_APPEARANCE, "PerSpace", appearance, ""))
        .unwrap_or(APPEARANCE_RADIUS)
}

/// The distance between centres a melee attack strikes from: both personal spaces (a non-creature's 0.0) and 1.2 m.
pub fn reach(world: &World, tables: Option<&dyn Data>, attacker: u32, target: u32) -> f32 {
    ranged_spaces(world, tables, attacker, target) + MELEE_REACH
}

/// `CCCreature::HasRangedWeapon` (0x006A2AD0), as the attack's end (0x00746B30) and the turn to the target (0x007A69E0) ask it.
pub fn has_ranged_weapon(game: &mut Game<'_>, creature: u32) -> bool {
    through_functions(game, |f| f.has_ranged_weapon(creature))
}

/// Whether a ranged attacker stands within its range of the target: the distance on the ground (x and y) at most
/// the weapon's `range` and at least both personal spaces (the approach's arrival, `0x007AA200`: the spaces are a
/// least distance, not added to the range). A target that is not a creature has no space of its own: `PersonalSpaces`
/// `CCObject::PersonalSpaces` (`0x00695320`) is the plain sum of the two objects' slot 39, and `CCObject`'s slot 39 is `0x0083A430` (`fldz`: 0.0), which
/// items, triggers and placeables inherit; only `CCCreature::PersonalSpace` (`0x006A21A0`) reads apr_base (DAOLib dev/TURN_BASED.md,
/// "PersonalSpaces(a, b)"). Line of sight, which the exe also
/// asks (`0x0067C750`), is not asked here: the host's.
pub fn in_ranged_reach(world: &World, tables: Option<&dyn Data>, attacker: u32, target: u32, range: f32) -> bool {
    let (Some(a), Some(t)) = (world.get(attacker), world.get(target)) else {
        return false;
    };
    let spaces = ranged_spaces(world, tables, attacker, target);
    let d = (a.position.x - t.position.x).hypot(a.position.y - t.position.y);
    (spaces..=range).contains(&d)
}

/// How long a ranged attack's projectile flies from the shooter to the target: prj_base's flight of the weapon's
/// projectile (`Flight`, ability.rs; the ammunition's row) over the distance on the ground; 0 where the weapon has no projectile row or no
/// tables are at hand. The engine's own shot is a projectile object (`0x007E87C0` makes the impact), so the blow lands
/// after the flight, not at the launch (side by side with the game, 2026-10-21: an arrow's impact about 0.1 s after
/// the launch event).
pub fn ranged_flight_seconds(game: &mut Game<'_>, attacker: u32, target: u32) -> f32 {
    let (Some(a), Some(t)) = (game.world.get(attacker), game.world.get(target)) else {
        return 0.0;
    };
    let d = (a.position.x - t.position.x).hypot(a.position.y - t.position.y);
    ranged_flight(game, attacker).map_or(0.0, |flight| flight.seconds_to(d))
}

/// The prj_base `Flight` of a ranged attacker's projectile: none without a projectile row or tables.
pub fn ranged_flight(game: &mut Game<'_>, attacker: u32) -> Option<crate::game::combat::ability::Flight> {
    through_functions(game, |f| f.weapon_projectile(attacker)).and_then(|row| {
        game.tables
            .and_then(|data| crate::game::combat::ability::Flight::read(data, row))
    })
}

/// The prj_base row of the projectile a creature's ranged attack shoots: bitm_base's `Projectile` of the ammunition
/// item's base item (the engine fills the slot itself, items.rs `default_ammo`), the main hand's `PROJECTILE_OVERRIDE`
/// replacing it; none without ammunition. Its sounds are the row's: `SoundFlying` in flight, `SoundMatType` at the impact
/// (DAOLib dev/EFFECTS.md, "prj_base"; dev/COMBAT.md, "A shot's projectile").
pub fn ranged_projectile(game: &mut Game<'_>, attacker: u32) -> Option<i32> {
    through_functions(game, |f| f.weapon_projectile(attacker))
}

/// The prj_base row an ability launches: the weapon's (as an attack's) where its `Flags` bit 0 is set, else its own.
pub fn ability_projectile(game: &mut Game<'_>, caster: u32, ability: &crate::game::combat::ability::AbilityRow) -> i32 {
    through_functions(game, |f| f.ability_projectile(caster, ability))
}

/// `CCObject::PersonalSpaces` (0x00695320): the sum of both objects' slot 39 ([`space_of_target`]), the least distance of a
/// ranged approach. Each side is asked alike (0x00695336, 0x00695351): one gone (the pointer null, 0x0069532C, 0x00695347)
/// or no creature adds 0.0. The exe adds the first's space to a 0.0 constant (0x00695338, the double at 0x00ADE210), which
/// only turns a -0.0 space into +0.0: not written here, as the callers only compare the sum with a distance or add to it.
pub fn ranged_spaces(world: &World, tables: Option<&dyn Data>, attacker: u32, target: u32) -> f32 {
    space_of_target(world, tables, attacker) + space_of_target(world, tables, target)
}

/// An object's slot 39 as `CCObject::PersonalSpaces` (`0x00695320`) sums it: a creature's `PerSpace`, 0.0 for any other object
/// (`CCObject` slot 39 = `0x0083A430`, `fldz`, which items, triggers and placeables inherit; DAOLib dev/TURN_BASED.md).
pub(crate) fn space_of_target(world: &World, tables: Option<&dyn Data>, object: u32) -> f32 {
    match world.get(object) {
        Some(o) if o.kind == crate::world::state::object::ObjectType::Creature => per_space(world, tables, object),
        _ => 0.0,
    }
}

/// One run of a ranged attack's approach as the exe runs it (sub-action 15, 0x007AA200 and the move update 0x007A9130; DAOLib
/// dev/TURN_BASED.md:194, the band and pacing): `within` is `WithinBand` (0x007A3090) of the target's place stored at the first run with the
/// persistent `float2` (written at the first run as range - least, then only by the cut, never by a re-path); `sight` the attack's
/// own ray (asked only when within). Seen: the walk ends as an arrival. Not seen: `float2` -= 1 and the walk goes on, unless the new
/// value would be at most both personal spaces `spaces`, when the walk ends as an arrival with no shot following (the status -6
/// made 1). Answers (arrived, the new float 2, whether it was given up for want of a sight).
pub fn ranged_run(within: bool, sight: bool, float2: f32, spaces: f32) -> (bool, f32, bool) {
    match (within, sight) {
        (true, true) => (true, float2, false),
        (true, false) if float2 - 1.0 > spaces => (false, float2 - 1.0, false),
        (true, false) => (false, float2, true),
        (false, _) => (false, float2, false),
    }
}

/// How much farther than melee reach a blow or a use strikes (the double at `0x00ADE218`).
pub const STRIKING_EXTRA: f32 = 1.0;

/// `CCCreature::InStrikingReach` (`0x006A3DC0`, ID 14500; DAOLib `Addresses.h`), the swing's and the use's test: true unless the
/// target is a creature (its type byte is 6); else the distance in x and y from the attacker's position to the target's
/// slot 29 point is at most both personal spaces + 1.2 + 1.0. Slot 29 of `CCCreature` (`CCCreature::GetStrikePoint`, `0x006A4EA0`) is the creature's
/// position overridden by the centre of the nearest usable melee ring (`MeleeRings::NearestUsableRing`, `0x007CC1A0`; [`crate::game::combat::melee_ring::striking_point`]),
/// which for an offset 0 (the humans) is the position and for a wolf is 0.6 of its `MeleeRingOffset` 0.4 along its facing
/// (`CreateMeleeRings` 0x006AC39E; DAOLib dev/TURN_BASED.md,
/// "Slot 29 (vtable +0x74) is not the position for a creature"). That is 1 m more lenient than `InMeleeReach`'s
/// centres, which the approach arrives by.
///
/// The distance is worked as the exe works it (0x006A3E0E-0x006A3E39): x and y differences as floats, their squares summed
/// and rounded to a float, its square root rounded again ([`crate::game::combat::perception::distance_2d`]). The reach is the
/// spaces plus 1.2 rounded to a float (0x006A3DF2), plus 1.0 rounded again (0x006A3E4B): float sums, as both doubles are
/// floats widened. The test is out of reach only where the reach is below the distance (`TEST AH, 0x5; JP` at
/// 0x006A3E57): a distance that is not a number (unordered) is in reach.
pub fn in_striking_reach(world: &World, tables: Option<&dyn Data>, attacker: u32, target: u32) -> bool {
    let (Some(a), Some(t)) = (world.get(attacker), world.get(target)) else {
        return false;
    };
    if t.kind != crate::world::state::object::ObjectType::Creature {
        return true;
    }
    let point = melee_ring::striking_point(world, target, a.position);
    let d = perception::distance_2d(a.position, point);
    let within = reach(world, tables, attacker, target) + STRIKING_EXTRA;
    within.partial_cmp(&d) != Some(std::cmp::Ordering::Less)
}
