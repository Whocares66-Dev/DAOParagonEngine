//! `CCPlayer`: the party's making and deletion, the hero's creation, the controlled creature.

use crate::ai::ai_level::set_current;
use crate::ai::ai_level::update_ai_level;
use crate::game::party::membership::is_creature;
use crate::game::party::membership::pool;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// `CCPlayer::DestroyParty` (0x0069DDA0): each creature of the pool (a copy of the list at +0x244) deleted, the areas of
/// effect it owns first (its list +0xB9C, the ones `ReattachAreasOfEffect` 0x006B3070 carries with their owner), then the
/// party object itself (+0x58, deleted and the pointer cleared). An id that names no creature is passed over, as
/// `GetCreatureById` answering none is. With no party object (`GetParty` none, 0x0069DDDC) the pool is not walked: its
/// members are left, and there is no party to delete (0x0069DEEB).
pub fn destroy_party(world: &mut World) {
    let party = world.party();
    if world.get(party).is_none() {
        return;
    }
    for member in pool(world) {
        if !is_creature(world, member) {
            continue;
        }
        let owned: Vec<u32> = world
            .ids()
            .into_iter()
            .filter(|&a| {
                world
                    .get(a)
                    .and_then(|o| o.aoe.as_ref())
                    .is_some_and(|a| a.owner == member)
            })
            .collect();
        for aoe in owned {
            world.destroy(aoe);
        }
        world.destroy(member);
    }
    world.destroy(party);
}

/// `CCPlayer::SetControlled` (0x0069D540), as the selection's observer runs it on every change of the selection with the
/// selection's first (`CCParty::OnSelectionChanged` 0x00637220 -> `CCParty::SetControlled` 0x0062F260). Nothing for no
/// creature (0x0069D554: an emptied selection leaves the controlled id as it was, the id never cleared) or the one already
/// controlled (0x0069D55C). Else the id is stored (+0x5C, 0x0069D58E), the old and the new creature's AI levels are given
/// again (slot 0x154, 0x0069D5C2 and 0x0069D5CE), and where their areas differ (0x0069D5D2) the new area is made the
/// current one (CALL 0x006880E0 at 0x0069D5DC) and the old one not (0x0069D5E9). The camera's focus on the new one is the
/// host's, which watches the controlled creature.
pub(super) fn set_controlled(world: &mut World, new: u32) {
    let old = world.party_state.selection.controlled();
    if new == old || !is_creature(world, new) {
        return;
    }
    world.party_state.selection.store_controlled(new);
    let area_of = |world: &World, o: u32| {
        world
            .get(o)
            .filter(|c| c.kind == ObjectType::Creature)
            .map(|c| c.area)
            .filter(|&a| world.get(a).is_some())
    };
    let (was_in, now_in) = (area_of(world, old), area_of(world, new));
    update_ai_level(world, old);
    update_ai_level(world, new);
    if was_in != now_in {
        if let Some(area) = now_in {
            set_current(world, area);
        }
        if let Some(area) = was_in {
            set_current(world, area);
        }
    }
}

/// The area the player's controlled creature is in (`CCPlayer::GetControlledCreatureAreaId` 0x0069D320, creature
/// +0x254), OBJECT_INVALID (-1) where none is controlled. `ScriptBackend::GetControlledArea` 0x0062FD10 (SetAtmosphere and its
/// kin, the arrival area, the portraits) answers 0 for no party or no creature, where this is -1: neither names an area.
pub fn controlled_area(world: &World) -> u32 {
    world
        .get(crate::game::party::selection::controlled(world))
        .map_or(OBJECT_INVALID, |c| c.area)
}

/// script.ldf's `EVENT_TYPE_ENTER` and `EVENT_TYPE_DEATH`.
const ENTER: i32 = 8;
const DEATH: i32 = 4;

