//! Command-pending, cast and projectile events and their cast records.

use super::item_use::{ITEM_TYPE, is_item_ability};
use super::{AbilityRow, DISABLED, NOT_A_CREATURE, RESULT_SUCCESS, conjure_disabled};
use crate::game::combat::CastRecord;
use crate::game::combat::attack::FAILED;
use crate::game::items::can_use;
use crate::game::party::membership;
use crate::game::{Game, combat};
use crate::math::Vec3;
use crate::scripting::events::{self, EventData};
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::game::Data;

/// script.ldf's `EVENT_TYPE_ABILITY_CAST_IMPACT` and `EVENT_TYPE_ABILITY_CAST_START`; and
/// `EVENT_TYPE_ABILITY_PROJECTILE_LAUNCHED`, not in script.ldf (`ability_core`'s `case 93`).
pub const ABILITY_CAST_IMPACT: i32 = crate::scripting::event_types::ability_cast_impact::KIND;
pub const ABILITY_CAST_START: i32 = crate::scripting::event_types::ability_cast_start::KIND;
pub const PROJECTILE_LAUNCHED: i32 = crate::scripting::event_types::projectile_launched::KIND;

/// The script the engine names for an ability's cast and impact (`0x006985F0`, given the name).
pub const ABILITY_CORE: &str = "ability_core";

/// Sub-action 50 for an ability (`0x007A83F0`): `EVENT_TYPE_COMMAND_PENDING` run at once on the caster's own script,
/// creator the caster; int 0 the command's type (25) and 1 the ability; objects the caster, the target and the item
/// (OBJECT_INVALID for any ability but an item's); location 0 the step's vector 0 (`GetVector(0)` at 0x007A846E,
/// `SetVector(0)` at 0x007A8523), `at`: the place `UseAbilityStart` (0x00743F50) wrote there, the target's position
/// when the command began, else the ground point. The target's place now is not asked. The answer `SetCommandResult`
/// left is read back: anything but `COMMAND_RESULT_SUCCESS` (1) fails the command, with −1 (the engine's step returns
/// −1 whatever the scripts' failure).
///
/// Left: the stats' null test (0x007A857F: `check_use_why` lets only a creature begin a use, and every creature has its
/// stats), the two null allocations (0x007A868C, 0x007A86DA: nothing is allocated here) and
/// `FormPackage::AcquireForAbility` (0x00706E70 at 0x007A8779: it loads a form package's archive, which the app's
/// loader does). The queueing of sub-actions 7 and 8, the progress record's clearing and the aim are the caller's
/// (`Casting::approach`).
pub fn ability_pending(
    game: &mut Game<'_>,
    caster: u32,
    ability: i32,
    target: u32,
    item: u32,
    at: Vec3,
) -> Result<(), i32> {
    // The owner's creature absent: -3 (`LEA EAX,[ESI-3]` at 0x007A8432, the same answer as the conjure's,
    // [`NOT_A_CREATURE`]).
    if game.world.get(caster).is_none() {
        return Err(NOT_A_CREATURE);
    }
    // The command's result (+0x3D4) is read after the event (0x007A8568) and written nowhere before it: an answer left
    // from an earlier command stands where the script gives none. Object 2 is the item only for an item ability
    // (`SetItemObjectForAbility` 0x006A0DA0, AbilityType 4), else invalid.
    let item_ability = is_item_ability(game.tables, ability);
    let item_object = if item_ability { item } else { OBJECT_INVALID };
    let e = crate::scripting::event_types::command_pending::ability(caster, ability, target, item_object, at);
    combat::run_object_event(
        game,
        caster,
        e,
        format_args!("COMMAND_PENDING (ability {ability}) of {caster}"),
    );
    // `SetAbilityGuiAttribute(ability, 0)` (0x007A858A, past the event and before the item's reservation): the
    // quickbar's toggle of the ability is reset whatever the answer.
    combat::modal::set_ability_gui_status(game.world, game.tables, caster, ability, 0); // 0x007A8585 (the call at 0x007A858A)
    // An item ability holds its item's place for the caster (0x007A859A..0x007A8640) before the answer is looked at: a
    // refusal leaves it, as the use's end lets it go; an item that is not the caster's or a stack used in full fails
    // the use.
    let answer = game.world.orders(caster).map(|o| o.command_result);
    if item_ability && !can_use::reserve_for_use(game.world, caster, item) {
        return Err(FAILED);
    }
    match answer {
        Some(RESULT_SUCCESS) => Ok(()),
        _ => Err(FAILED),
    }
}

