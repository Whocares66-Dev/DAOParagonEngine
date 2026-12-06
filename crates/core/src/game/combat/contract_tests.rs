//! The combat page's requirements (combat's first page: what a creature holds of a fight and how a blow or a cast
//! reaches the scripts, as the exe has it, GOG 1.05), each the description of the one test that checks it, a file a
//! mechanism under `contract_tests/`: the combat state, the combat record, the threat table, a shot's arrow, a
//! projectile's flight, the cast record and its events, and a deathblow (its row of table 102 and its sync place, its
//! start and its end, the page's property 12). A test changes the creature as
//! a script does (the script commands), as the creature's update does (its threat and target steps), as a clip's events
//! do (the load, the fire, an ability's impact), as the projectile manager's update does, or as a command's start and
//! end do, and reads what a script, the host or the world is given. The attack's requirements (the page's properties 1
//! to 5) are `attack/contract_tests.rs`'s; the ground's (the melee rings, the area-of-effect object) are
//! `ground_contract_tests.rs`'s.
//!
//! Each requirement is one sentence, `[scope] [condition] the <component> shall <timing> <response>.`, with the exe
//! functions it stands for in brackets at its end. The timing is one of: `immediately` (inside the call, before it
//! returns), `at the next update`, `within N updates` or `within N ms`, `for`, `until`, `before`, `after`, `never`, `in
//! this order`; a continuous value carries its tolerance. Several cases of one requirement are one test with a named
//! case table.
//!
//! # Components
//!
//! A sentence's subject is one of these, the module that holds the rule as the exe names it:
//!
//! - the combat record: `CCCombatData` (0x78 bytes at `CCCreature` +0xC60): the combat state, the attack target, the
//!   swing's two times, the kept damage effects;
//! - the threat table: `ThreatTable`, the vector at `CCCombatData` +0xC;
//! - the cast record: `AttackRecordList`'s `CastRecord` (0x00696690);
//! - the projectile: `CProjectile` (0x007E8410), its flight, stick and impact;
//! - the projectile manager: `CProjectileManager` (0x00679C80), its update of every live projectile;
//! - the creature: `CCCreature`'s combat methods (`SetCombatState` 0x006AE0A0, `EnterCombat` 0x006ABA40,
//!   `LeaveCombat` 0x006ABBF0, `RaiseAbilityImpact` 0x006AF430, `OnAnimEventProjectileLoad` 0x006B6F60), and its
//!   commands as those methods leave them;
//! - the script command: a threat or record command's own pops and pushes (`ScriptCommand`);
//! - the attack command: the aim's wait (`QueueAimFireIfSeen` 0x007A4DD0), the one rule of the attack's here;
//! - the deathblow command: `Commands::DeathblowStart` 0x00745E10 and `DeathblowEnd` 0x00747360 with the row they
//!   pick (`CombatAnimTable` over table 102, `FindDeathblowSyncPlacement` 0x006A3780); the commands' rule, lodged
//!   here (the page's property 12) until the commands' rollout.
//!
//! # Open list
//!
//! Behaviours that cannot yet be put as an exact requirement, or where Paragon departs from the exe, with the evidence;
//! none of them is a test until it is settled.
//!
//! 1. An ability projectile's ABILITY_CAST_IMPACT: the exe's creator is the projectile's own id
//!    (`QueueAbilityCastImpact` 0x007E722D); Paragon's ability projectile is no world object and gives the caster
//!    (`ability.rs`, `queue_ability_cast_impact`'s doc). Its requirement states every field but the creator.
//! 2. A wall's stop: the exe's wall hit writes no id, so the projectile's target becomes the float bits of the step's
//!    length (0x007E94AB); Paragon strikes no object and keeps the target (`projectile.rs`, `ArrowStop`'s doc). The
//!    requirement states the results, not the target after.
//! 3. A projectile flown past 1000 m: the exe fades it over its cessation (state 4, `UpdateCessation` 0x007E6CB0) and
//!    cuts an arrived one's stay short (state 3, `UpdateImpactTimer` 0x007E6C60); Paragon's manager removes it at once
//!    (`Flying::flown_too_far`'s doc). No script hears either; the requirement states that it ends with no impact.
//! 4. A held projectile whose owner's model has no hold node: the exe launches it from the place and turn it was made
//!    with (0x007E818F, `AttachToHoldNode` 0x007E705D), which Paragon does not keep (`Flying::held_in`'s doc).
//! 5. The combat page's property 11 says a save holds no threat; no test of the save writer is the combat area's: it is
//!    the saves' page's to state.
//! 6. The page's part 7 says a new creature's hand record is {result 0, target -1, effect 0} where the exe's is {0, -1,
//!    -1} (0x00697220, `Hand::default`); the attack's records are the attack's requirements'
//!    (`attack/contract_tests.rs`).
//! 7. The Partsbased column of a deathblow's key is 1 with the gore option, whose byte (0x00838210) the reading names
//!    no option for; the key's matching is a requirement with the gore given, the option behind it is not.

use crate::game::combat::contract_support::*;

/// prj_base's Arrow row: 60 m/s, swept against the level.
const ARROW: crate::game::combat::ability::Flight = crate::game::combat::ability::Flight {
    initial: 60.0,
    acceleration: 0.0,
    min: 60.0,
    top: 60.0,
    simulation: false,
    mass: 0.0,
    static_collisions: true,
    dynamic_collisions: false,
    length: 0.0,
    width: 0.0,
};

/// An id no object has.
const GONE: u32 = 0x7FFF_0000;

/// The creature `o` made a placeable, its creature's fields gone.
fn into_placeable(w: &mut World, o: u32) {
    w.get_mut(o).unwrap().kind = ObjectType::Placeable;
    w.remove_part::<crate::game::combat::CreatureData>(o);
}

mod cast;
mod deathblow;
mod flight;
mod record;
mod shot;
mod state;
mod threat;