/// `CCPlayer::RaiseEntryEvents` (0x0069DA70), for the hero as a game's load or a new game places it: ENTER (8) to the
/// module, from the creature, unless the module has the event disabled (`CCModule::IsEventEnabled`), and the engine's own
/// DEATH (4) to the controlled creature when the creature is already dead and has its DEATH enabled (DAOLib dev/COMBAT.md
/// :304). Both go through `AIMaster::AddEventDeltaTime(0, 0, ..)` (0x0069DB18, 0x0069DB92): due now, behind the events
/// due with them, and waiting while the world is held. The DEATH has no creator (the event's own -1, `CScriptEvent`
/// 0x0069BAC0). The area's ENTER is the area's (`CCArea::AddObject` 0x0068BF90), not this function's.
pub fn raise_entry_events(world: &mut World, creature: u32) {
    let module = world.module();
    // No module: the exe's JZ at 0x0069DAA7 leaves the function, the DEATH check (0x0069DB27) with it.
    let Some(module_object) = world.get(module) else {
        return;
    };
    if !module_object.disabled_events.contains(&ENTER) {
        let mut event = crate::scripting::events::EventData::new(ENTER);
        event.creator = creature;
        event.target = module;
        world.add_event_delta_time(module, 0, 0, event, None);
    }
    if world.creature_dead(creature) && world.get(creature).is_some_and(|c| !c.disabled_events.contains(&DEATH)) {
        let to = crate::game::party::selection::controlled(world);
        let mut event = crate::scripting::events::EventData::new(DEATH);
        event.target = to;
        world.add_event_delta_time(to, 0, 0, event, None);
    }
}

/// The template a hero is made from when it has no saved record: `CCPlayer::CreateHero`'s `L"default_player"` (the wide
/// string at 0x00B0F21C, pushed at 0x0069D953).
pub const DEFAULT_PLAYER: &str = "default_player";

/// The resref of the template `CCPlayer::CreateHero` (0x0069D910) makes the hero from. With no record it is
/// [`DEFAULT_PLAYER`] (0x0069D968 taken). With a record it is the record's string field 3, empty included, made a `CResRef`
/// and lowered (`GetStringById` at 0x0069D97C, `CResRef::FromWString` 0x00A2A2B0, `CopyLowered` 0x00A2A090): lower case, at
/// most 32 characters, as [`crate::world::pool::pool_key`] makes it.
pub fn hero_template(record_template: Option<&str>) -> String {
    match record_template {
        None => DEFAULT_PLAYER.to_owned(),
        Some(t) => crate::world::pool::pool_key(t),
    }
}

/// `CCPlayer::CreateHero` (0x0069D910): a new creature made the hero ([`World::create_hero`]: `CCCreature(id, 1, 1)`,
/// `SetIsPlayerCharacter(true)` at 0x0069DA05), then `load` lays its template, and the record where there is one, over it
/// (`LoadCreatureFromTemplate` 0x0069D790, called at 0x0069DA1E), answering whether that worked. That load answers 0 when
/// `CCCreature::Load` succeeds (0x0069D8DC) and 0xF917 when the template cannot be opened or loaded (0x0069D8E8). On a failure
/// the hero is deleted (its deleting destructor, slot 0, at 0x0069DA38) and none is answered (0x0069DA3A). The
/// `SetControlled(NULL)` before it (0x0069DA2B) does nothing: `SetControlled` returns at once for no creature (0x0069D554).
/// The template's load ends in the creature's `RestoreState` (0x006A8AC0, from `LoadCreatureFromTemplate` 0x0069D87B),
/// which joins a hero its record left outside the pool as ACTIVE (0x006A8B38): so a new hero leads the empty party.
pub fn create_hero(world: &mut World, load: impl FnOnce(&mut World, u32) -> bool) -> Option<u32> {
    let hero = world.create_hero();
    if load(world, hero) {
        if !crate::game::party::membership::in_pool(world, hero) {
            crate::game::party::membership::set_follower_state(world, hero, crate::game::party::membership::ACTIVE);
        }
        Some(hero)
    } else {
        world.destroy(hero);
        None
    }
}