fn deliver_ability_event(game: &mut Game<'_>, caster: u32, event: EventData, script: &str, kind: &str, ability: i32) {
    if let Err(error) = crate::scripting::delivery::deliver_named(game, caster, event, script) {
        game.print(format!("{kind} (ability {ability}) of {caster}: {error}"));
    }
}

fn cast_event_payload(
    caster: u32,
    record: &CastRecord,
    item: u32,
) -> crate::scripting::event_types::ability_cast_impact::Cast {
    crate::scripting::event_types::ability_cast_impact::Cast {
        caster,
        item,
        target: record.target,
        ability: record.ability,
        result: record.resistance,
        at: record.point,
    }
}

/// Sub-action 8, the use (`0x007A7440`): −1 with no caster, no `CastAnim` cell or no row (0x007A74B6); −8 where the use's disabled flags
/// (its int 2, `4 << AbilityType`: [`super::disabled_mask`]) meet the caster's effects' (0x007A74DA), before the reach;
/// −1 for
/// a `Range` 0 ability at another creature out of striking reach (attack.rs's `in_striking_reach`, 0x007A7553); else
/// `EVENT_TYPE_ABILITY_CAST_START` run at once with the script `ability_core` (`DeliverEventScript` 0x007A7606),
/// creator and object 0 the caster, object 1 the item (none), object 2 the target, int 0 the ability, and no location:
/// the event is built with `SetObject` and `SetInteger` only (0x007A75A9-0x007A75DF), and its constructor (0x0069BAC0)
/// gives it no vector. `ability_core` takes the cost here.
pub fn cast_start(game: &mut Game<'_>, caster: u32, ability: i32, target: u32, item: u32) -> Result<(), i32> {
    // No creature (the object's slot 0x10 answers none): -3, `COMMAND_FAILED_INVALID_DATA` (0x007A747A). The exe asks
    // no health of it.
    if !combat::is_creature(game.world, caster) {
        return Err(crate::game::commands::INVALID_DATA);
    }
    // `CastAnim` read first, -1 where it cannot be (CSSubActionHandler.cpp:2681-2698), before the flags: a row's
    // explicit 0 is a use with no cast clip, its absence a failure.
    crate::tables::abi_base::cast_anim(game.tables, ability).ok_or(FAILED)?;
    let row = AbilityRow::read(game.tables, ability).ok_or(FAILED)?;
    if conjure_disabled(game.world, game.tables, caster, row.ability_type) {
        return Err(DISABLED);
    }
    if row.range == 0
        && target != caster
        && game.world.get(target).is_some()
        && !crate::game::combat::attack::reach::in_striking_reach(game.world, game.tables, caster, target)
    {
        return Err(FAILED);
    }
    // Object 1 is the item only for an item ability (`AbilityType` 4, 0x007A757B), else invalid.
    let item_object = if row.ability_type == ITEM_TYPE {
        item
    } else {
        OBJECT_INVALID
    };
    // Delivered on `ability_core` (`CCObject::DeliverEventScript` 0x006985F0 at 0x007A7606): not run where the caster
    // has switched the type off, its target field the caster, then its listeners told.
    let e = crate::scripting::event_types::ability_cast_start::cast_start(caster, ability, item_object, target);
    deliver_ability_event(game, caster, e, ABILITY_CORE, "ABILITY_CAST_START", ability);
    Ok(())
}

