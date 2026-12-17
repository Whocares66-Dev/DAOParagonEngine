//! `CCPlayer`: the party's making and deletion, the hero's creation, the controlled creature.

use crate::ai::ai_level::set_current;
use crate::ai::ai_level::update_ai_level;
use crate::game::combat::is_creature;
use crate::game::party::membership::pool;
use crate::scripting::event_types::{death, enter};
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// `CCPlayer::DestroyParty` (0x0069DDA0): each creature of the pool (a copy of the list at +0x244) deleted, the areas
/// of effect it owns first (its list +0xB9C, the ones `ReattachAreasOfEffect` 0x006B3070 carries with their owner),
/// then the party object itself (+0x58, deleted and the pointer cleared). An id that names no creature is passed over,
/// as `GetCreatureById` answering none is. With no party object (`GetParty` none, 0x0069DDDC) the pool is not walked:
/// its members are left, and there is no party to delete (0x0069DEEB).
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
            .filter(|&a| world.aoe(a).is_some_and(|a| a.owner == member))
            .collect();
        for aoe in owned {
            world.destroy(aoe);
        }
        world.destroy(member);
    }
    world.destroy(party);
}

/// `CCPlayer::SetControlled` (0x0069D540), as the selection's observer runs it on every change of the selection with
/// the selection's first (`CCParty::OnSelectionChanged` 0x00637220 -> `CCParty::SetControlled` 0x0062F260). Nothing for
/// no creature (0x0069D554: an emptied selection leaves the controlled id as it was, the id never cleared) or the one
/// already controlled (0x0069D55C). Else the id is stored (+0x5C, 0x0069D58E), the old and the new creature's AI levels
/// are given again (slot 0x154, 0x0069D5C2 and 0x0069D5CE), and where their areas differ (0x0069D5D2) the new area is
/// made the current one (CALL 0x006880E0 at 0x0069D5DC) and the old one not (0x0069D5E9). The camera's focus on the new
/// one is the host's, which watches the controlled creature.
pub(super) fn set_controlled(world: &mut World, new: u32) {
    let old = world.party_state().selection.controlled();
    if new == old || !is_creature(world, new) {
        return;
    }
    world.party_state_mut().selection.store_controlled(new);
    let area_of = |world: &World, o: u32| {
        world
            .get(o)
            .filter(|c| c.kind == ObjectType::Creature)
            .and(world.place(o))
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
/// +0x254), OBJECT_INVALID (-1) where none is controlled. `ScriptBackend::GetControlledArea` 0x0062FD10 (SetAtmosphere
/// and its kin, the arrival area, the portraits) answers 0 for no party or no creature, where this is -1: neither names
/// an area.
pub fn controlled_area(world: &World) -> u32 {
    world
        .place(crate::game::party::selection::controlled(world.party_state()))
        .map_or(OBJECT_INVALID, |c| c.area)
}

/// script.ldf's `EVENT_TYPE_ENTER` and `EVENT_TYPE_DEATH`.
const ENTER: i32 = enter::KIND;
const DEATH: i32 = death::KIND;

/// `CCPlayer::RaiseEntryEvents` (0x0069DA70), for the hero as a game's load or a new game places it: ENTER (8) to the
/// module, from the creature, unless the module has the event disabled (`CCModule::IsEventEnabled`), and the engine's
/// own DEATH (4) to the controlled creature when the creature is already dead and has its DEATH enabled (DAOLib
/// dev/COMBAT.md :304). Both go through `AIMaster::AddEventDeltaTime(0, 0, ..)` (0x0069DB18, 0x0069DB92): due now,
/// behind the events due with them, and waiting while the world is held. Neither writes the target field. The ENTER's
/// entry is the player's ([`PLAYER_ID`], 0x0069DB00), the DEATH's names no caller (-1) and the DEATH has no creator
/// (the event's own -1, `CScriptEvent` 0x0069BAC0). The area's ENTER is the area's (`CCArea::AddObject` 0x0068BF90),
/// not this function's.
pub fn raise_entry_events(world: &mut World, creature: u32) {
    let module = world.module();
    // No module: the exe's JZ at 0x0069DAA7 leaves the function, the DEATH check (0x0069DB27) with it.
    let Some(module_object) = world.script_state(module) else {
        return;
    };
    if !module_object.disabled_events.contains(&ENTER) {
        world.add_event_now_by(PLAYER_ID, module, enter::player_entry(creature));
    }
    if world.creature_dead(creature)
        && world
            .script_state(creature)
            .is_some_and(|c| !c.disabled_events.contains(&DEATH))
    {
        let to = crate::game::party::selection::controlled(world.party_state());
        world.add_event_now_by(OBJECT_INVALID, to, death::entrant_dead());
    }
}

/// The player's id (`CCPlayer` +0x60), which the constructor zeroes (0x0069D66F) and no code of the player writes
/// again: the caller of the ENTER that [`raise_entry_events`] queues (0x0069DB00).
pub(crate) const PLAYER_ID: u32 = 0;

/// The template a hero is made from when it has no saved record: `CCPlayer::CreateHero`'s `L"default_player"` (the wide
/// string at 0x00B0F21C, pushed at 0x0069D953).
pub const DEFAULT_PLAYER: &str = "default_player";

/// The resref of the template `CCPlayer::CreateHero` (0x0069D910) makes the hero from. With no record it is
/// [`DEFAULT_PLAYER`] (0x0069D968 taken). With a record it is the record's string field 3, empty included, made a
/// `CResRef` and lowered (`GetStringById` at 0x0069D97C, `CResRef::FromWString` 0x00A2A2B0, `CopyLowered` 0x00A2A090):
/// lower case, at most 32 characters, as [`crate::world::pool::pool_key`] makes it.
pub fn hero_template(record_template: Option<&str>) -> String {
    match record_template {
        None => DEFAULT_PLAYER.to_owned(),
        Some(t) => crate::world::pool::pool_key(t),
    }
}

/// Create a hero without a saved object id.
pub fn create_hero(world: &mut World, load: impl FnOnce(&mut World, u32) -> bool) -> Option<u32> {
    create_hero_as(world, None, load)
}

/// `CCPlayer::CreateHero` (0x0069D910): a new creature made the hero ([`World::create_hero`]: `CCCreature(id, 1, 1)`,
/// `SetIsPlayerCharacter(true)` at 0x0069DA05), then `load` lays its template, and the record where there is one, over
/// it (`LoadCreatureFromTemplate` 0x0069D790, called at 0x0069DA1E), answering whether that worked. That load answers 0
/// when `CCCreature::Load` succeeds (0x0069D8DC) and 0xF917 when the template cannot be opened or loaded (0x0069D8E8).
/// On a failure the hero is deleted (its deleting destructor, slot 0, at 0x0069DA38) and none is answered (0x0069DA3A).
/// The `SetControlled(NULL)` before it (0x0069DA2B) does nothing: `SetControlled` returns at once for no creature
/// (0x0069D554). The template's load ends in the creature's `RestoreState` (0x006A8AC0, from `LoadCreatureFromTemplate`
/// 0x0069D87B), which joins a hero its record left outside the pool as ACTIVE (0x006A8B38): so a new hero leads the
/// empty party.
pub fn create_hero_as(world: &mut World, id: Option<u32>, load: impl FnOnce(&mut World, u32) -> bool) -> Option<u32> {
    let hero = world.create_hero(id);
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

/// `CCPlayer::LoadFromSavegame` (0x0069DBB0), the game load's step 0xB (`GameModeLoading::UpdateGameLoad` 0x006C76F0,
/// the call at 0x006C7F2B), after the module's load (`CCModule::Load` 0x00605430, step 8) and the new party
/// (`CreateParty` 0x0069D200, step 10), before any area is loaded; once a game load, not on an area's.
/// - A saved game's PlayerChar struct gives the hero's id (field 0x17, 0x0069DC3C), the map's zoom and legend (16295,
///   16296: `restore_map_settings` in the app's savegame.rs) and the time played (16298, 0 where unset, with the
///   clock's whole seconds as its sample: [`World::set_clocks`]); a new game's load reads none of them (0x0069DBD9).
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