/// `CCPlayer::LoadFromSavegame` (0x0069DBB0), the game load's step 0xB (`GameModeLoading::UpdateGameLoad` 0x006C76F0, the
/// call at 0x006C7F2B), after the module's load (`CCModule::Load` 0x00605430, step 8) and the new party (`CreateParty`
/// 0x0069D200, step 10), before any area is loaded; once a game load, not on an area's.
/// - A saved game's PlayerChar struct gives the hero's id (field 0x17, 0x0069DC3C), the map's zoom and legend (16295,
///   16296: `restore_map_settings` in the app's savegame.rs) and the time played (16298, 0 where unset, with the clock's
///   whole seconds as its sample: [`World::set_clocks`]); a new game's load reads none of them (0x0069DBD9).
/// - The hero is made (`CreateHero` 0x0069D910, the world's hero with its template and save laid over it). It must be
///   the party's hero (`CCParty::GetHero` 0x0062F390 as an object, 0x0069DD3D and 0x0069DD41), else the load fails
///   (false; `UpdateGameLoad`'s `FailLoad(0x23)`) with no event raised.
/// - The hero's name is made its own plain text (`LocString::GetText` then `SetText` 0x004D1BB0 at 0x0069DD61), and its
///   observers told (slot +0x24, 0x0069DD6D): the name's string is the host's, not done here.
/// - The hero's entry events are raised ([`raise_entry_events`], 0x0069DD72) and the load goes on (true).
pub fn load_from_savegame(world: &mut World) -> bool {
    let hero = world.hero();
    if world.get(hero).is_none() {
        return false;
    }
    raise_entry_events(world, hero);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::ai_level::ai_level;
    use crate::game::party::membership::ACTIVE;
    use crate::game::party::membership::AVAILABLE;
    use crate::game::party::membership::LOCKED_ACTIVE;
    use crate::game::party::membership::SUSPENDED;
    use crate::game::party::membership::UNAVAILABLE;
    use crate::game::party::selection::set_selection;
    use crate::game::party::selection::set_selection_list;
    use crate::game::party::tests_support::follower;
    use crate::game::party::tests_support::party_of_three;
    use crate::math::Vec3;

    /// `CCPlayer::SetControlled` (0x0069D540) returns at once for a null creature (0x0069D554): a selection left with no
    /// creature refreshes no AI level, so the creature that was controlled keeps the level it had, and stays the controlled
    /// one.
    #[test]
    fn set_controlled_0x0069d540_does_nothing_for_no_creature() {
        let mut w = World::default();
        let hero = w.hero();
        update_ai_level(&mut w, hero);
        let before = ai_level(&w, hero);
        set_selection(&mut w, OBJECT_INVALID, false);
        assert_eq!(crate::game::party::selection::controlled(&w), hero);
        assert_eq!(ai_level(&w, hero), before);
    }

    /// An area of effect owned by `owner`.
    fn aoe_of(w: &mut World, owner: u32) -> u32 {
        let a = w.add(ObjectType::AreaOfEffect, "aoe", "", w.module(), Vec3::ZERO);
        w.get_mut(a).unwrap().aoe.as_mut().unwrap().owner = owner;
        a
    }

    /// `CCPlayer::DestroyParty` (0x0069DDA0): every creature of the pool (+0x244) is deleted, whatever its pool state,
    /// each member walked (0x0069DEC0, the loop back at 0x0069DECF).
    #[test]
    fn destroy_party_0x0069dda0_deletes_every_pool_creature() {
        let mut w = World::default();
        let members: Vec<u32> = [ACTIVE, AVAILABLE, UNAVAILABLE, SUSPENDED, LOCKED_ACTIVE]
            .into_iter()
            .map(|s| follower(&mut w, Some(s)))
            .collect();
        destroy_party(&mut w);
        for m in members {
            assert!(w.get(m).is_none(), "{m} is deleted");
        }
    }

    /// 0x0069DDA0: the hero is in the pool (+0x244), so it goes with the followers.
    #[test]
    fn destroy_party_0x0069dda0_deletes_the_hero() {
        let mut w = World::default();
        let hero = w.hero();
        assert!(w.get(hero).is_some());
        destroy_party(&mut w);
        assert!(w.get(hero).is_none());
    }

    /// 0x0069DDA0: each member's own areas of effect (its list +0xB9C) are deleted with it (0x0069DEAF), all of them
    /// (the inner loop back at 0x0069DEB6), the hero's too.
    #[test]
    fn destroy_party_0x0069dda0_deletes_each_members_areas_of_effect() {
        let mut w = World::default();
        let hero = w.hero();
        let f = follower(&mut w, Some(ACTIVE));
        let owned = [
            (aoe_of(&mut w, f), f),
            (aoe_of(&mut w, f), f),
            (aoe_of(&mut w, hero), hero),
        ];
        w.destroyed.clear();
        destroy_party(&mut w);
        let at = |id: u32| w.destroyed.iter().position(|&d| d == id);
        for (a, owner) in owned {
            assert!(w.get(a).is_none(), "{a} is deleted");
            assert!(
                at(a).is_some() && at(a) < at(owner),
                "{a} goes before its owner (0x0069DEAF, then 0x0069DEC0)"
            );
        }
    }

    /// 0x0069DDA0: only the pool and its members' own lists are walked: a creature with no follower state, an area of
    /// effect it owns, and one with no owner stay, while a member beside them goes.
    #[test]
    fn destroy_party_0x0069dda0_leaves_what_is_outside_the_pool() {
        let mut w = World::default();
        let stranger = follower(&mut w, None);
        let theirs = aoe_of(&mut w, stranger);
        let nobodys = aoe_of(&mut w, OBJECT_INVALID);
        let member = follower(&mut w, Some(ACTIVE));
        destroy_party(&mut w);
        assert!(w.get(stranger).is_some());
        assert!(w.get(theirs).is_some());
        assert!(w.get(nobodys).is_some());
        assert!(w.get(member).is_none());
    }

    /// 0x0069DE55: a pool id that names no creature (the hero already deleted, as `ResetForCharGen` 0x0069E120 does
    /// before it) is passed over, and the walk goes on to the members after it (0x0069DEC8).
    #[test]
    fn destroy_party_0x0069dda0_passes_over_an_id_with_no_creature() {
        let mut w = World::default();
        let hero = w.hero();
        let f = follower(&mut w, Some(ACTIVE));
        let aoe = aoe_of(&mut w, f);
        w.destroy(hero);
        destroy_party(&mut w);
        assert!(w.get(f).is_none());
        assert!(w.get(aoe).is_none());
    }

    /// 0x0069DEF3: the party object (the player's +0x58) is deleted after the pool, and the player is left with no
    /// party (0x0069DEF5) until one is made again.
    #[test]
    fn destroy_party_0x0069dda0_deletes_the_party_object() {
        let mut w = World::default();
        let party = w.party();
        let f = follower(&mut w, Some(ACTIVE));
        assert!(w.get(party).is_some());
        w.destroyed.clear();
        destroy_party(&mut w);
        assert!(w.get(party).is_none());
        assert!(w.get(w.party()).is_none(), "the player names no party");
        let at = |id: u32| w.destroyed.iter().position(|&d| d == id).unwrap();
        assert!(at(f) < at(party), "the pool goes first");
    }

    /// 0x0069DDDC: with no party object (`GetParty` none) the pool is not walked: its creatures and what they own stay.
    #[test]
    fn destroy_party_0x0069dda0_without_a_party_leaves_the_pool() {
        let mut w = World::default();
        let hero = w.hero();
        let f = follower(&mut w, Some(ACTIVE));
        let aoe = aoe_of(&mut w, f);
        let party = w.party();
        w.destroy(party);
        w.destroyed.clear();
        destroy_party(&mut w);
        assert!(w.get(hero).is_some());
        assert!(w.get(f).is_some());
        assert!(w.get(aoe).is_some());
        assert!(w.destroyed.is_empty(), "nothing is deleted");
    }

    /// The events waiting, as (to, kind, creator, target), front first.
    fn waiting(w: &World) -> Vec<(u32, i32, u32, u32)> {
        w.pending_events()
            .iter()
            .map(|(to, q)| (*to, q.event.kind, q.event.creator, q.event.target))
            .collect()
    }

    /// `RaiseEntryEvents` 0x0069DA70: with no module (`GetModule` null, the JZ at 0x0069DAA7) nothing is raised, not even
    /// the DEATH of a dead creature.
    #[test]
    fn raise_entry_events_0x0069da70_raises_nothing_without_a_module() {
        let (mut w, hero, _, _) = party_of_three();
        let module = w.module();
        w.destroy(module);
        w.set_dead_for_test(hero, true);
        let before = w.queue_len();
        raise_entry_events(&mut w, hero);
        assert_eq!(w.queue_len(), before);
    }

    /// 0x0069DAB6..0x0069DAF8: where the module has ENTER enabled, ENTER is queued to the module, the creature its creator.
    #[test]
    fn raise_entry_events_0x0069da70_queues_enter_to_the_module_from_the_creature() {
        let (mut w, hero, _, _) = party_of_three();
        w.truncate_queue(0);
        let module = w.module();
        raise_entry_events(&mut w, hero);
        assert_eq!(waiting(&w), [(module, ENTER, hero, module)]);
    }

    /// 0x0069DABD: a module with ENTER disabled gets none, and the DEATH test still runs (the jump goes to 0x0069DB1D).
    #[test]
    fn raise_entry_events_0x0069da70_skips_a_disabled_enter_but_not_the_death() {
        let (mut w, hero, _, _) = party_of_three();
        let module = w.module();
        w.get_mut(module).unwrap().disabled_events.insert(ENTER);
        w.truncate_queue(0);
        raise_entry_events(&mut w, hero);
        assert!(waiting(&w).is_empty(), "a living creature: nothing");
        w.set_dead_for_test(hero, true);
        raise_entry_events(&mut w, hero);
        assert_eq!(
            waiting(&w),
            [(hero, DEATH, crate::scripting::value::OBJECT_INVALID, hero)]
        );
    }

    /// `CCModule::IsEventEnabled` 0x005FFE90, asked with ENTER at 0x0069DAB6: enabled when the module's set at +0x178
    /// holds no entry of that exact type (`_Distance` over `equal_range` is 0). Other types switched off on the module
    /// leave ENTER enabled.
    #[test]
    fn is_event_enabled_0x005ffe90_tests_the_exact_type() {
        let (mut w, hero, _, _) = party_of_three();
        let module = w.module();
        w.set_event_enabled(module, DEATH, false);
        w.set_event_enabled(module, ENTER + 1, false);
        w.set_event_enabled(module, ENTER - 1, false);
        w.truncate_queue(0);
        raise_entry_events(&mut w, hero);
        assert_eq!(waiting(&w), [(module, ENTER, hero, module)]);
    }

    /// `CCModule::IsEventEnabled` 0x005FFE90 over the set `SetEventEnabled` 0x00601610 keeps: bEnable 0 inserts the
    /// type, so ENTER is disabled; bEnable nonzero erases it, so ENTER is enabled again.
    #[test]
    fn is_event_enabled_0x005ffe90_follows_set_event_enabled() {
        let (mut w, hero, _, _) = party_of_three();
        let module = w.module();
        w.set_event_enabled(module, ENTER, false);
        w.truncate_queue(0);
        raise_entry_events(&mut w, hero);
        assert!(waiting(&w).is_empty(), "switched off");
        w.set_event_enabled(module, ENTER, true);
        raise_entry_events(&mut w, hero);
        assert_eq!(waiting(&w), [(module, ENTER, hero, module)], "switched on again");
    }

    /// 0x0069DB1D..0x0069DB92: a dead creature with DEATH enabled gets DEATH queued to the controlled creature
    /// (`GetControlledCreature` 0x0069D2E0), not to itself, with no creator (`CScriptEvent` 0x0069BAC0's -1), after ENTER.
    #[test]
    fn raise_entry_events_0x0069da70_queues_death_to_the_controlled_creature() {
        let (mut w, hero, a, _) = party_of_three();
        let module = w.module();
        assert!(set_selection_list(&mut w, &[a], true));
        w.set_dead_for_test(hero, true);
        w.truncate_queue(0);
        raise_entry_events(&mut w, hero);
        assert_eq!(
            waiting(&w),
            [
                (module, ENTER, hero, module),
                (a, DEATH, crate::scripting::value::OBJECT_INVALID, a)
            ]
        );
    }

    /// 0x0069DB27 and 0x0069DB35: no DEATH for a living creature, nor for a dead one with DEATH disabled; it is the
    /// creature's own DEATH that is tested (`MOV ECX, EBX` at 0x0069DB2B), not the controlled one's.
    #[test]
    fn raise_entry_events_0x0069da70_raises_no_death_for_the_living_or_a_disabled_death() {
        let (mut w, hero, a, _) = party_of_three();
        let module = w.module();
        assert!(set_selection_list(&mut w, &[a], true));
        w.truncate_queue(0);
        raise_entry_events(&mut w, hero);
        assert_eq!(waiting(&w), [(module, ENTER, hero, module)], "alive");
        w.truncate_queue(0);
        w.set_dead_for_test(hero, true);
        w.get_mut(hero).unwrap().disabled_events.insert(DEATH);
        raise_entry_events(&mut w, hero);
        assert_eq!(
            waiting(&w),
            [(module, ENTER, hero, module)],
            "DEATH disabled on the creature"
        );
        w.truncate_queue(0);
        w.get_mut(hero).unwrap().disabled_events.remove(&DEATH);
        w.get_mut(a).unwrap().disabled_events.insert(DEATH);
        raise_entry_events(&mut w, hero);
        assert_eq!(
            waiting(&w).len(),
            2,
            "IsEventEnabled(4) is asked of the entering creature (ECX = EBX at 0x0069DB2B), whose DEATH is enabled"
        );
    }

    /// 0x0069DB18 and 0x0069DB92: both go through `AddEventDeltaTime(0, 0, ..)` (0x0064ACE0): due now, behind an event
    /// already due (`AddEventNow`), and held while the world is held, not delivered at once; ENTER comes out before DEATH.
    #[test]
    fn raise_entry_events_0x0069da70_queues_through_add_event_delta_time() {
        let (mut w, hero, _, _) = party_of_three();
        let module = w.module();
        w.truncate_queue(0);
        let at = w.now;
        let mut earlier = crate::scripting::events::EventData::new(1);
        earlier.target = module;
        w.queue(crate::scripting::events::Queued {
            at,
            event: earlier,
            script: None,
        });
        w.set_dead_for_test(hero, true);
        w.set_held(true);
        raise_entry_events(&mut w, hero);
        assert!(w.pending_events().iter().all(|(_, q)| q.at == at), "due now");
        assert!(
            w.next_given_to().is_none(),
            "every queued event waits while the world is held"
        );
        w.set_held(false);
        let (_, first) = w.next_given_to().unwrap();
        assert_eq!(first.event.kind, 1, "the event queued earlier comes first");
        let (to, q) = w.next_given_to().unwrap();
        assert_eq!((to, q.event.kind), (module, ENTER));
        let (to, q) = w.next_given_to().unwrap();
        assert_eq!((to, q.event.kind), (hero, DEATH));
    }

    /// `CCPlayer::CreateHero` 0x0069D910 with no record (0x0069D968 taken): the template is default_player (0x00B0F21C).
    #[test]
    fn create_hero_0x0069d910_without_a_record_uses_default_player() {
        assert_eq!(hero_template(None), DEFAULT_PLAYER);
        assert_eq!(DEFAULT_PLAYER, "default_player");
    }

    /// With a record, its field 3 (0x0069D97C) made a `CResRef` and lowered (0x00A2A2B0, 0x00A2A090): lower case, at most
    /// 32 characters (`SetFromWString` 0x00A2A220 copies no more).
    #[test]
    fn create_hero_0x0069d910_takes_the_records_template_lowered() {
        assert_eq!(hero_template(Some("My_Hero")), "my_hero");
        let long = "A".repeat(40);
        assert_eq!(hero_template(Some(&long)), "a".repeat(crate::world::pool::RESREF_LEN));
    }

    /// A record whose field 3 is empty gives an empty template (the resref's bytes all 0, 0x00A2A230): default_player,
    /// made before the record is read (0x0069D95F), is written over, not kept.
    #[test]
    fn create_hero_0x0069d910_an_empty_record_template_stays_empty() {
        assert_eq!(hero_template(Some("")), "");
        assert_ne!(hero_template(Some("")), DEFAULT_PLAYER);
    }

    /// A load that works (`LoadCreatureFromTemplate` answers 0, 0x0069DA25 taken) answers the creature the load was given
    /// (0x0069DA3E), which stays the world's hero with what the load laid on it.
    #[test]
    fn create_hero_0x0069d910_answers_the_hero_whose_load_works() {
        let mut w = World::default();
        let mut given = None;
        let made = create_hero(&mut w, |w, h| {
            given = Some(h);
            w.get_mut(h).unwrap().script = "laid".into();
            true
        });
        assert_eq!(made, given);
        let hero = made.unwrap();
        assert_eq!(w.hero(), hero);
        assert_eq!(w.get(hero).map(|c| c.script.as_str()), Some("laid"));
    }

    /// A new creature (0x0069D9E6), made the world's hero with CharType 1 (0x0069DA05) before its template is loaded
    /// (0x0069DA1E): the load sees it as the hero already. A load that works answers it (0x0069DA3E).
    #[test]
    fn create_hero_0x0069d910_makes_a_new_creature_the_hero_before_the_load() {
        let mut w = World::default();
        let old = w.hero();
        let mut seen = None;
        let made = create_hero(&mut w, |w, h| {
            seen = Some((w.hero() == h, w.is_hero(h)));
            true
        });
        let hero = made.expect("a load that works answers the hero");
        assert_ne!(hero, old, "a new creature");
        assert_eq!(w.get(hero).map(|c| c.kind), Some(ObjectType::Creature));
        assert_eq!(w.hero(), hero);
        assert_eq!(
            seen,
            Some((true, true)),
            "the hero, with CharType 1, as its template is laid"
        );
    }

    /// A load that fails (0xF917 from `LoadCreatureFromTemplate`, 0x0069D8E8; tested at 0x0069DA25): the new hero is deleted
    /// (slot 0 at 0x0069DA38) and none is answered (0x0069DA3A).
    #[test]
    fn create_hero_0x0069d910_deletes_the_hero_whose_load_fails() {
        let mut w = World::default();
        let mut tried = None;
        let made = create_hero(&mut w, |_, h| {
            tried = Some(h);
            false
        });
        assert_eq!(made, None);
        let tried = tried.unwrap();
        assert!(w.get(tried).is_none(), "the hero made is deleted");
    }

    /// The callers after a failed load: creation's reset raises no ENTER (`LoadFromSavegame` 0x0069DD3D finds no hero), and
    /// an import answers false without giving the deleted hero player_core or ACTIVE (0x0069DFCA).
    #[test]
    fn create_hero_0x0069d910_failed_hero_leaves_its_callers_none() {
        let mut w = World::default();
        w.truncate_queue(0);
        let hero = crate::game_modes::chargen::cc_player::reset_for_char_gen(&mut w, |_, _| false);
        assert!(w.get(hero).is_none());
        assert!(waiting(&w).iter().all(|e| e.1 != ENTER), "no ENTER");

        let mut w = World::default();
        w.truncate_queue(0);
        let saved = crate::game_modes::chargen::cc_player::SavedHero {
            has_hero: true,
            has_party: true,
        };
        let mut party_loaded = false;
        let made = crate::game_modes::chargen::cc_player::create_hero_from_chargen(
            &mut w,
            saved,
            false,
            |_, _| false,
            |_| party_loaded = true,
        );
        assert!(!made);
        assert!(
            !party_loaded,
            "an empty party fails before the party's load (0x0069E023)"
        );
        assert!(w.get(w.hero()).is_none());
        assert!(
            crate::game::party::membership::members(&w)
                .iter()
                .all(|&m| w.get(m).is_none()),
            "no member made"
        );
        assert!(
            waiting(&w)
                .iter()
                .all(|e| e.1 != ENTER && e.1 != crate::game_modes::chargen::cc_player::IMPORT_HERO),
            "no ENTER and no IMPORT_HERO"
        );
    }

    /// `CCPlayer::LoadFromSavegame` 0x0069DBB0: with the party's hero made (0x0069DD3D, 0x0069DD41) the load goes on (true,
    /// 0x0069DD7A) and the hero's entry events are raised (0x0069DD72): ENTER to the module, the hero its creator.
    #[test]
    fn load_from_savegame_0x0069dbb0_raises_the_heros_entry_and_succeeds() {
        let (mut w, hero, _, _) = party_of_three();
        w.truncate_queue(0);
        let module = w.module();
        assert!(load_from_savegame(&mut w));
        assert_eq!(waiting(&w), [(module, ENTER, hero, module)]);
    }

    /// 0x0069DD3D: no hero made, so no party's hero to match, fails the load (false, 0x0069DD89) and raises nothing.
    #[test]
    fn load_from_savegame_0x0069dbb0_fails_with_no_hero_and_raises_nothing() {
        let (mut w, hero, _, _) = party_of_three();
        w.destroy(hero);
        w.truncate_queue(0);
        assert!(!load_from_savegame(&mut w));
        assert!(waiting(&w).is_empty());
    }

    /// 0x0069DD6F: the entrant is the party's hero (`GetHero` 0x0062F390), not the controlled creature: with a follower
    /// controlled, ENTER's creator is the hero, and a dead hero's DEATH (DEATH enabled) goes to the controlled one, after ENTER.
    #[test]
    fn load_from_savegame_0x0069dbb0_enters_the_party_hero_not_the_controlled() {
        let (mut w, hero, a, _) = party_of_three();
        assert!(set_selection_list(&mut w, &[a], true));
        w.set_dead_for_test(hero, true);
        w.truncate_queue(0);
        let module = w.module();
        assert!(load_from_savegame(&mut w));
        assert_eq!(
            waiting(&w),
            [
                (module, ENTER, hero, module),
                (a, DEATH, crate::scripting::value::OBJECT_INVALID, a)
            ]
        );
    }

    /// 0x0069DBD9: a new game's load reads no save: the map's zoom, its legend and the time played are left as they were.
    #[test]
    fn load_from_savegame_0x0069dbb0_leaves_the_maps_settings_and_play_time() {
        let (mut w, _, _, _) = party_of_three();
        w.map_zoom = 0.5;
        w.legend_visible = true;
        w.tick(30.0);
        let played = w.play_time();
        assert!(load_from_savegame(&mut w));
        assert_eq!((w.map_zoom, w.legend_visible), (0.5, true));
        assert_eq!(w.play_time(), played);
    }
}