/// `CCCreature::RaiseProjectileLaunched` (0x006AFA40, the creature's vtable entry 55; not 0x006AFA50: DAOLib
/// dev/ABILITIES.md): the projectile's launch, for a launch with a cast record: the look-at's loaded byte cleared
/// (0x006AFA6F), then, the projectile there (`record`, the cast record the load handed it, [`launch_record`];
/// 0x006AFA8F) and that record's ability non-zero (0x006AFAAA), `EVENT_TYPE_ABILITY_PROJECTILE_LAUNCHED` run at once on
/// the caster with `ability_core` (`DeliverEventScript` 0x006985F0 at 0x006AFB4C: not run where the caster has switched
/// the type off, then its listeners told): creator the caster, its target the caster (the delivery fills a target left
/// -1), object 0 the caster and no other (only `SetObject(0)`, `SetInteger(0)` and `SetVector(0)` are called,
/// 0x006AFB07: a script reading object 1 or 2 gets none), int 0 the record's ability (0x006AFB16), location 0 the
/// record's vector (+0x10, 0x006AFB25 `SetVector(0)`) in the caster's area. `ability_core` sets a projectile ability's
/// cooldown here. It ends by popping the loaded queue (`CCObject::RaiseProjectileLaunched` 0x006985A0 at 0x006AFB69,
/// [`crate::game::end_shared::LoadedShots::launched`]), whose oldest id it answers. A weapon shot's launch has a record
/// with no ability (0), so it raises no event and is only that clear and pop, which the attack does itself.
pub fn projectile_launched(game: &mut Game<'_>, caster: u32, record: Option<&CastRecord>) -> Option<u32> {
    if let Some(record) = record.filter(|r| r.ability != 0) {
        let ability = record.ability;
        let e = crate::scripting::event_types::projectile_launched::launch(caster, ability, record.point);
        deliver_ability_event(game, caster, e, ABILITY_CORE, "PROJECTILE_LAUNCHED", ability);
    }
    game.world
        .loaded_shots_mut(caster)
        .and_then(crate::game::end_shared::LoadedShots::launched)
}

/// The direct impact of a use with no cast animation (sub-action 8, `CSSubActionHandler::UseAbility` 0x007A7440 at
/// 0x007A76AB..0x007A77F1): `EVENT_TYPE_ABILITY_CAST_IMPACT` (0x1F, 0x007A76E5) to the caster with the script
/// `ability_core`, built from the caster's cast record (`CCCreature::GetCastRecord` 0x006A0180, read at 0x007A761E) as
/// `SetAbilityResult` filled it during CAST_START: creator and object 0 the caster (0x007A76F3, 0x007A7700), object 1
/// the record's item (+0x3C) for an item ability and -1 for any other (`SetItemObjectForAbility` 0x006A0DA0 with the
/// record's ability, 0x007A7712), object 2 the record's target (+4, 0x007A771F); int 0 the record's ability (+0,
/// 0x007A772C) and int 1 its result (+8, 0x007A7739), no more; location 0 the record's vector (+0x10, `SetVector(0)`
/// 0x007A7746) in the caster's area. The event's target field is left at the constructor's -1 (0x0069BAC0), which the
/// dispatcher makes the caster. A cast animation's impact is [`animation_impact`]; a projectile's arrival is
/// [`queue_ability_cast_impact`], from the record the launch took ([`launch_record`]).
///
/// Sub-action 8 sends it one of two ways. An item ability (the record's ability of `AbilityType` 4, 0x007A7790) used by
/// an active member of the party (`CCCreature::IsActivePartyMember` 0x006A2CE0, 0x007A779B) has it run at once, the
/// caster's `EventHandler` called with event 10 inside the sub-action (`CALL` at 0x007A77B6), so it comes before
/// anything already queued; then, the record's item still there (`GetItemById` 0x007A77DC, 0x007A77E5), the caster's
/// place on its stack is let go (0x007A77F1). Any other is queued with no delay (`AIMaster::AddEventDeltaTime`,
/// 0x007A781A) and its item let go at the use's end. The at-once impact is
/// [`run_event_script`](crate::scripting::delivery::run_event_script)'s.
pub fn cast_impact(game: &mut Game<'_>, caster: u32) {
    let record = game.world.creature(caster).map_or(CastRecord::RESET, |o| o.cast);
    let item_ability = is_item_ability(game.tables, record.ability);
    let item_object = if item_ability { record.item } else { OBJECT_INVALID };
    let e =
        crate::scripting::event_types::ability_cast_impact::direct(cast_event_payload(caster, &record, item_object));
    let item_active = item_ability && membership::is_active_party_member(game.world, caster);
    if item_active {
        let name = events::event_script(game.world, game.tables, caster, ABILITY_CAST_IMPACT, Some(ABILITY_CORE));
        deliver_ability_event(game, caster, e, &name, "ABILITY_CAST_IMPACT", record.ability);
        can_use::release_for_use(game.world, caster, record.item);
    } else {
        queue_impact(game.world, caster, e);
    }
}

/// `CProjectile::QueueAbilityCastImpact` (0x007E71C0): an ability projectile's impact, which `CProjectile::RaiseImpact`
/// 0x007E89F0 raises for a projectile whose +0x4B8 is set (an ability's), to `receiver`, the object at +0x4C4. An
/// ability's projectile leaves +0x4C4 at -1 (the launch 0x006B6F60 writes +0x4BC and +0x4B8, not it), so `RaiseImpact`
/// makes it the caster (+0x4BC, 0x007E89FD). `record` is the cast record the launch handed the projectile
/// ([`launch_record`]; the holder at +0x488, 0x007E68B0), the caster's own reset since.
/// `EVENT_TYPE_ABILITY_CAST_IMPACT` (0x007E7221), queued to the receiver with no delay with the script `ability_core`
/// (0x007E7313, `AIMaster::AddEventDeltaTime` 0x007E7370):
/// - object 0 the receiver (+0x4C4, 0x007E7230); object 1 -1 (0x007E7240), then, where the receiver is a creature (its
///   slot +0x10, 0x007E7253), the record's item (+0x3C) for an item ability and -1 for any other
///   (`Abilities::SetItemObjectForAbility` 0x006A0DA0: abi_base `AbilityType` 4);
/// - int 0 the record's ability (+0), int 1 its result (+8), and no more (0x007E726A-0x007E727E);
/// - vector 0 the projectile's own position (+0x120, 0x007E7283), vector 1 its model's Y axis, the flight's direction
///   (`GetModelRotation` 0x007E6D80, `Quaternion::GetYAxis` 0x004CBD30, `SetVector(1, ..)`), each a location's position
///   here, the one part of an event's location `GetEventLocation` (0x00658470) reads;
/// - with no hit list (`hits` none, as `Arrive` 0x007E90B0 raises it) object 2 the record's target (+4, 0x007E72BC);
///   with one (a sweep's, 0x007E8C10) objects 2 and up its ids in order, and none at all for an empty list
///   (0x007E72CB-0x007E7311).
///
/// The creator (+0x24, 0x007E722D) is the projectile's own id, `projectile`. The event's target is left unset (the
/// constructor's -1, 0x0069BAC0), which the dispatcher makes the receiver.
pub fn queue_ability_cast_impact(
    world: &mut World,
    data: &dyn Data,
    projectile: u32,
    receiver: u32,
    record: &CastRecord,
    flying: &crate::game::combat::projectile::Flying,
    hits: Option<&[u32]>,
) {
    let item = if combat::is_creature(world, receiver) && is_item_ability(data, record.ability) {
        record.item
    } else {
        OBJECT_INVALID
    };
    let struck = hits.unwrap_or_else(|| std::slice::from_ref(&record.target));
    let e = crate::scripting::event_types::ability_cast_impact::projectile(
        projectile,
        receiver,
        item,
        struck,
        record.ability,
        record.resistance,
        flying.at,
        flying.heading(),
    );
    queue_impact(world, receiver, e);
}

/// The impact queued to `caster` (a projectile's, to its receiver), due now, with `ability_core` for its script:
/// `AIMaster::AddEventDeltaTime(0, 0, caster, caster, 10, event)` in `CSSubActionHandler::UseAbility` (`0x007A7440`,
/// `CSSubActionHandler.cpp:2773`), `CProjectile::QueueAbilityCastImpact` (`0x007E71C0`, `CProjectile.cpp:458`), and
/// `CCCreature::RaiseAbilityImpact` (`0x006AF430`, `CCCreature.cpp:7486`).
fn queue_impact(world: &mut World, caster: u32, event: EventData) {
    world.add_event_delta_time_by(caster, caster, 0, 0, event, Some(ABILITY_CORE.to_owned()));
}