#[cfg(test)]
// The party's contracts: a follower's slot behind its leader (`CCParty::GetFollowerSlot` 0x00631D90) and the place the
// party asks for it (`GetFollowerWouldBeLocation` 0x00632640); when a follower sets off (`PartyFollow::ShouldMove`
// 0x00760980, `PartyFollow::Update` 0x00760DC0); and a player's group move (`CCParty::MoveGroupTo` 0x006389F0).
mod party_tests {
    use crate::math::Vec3;
    use crate::test_support::creature;
    use crate::test_support::world;

    /// `CCPlayer::SetControlled` 0x0069D540 (CALL of `CCArea::SetCurrent` at 0x0069D5DC): when the controlled creature's area
    /// changes, every object of the new area (current) and of the old one is asked to update its AI level (slot 0xA4,
    /// `RequestAILevelUpdate`), so a bystander of the area left falls out of the lists and one of the area entered joins them.
    #[test]
    fn set_controlled_0x0069d540_updates_the_ai_levels_of_both_areas_when_the_area_changes() {
        let (mut w, here) = world();
        let there = w.add(
            crate::world::state::object::ObjectType::Area,
            "b",
            "b",
            w.module(),
            Vec3::ZERO,
        );
        let away = w.add(
            crate::world::state::object::ObjectType::Area,
            "c",
            "c",
            w.module(),
            Vec3::ZERO,
        );
        let hero = w.hero();
        w.get_mut(hero).unwrap().area = away;
        let first = creature(&mut w, here, 0, Vec3::ZERO);
        let near_first = creature(&mut w, here, 0, Vec3::new(5.0, 0.0, 0.0));
        let second = creature(&mut w, there, 0, Vec3::ZERO);
        let near_second = creature(&mut w, there, 0, Vec3::new(5.0, 0.0, 0.0));
        assert_eq!(crate::ai::ai_level::ai_level(&w, near_first), -1);
        crate::game::party::selection::set_selection(&mut w, first, false);
        assert!(
            crate::ai::ai_level::ai_level(&w, near_first) >= 1,
            "the area made current wakes its objects"
        );
        assert_eq!(crate::ai::ai_level::ai_level(&w, near_second), -1);
        crate::game::party::selection::set_selection(&mut w, second, false);
        assert_eq!(
            crate::ai::ai_level::ai_level(&w, near_first),
            -1,
            "the area left is asked too"
        );
        assert!(crate::ai::ai_level::ai_level(&w, near_second) >= 1);
    }
}