/// An ability's projectile launched (`0x006B6F60` for a use-ability command, 0x006B729A..0x006B72B3): the caster's cast
/// record handed on to the projectile (0x0069EBF0) and the caster's reset (0x00695420; spells_combat.md, "Readers").
/// The copy is what the arrival's impact reads ([`queue_ability_cast_impact`]).
pub fn launch_record(world: &mut World, caster: u32) -> CastRecord {
    let Some(o) = world.creature_mut(caster) else {
        return CastRecord::RESET;
    };
    std::mem::replace(&mut o.cast, CastRecord::RESET)
}

/// The animation event that is an ability's impact: 7, "Ability Cast Impact" (`CCCreature::OnAnimationEvent`
/// 0x006C0BF0, case 7 at 0x006C0C5F, calls 0x006AF430; DAOLib dev/ANIMATION.md, "Impact timing").
pub const ANIMATION_EVENT_ABILITY_IMPACT: u32 = 7;

/// The creature's cast record put back to its defaults (`CastRecord::Reset` 0x00695420), as `Commands::EndShared`
/// 0x00746900 does at 0x00746AB8-0x00746ABF for a creature; every end handler of the commands' table (0x00747480)
/// reaches it (spells_combat.md, "Reset at every command's end").
pub fn reset_cast_record(world: &mut World, creature: u32) {
    if let Some(o) = world.creature_mut(creature) {
        o.cast = CastRecord::RESET;
    }
}

/// `CCCreature::FillCastRecordFromEffect` (0x006A3B90). ExecuteEffect calls this at 0x007AB171
/// when the top effect starts playing. Only the ability and partner change. The hit counter continues.
pub fn effect_shown(record: &mut CastRecord, ability: i32, partner: u32) {
    if ability != 0 {
        record.ability = ability;
        record.target = partner;
    }
}

/// An animation's ability impact (event 7 of the clip the creature plays now) as `CCCreature::RaiseAbilityImpact`
/// 0x006AF430 raises it from the cast record (`0x006A0180`): nothing when the record has no ability, or when the
/// event's clip (0x00694C40, its name made an id) is not the creature's current animation (its controller's +0x13C),
/// which the host keeps to by raising only the events of the clip the pose shows. Else `EVENT_TYPE_ABILITY_CAST_IMPACT`
/// queued to the creature, no delay (`AIMaster::AddEventDeltaTime`), with the script `ability_core`: creator and object
/// 0 the creature, object 2 and the target field the record's target (+4); int 0 the ability (+0), int 1 the result
/// (+8), int 2 the counter (+0xC), which then grows by 1; int 3 only when the event's string is not empty (the record's
/// string, +0x20, given the event's at 0x006C0C6D; its length +0x34 tested at 0x006AF539), 1 unless the string begins
/// with "Left" (`wstring::find` 0x004C0FB0 of 0x00B0F840 tested against 0, so "|PlayHit" and "|Left" both give 1, as
/// the vanilla log of #262 has it: hits 3 and 4 of an Overwhelm, '|PlayHit', carry int 3 = 1). Object 1, the item, is
/// the record's +0x3C only for an item ability (abi_base `AbilityType` 4, 0x00719990; ABILITIES.md): -1 after the
/// reset, which 0x006A3B90 does not write; `SetAbilityResult` writes it from the use's object 1. Location 0 is the
/// record's vector (+0x10): the use's vector 0 by `SetAbilityResult`, 0 after the reset. Whether it raised one.
pub fn animation_impact(world: &mut World, data: &dyn Data, creature: u32, event_text: &str) -> bool {
    let Some(o) = world.creature_mut(creature) else {
        return false;
    };
    let record = &mut o.cast;
    if record.ability == 0 {
        return false;
    }
    let hit = record.hits;
    record.hits += 1;
    let record = *record;
    let item_ability = is_item_ability(data, record.ability);
    if item_ability {
        can_use::release_for_use(world, creature, record.item);
    }
    let not_left = crate::scripting::event_types::ability_cast_impact::not_left(event_text);
    let item = if item_ability { record.item } else { OBJECT_INVALID };
    let e = crate::scripting::event_types::ability_cast_impact::animation(
        cast_event_payload(creature, &record, item),
        hit,
        not_left,
    );
    // AddEventDeltaTime(0, 0, creature, creature, 10, event), the CALL at 0x006AF5C6: a queued event.
    queue_impact(world, creature, e);
    true
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Arc;

    use super::{
        ABILITY_CAST_IMPACT, ABILITY_CORE, CastRecord, ITEM_TYPE, RESULT_SUCCESS, ability_pending, cast_impact,
    };
    use crate::game::Game;
    use crate::game::items::{ItemData, ItemTemplate};
    use crate::math::Vec3;
    use crate::scripting::commands::names::{
        GET_CURRENT_EVENT, GET_EVENT_OBJECT, SET_COMMAND_RESULT, SET_LOCAL_INT, SET_LOCAL_OBJECT,
    };
    use crate::scripting::contract_tests::{Book, action, i, s};
    use crate::scripting::delivery::ScriptHost;
    use crate::scripting::events::Scripts;
    use crate::scripting::machine::{Op, Script};
    use crate::scripting::value::OBJECT_INVALID;
    use crate::tables::{abi_base, engineevents};
    use crate::test_support::{TableRows, creature, world};
    use crate::world::game::Data;
    use crate::world::state::object::ObjectType;

    struct TestHost {
        scripts: HashMap<String, Arc<Script>>,
        tables: TableRows,
    }

    impl ScriptHost for TestHost {
        fn with(&self, run: &mut dyn FnMut(&mut dyn Scripts, &dyn Data)) {
            let mut book = Book(self.scripts.clone());
            run(&mut book, &self.tables);
        }
    }

    /// `CSSubActionHandler::UseAbilityPending` (`0x007A83F0`) calls `SetItemObjectForAbility` (`0x006A0DA0`)
    /// so object slot 2 carries the item only for `AbilityType == 4`, and `OBJECT_INVALID` for any other ability.
    #[test]
    fn ability_pending_0x007a83f0_masks_item_object_for_non_item_ability() {
        const SPELL: i32 = 100;
        const ITEM_ABILITY: i32 = 200;

        let (mut w, area) = world();
        let caster = creature(&mut w, area, 0, Vec3::ZERO);
        let target = creature(&mut w, area, 0, Vec3::X);
        let item = w.add(ObjectType::Item, "pot", "pot", OBJECT_INVALID, Vec3::ZERO);
        w.insert_part(
            item,
            ItemData::of(&ItemTemplate {
                stack: 2,
                ..Default::default()
            }),
        );
        w.item_mut(item).unwrap().owner = caster;
        w.script_state_mut(caster).unwrap().script = "caster_core".into();
        w.script_state_mut(caster)
            .unwrap()
            .locals
            .objects
            .declare("item_slot".into(), 0);

        let tables = TableRows::default().int(abi_base::ID, "AbilityType", SPELL, 2).int(
            abi_base::ID,
            "AbilityType",
            ITEM_ABILITY,
            ITEM_TYPE,
        );
        let mut scripts = Book::default().with(
            "caster_core",
            vec![
                i(2),
                action(GET_CURRENT_EVENT, 0),
                action(GET_EVENT_OBJECT, 2),
                s("item_slot"),
                Op::SelfObject,
                action(SET_LOCAL_OBJECT, 3),
                i(RESULT_SUCCESS),
                Op::SelfObject,
                action(SET_COMMAND_RESULT, 2),
                Op::Retn,
            ],
        );

        let mut game = Game::new(&mut w, &tables, Some(&mut scripts));
        assert_eq!(
            ability_pending(&mut game, caster, SPELL, target, item, Vec3::ZERO),
            Ok(())
        );
        assert_eq!(
            game.world
                .script_state(caster)
                .unwrap()
                .locals
                .objects
                .get("item_slot")
                .copied(),
            Some(OBJECT_INVALID),
            "non-item ability must mask object slot 2 to OBJECT_INVALID"
        );

        assert_eq!(
            ability_pending(&mut game, caster, ITEM_ABILITY, target, item, Vec3::ZERO),
            Ok(())
        );
        assert_eq!(
            game.world
                .script_state(caster)
                .unwrap()
                .locals
                .objects
                .get("item_slot")
                .copied(),
            Some(item),
            "item ability (AbilityType 4) must keep item in object slot 2"
        );
    }

    /// `CSSubActionHandler::UseAbility` (`0x007A7440`): an active party member's instant item ability delivers
    /// `ABILITY_CAST_IMPACT` synchronously via `World::with_script_host` even when `game.scripts` is `None`,
    /// preserving `engineevents.gda` precedence and releasing the item reservation.
    #[test]
    fn cast_impact_delivers_synchronously_via_script_host_for_active_party_item_ability() {
        const ITEM_ABILITY: i32 = 200;

        for (case, table_override, expected) in [
            ("ability_core default", None, 1),
            ("engineevents override", Some("override_core"), 2),
        ] {
            let (mut w, _) = world();
            let hero = w.hero();
            let item = w.add(ObjectType::Item, "pot", "pot", OBJECT_INVALID, Vec3::ZERO);
            w.insert_part(
                item,
                ItemData::of(&ItemTemplate {
                    stack: 1,
                    ..Default::default()
                }),
            );
            w.item_mut(item).unwrap().reservations.push(hero);
            w.script_state_mut(hero)
                .unwrap()
                .locals
                .ints
                .declare("impact_ran".into(), 0);
            w.creature_data_mut(hero).cast = CastRecord {
                ability: ITEM_ABILITY,
                target: hero,
                item,
                ..CastRecord::RESET
            };

            let write_ran = |value: i32| {
                vec![
                    i(value),
                    s("impact_ran"),
                    Op::SelfObject,
                    action(SET_LOCAL_INT, 3),
                    Op::Retn,
                ]
            };
            let book = Book::default()
                .with(ABILITY_CORE, write_ran(1))
                .with("override_core", write_ran(2));
            let mut tables = TableRows::default().int(abi_base::ID, "AbilityType", ITEM_ABILITY, ITEM_TYPE);
            if let Some(script) = table_override {
                tables = tables.text(engineevents::ID, "Script", ABILITY_CAST_IMPACT, script);
            }
            w.set_script_host(Arc::new(TestHost {
                scripts: book.0,
                tables,
            }));

            w.with_installed_tables(|game| cast_impact(game, hero));
            assert_eq!(w.queue_len(), 0, "{case}: must deliver synchronously, not queue");
            assert_eq!(
                w.script_state(hero).unwrap().locals.ints.get("impact_ran").copied(),
                Some(expected),
                "{case}"
            );
            assert!(
                w.item(item).unwrap().reservations.is_empty(),
                "{case}: reservation released"
            );
        }
    }

    /// `CProjectile::QueueAbilityCastImpact` (0x007E71C0, `CProjectile.cpp:458`) passes `receiver` as both queue
    /// caller and target to `AIMaster::AddEventDeltaTime`, keeping `projectile` as `ev->creator` and `ability_core`
    /// as `ev->ownScript`.
    #[test]
    fn queue_ability_cast_impact_queues_receiver_as_caller() {
        let (mut w, area) = world();
        let receiver = creature(&mut w, area, 0, Vec3::ZERO);
        let target = creature(&mut w, area, 0, Vec3::X);
        let projectile = w.add(ObjectType::Projectile, "p", "p", area, Vec3::ZERO);
        let record = CastRecord {
            ability: 100,
            target,
            ..CastRecord::RESET
        };
        let flying = crate::game::combat::projectile::Flying::new(Vec3::ZERO);

        super::queue_ability_cast_impact(
            &mut w,
            &crate::game::NO_TABLES,
            projectile,
            receiver,
            &record,
            &flying,
            None,
        );

        let written = w.write_event_queue();
        let [one] = &written[..] else {
            panic!("expected 1 queued ability impact, got {}", written.len());
        };
        assert_eq!((one.caller, one.target), (receiver, receiver));
        let queued = one.data.expect("script event payload");
        assert_eq!(queued.event.kind, ABILITY_CAST_IMPACT);
        assert_eq!(queued.event.creator, projectile);
        assert_eq!(queued.script.as_deref(), Some(ABILITY_CORE));
    }
}
