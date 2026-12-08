//! The AI level: `CCCreature::UpdateAILevel`, `CCObject::SetAILevel` and `AIMaster`'s lists by level.

use crate::game::combat::is_creature;
use crate::game::party::membership::in_party;
use crate::game::party::selection::controlled;
use crate::world::World;
use crate::world::state::object::{Object, ObjectType};
use crate::world::state::object_table::ObjectId;

/// `CSERVERAIMASTER_AI_LEVEL_*` of the chooser: very high for the controlled, normal for a party member.
pub(crate) const AI_CONTROLLED: i32 = 4;
pub(crate) const AI_MEMBER: i32 = 3;

/// What the band adds to the chooser's base (0x007C49B0, \[C\]): band 0 +2, band 2 +1, the others 0.
fn band_bonus(band: Option<i32>) -> i32 {
    match band {
        Some(0) => 2,
        Some(2) => 1,
        _ => 0,
    }
}

/// 0x007C49B0(creature, base): a dead creature gets `base - 1` with no band read; any other the base and the band's
/// bonus; clamped to 0..4.
fn banded(world: &World, o: u32, base: i32) -> i32 {
    let band = world.creature(o).and_then(|c| c.model_levels.level);
    let n = if world.creature_dead(o) {
        base - 1
    } else {
        base + band_bonus(band)
    };
    n.clamp(0, 4)
}

/// The level `UpdateAILevel` (0x006A53E0, DAOLib dev/PARTY.md:519, lib-agent-2's note of 2026-10-23) chooses, its tests
/// in this order [C 0x006A53EB..0x006A5481]: the controlled creature 4; a creature in combat 0x007C49B0(self, 2), 2..4
/// (before the party and area tests: a member or a creature of another area in combat is not 3 or -1); an active
/// party member 3; a creature in the controlled creature's area 0x007C49B0(self, 1), 1..3; else -1 (in no list: never
/// updated). With nobody controlled the area test fails.
pub fn chosen_ai_level(world: &World, o: u32) -> i32 {
    let (Some(_), Some(c_place)) = (world.get(o), world.place(o)) else {
        return -1;
    };
    if o == controlled(world.party_state()) {
        return AI_CONTROLLED;
    }
    if world.creature(o).is_some_and(|cd| !cd.combat.state().is_out()) {
        return banded(world, o, 2);
    }
    if in_party(world, o) {
        return AI_MEMBER;
    }
    if world
        .place(controlled(world.party_state()))
        .is_some_and(|there| there.area == c_place.area)
    {
        return banded(world, o, 1);
    }
    -1
}

/// The AI level any object holds (`CCObject` +0x2B0): what `UpdateAILevel` last stored, or what a script pinned; -1 as
/// `CCObject::CCObject` (0x00699670) makes it (0x00699B0A), which a creature keeps until `UpdateAILevel` stores one; a
/// placeable, a trigger and an area of effect hold 0 from their making (`AIMaster::SetAILevel(this, 0)` in
/// `CCPlaceable::InitFields` at 0x0074EF7A, `CCTrigger::CCTrigger` at 0x0079B20B,
/// `CCAreaOfEffectObject::CCAreaOfEffectObject` at 0x007E6085) until a script sets another or it is cleared; any other
/// object -1. An object not in the world: -1.
pub fn ai_level(world: &World, o: u32) -> i32 {
    world.activity(o).map_or(-1, |c| c.ai_level.level)
}

/// Whether the engine updates a creature at all: not at level -1 (no commands, no perception;
/// PARTY.md:525).
pub fn updated(world: &World, o: u32) -> bool {
    ai_level(world, o) >= 0
}

/// `UpdateAILevel` run (CCCreature slot 85) for a creature, from where the engine runs it: SetLocation (0x00696F90:
/// `World::after_set_location`), SetCombatState (0x006AE0A0), a change of control (0x0069D540) and the party code
/// (0x006378F8), a band change (0x0069F180) [I: the callers are not exhaustive]. The chosen level goes through
/// `ForScript_SetAILevel` (CALL 0x006A5481), which keeps a script's pin, the level held and a -1's clear
/// ([`for_script_set_ai_level`]). Not a creature: nothing.
pub fn update_ai_level(world: &mut World, o: u32) {
    if !is_creature(world, o) {
        return;
    }
    let level = chosen_ai_level(world, o);
    for_script_set_ai_level(world, o, level); // CALL 0x006A5481
}

/// `AIMaster::SetAILevel` (0x0064B400): a level above 4, -1 included (an unsigned compare, 0x0064B40C), changes
/// nothing. Else the object is cleared from the level it holds ([`clear_ai_level`], the CALL at 0x0064B420, made
/// whenever +0x2B0 is not -1) and `LevelList::AddUnique` (0x0064B2B0) appends it to the new level's (`push_back`),
/// +0x2B0 then holding it. There is no test of the level already held: set again, the object goes to the end of its
/// list. So a turn that changes another object's level moves it in the pass under way: taken from a list the pass has
/// yet to walk, or put at the end of one. The guards against the level held and the pin are `ForScript_SetAILevel`'s
/// ([`for_script_set_ai_level`]).
pub(crate) fn store_ai_level(world: &mut World, o: u32, level: i32) {
    if !(0..=MAX_AI_LEVEL).contains(&level) {
        return;
    }
    clear_ai_level(world, o); // CALL 0x0064B420
    if world.get(o).is_none() {
        return;
    }
    world.slice_mut().move_level(o, -1, level);
    ccobject_set_ai_level(world, o, level); // slot 0x150, CALL EAX at 0x0064B467
}

/// `CCObject::SetAILevel` (0x00699FC0, vtable slot 0x150, which every object class inherits): the level stored in
/// +0x2B0 as given, whatever its value, with no list touched and no lock read. `AIMaster::SetAILevel`
/// ([`store_ai_level`]) and `ClearAILevel` ([`clear_ai_level`]) store through it after moving the lists; the instance
/// read (`CCObject::ReadFields`, CALL at 0x0069B18B) calls it alone.
///
/// After that lone call the object is in no list for the level it now holds (nor off the one it was in), until
/// `AIMaster::SetAILevel` or `ClearAILevel` next moves it: nothing in the frame lists an object
/// (`ai_slice::begin_frame`).
pub(crate) fn ccobject_set_ai_level(world: &mut World, o: u32, level: i32) {
    if let Some(c) = world.activity_mut(o) {
        c.ai_level.level = level; // MOV [ECX + 0x2B0], EAX at 0x00699FC4
    }
}

/// The highest AI level a list exists for (`AIMaster::SetAILevel` 0x0064B400 takes 0..=4: `CMP EDI, 4; JA` at
/// 0x0064B40C).
const MAX_AI_LEVEL: i32 = 4;

/// `AIMaster::ClearAILevel` (0x0064B240): an object at a level of 0..=4 (`CMP ESI, 4; JA` at 0x0064B24D) is erased from
/// that level's list (`LevelList::Remove` 0x0064B210, the rest keeping their order and the list's cursor +0x10 where it
/// is) and stores -1 (slot 0x150 with -1, 0x0064B277); any other held level changes nothing.
pub(crate) fn clear_ai_level(world: &mut World, o: u32) {
    let held = ai_level(world, o); // +0x2B0, read at 0x0064B247
    if !(0..=MAX_AI_LEVEL).contains(&held) {
        return;
    }
    world.slice_mut().move_level(o, held, -1);
    ccobject_set_ai_level(world, o, -1); // slot 0x150, 0x0064B277
}

/// The objects of an area in the order of its object list (+0x694, [`crate::world::World::objects_by_x`]), the area
/// itself not among them (it is not in its own list).
fn objects_of_area(world: &World, area: u32) -> Vec<u32> {
    world
        .objects_by_x(area)
        .into_iter()
        .filter(|&id| world.get(id).is_some_and(|o| o.kind != ObjectType::Area))
        .collect()
}

/// `CCArea::SetCurrent(area, current)` (0x006880E0), the new area's with `true` and the old one's with `false`, for the
/// part the script world holds: each object of the area is asked through slot 0xA4 (`CCObject::RequestAILevelUpdate`
/// 0x00695170, which runs slot 0x154, `UpdateAILevel`), in the list's order, whichever the flag is, slot 0xA4 taking
/// and dropping it (the loop at 0x006880E0 over +0x694). Its other effects are the host's, which shows the area the
/// controlled creature is in (the explored map made current, the reverb presets, the portraits, the minimap's texture);
/// the party's byte +0x4AB it clears (0x006880E0) is written there and in the party's constructor and read nowhere (the
/// stored decompiles name no reader). Called by `CCPlayer::SetControlled` (0x0069D540), by `CCArea::RemoveObject`
/// (0x0068B050) as the controlled creature leaves the area, and by `CCArea::AddObject` (0x0068BF90, at 0x0068C0CE) as
/// it is added to one.
pub(crate) fn set_current(world: &mut World, area: u32) {
    for o in objects_of_area(world, area) {
        request_ai_level_update(world, o); // slot 0xA4
    }
}

/// `CCObject::RequestAILevelUpdate` (0x00695170, slot 0xA4, its argument dropped): the object's own `UpdateAILevel`,
/// slot 0x154 (`CALL EDX` at 0x00695178): a creature's `CCCreature::UpdateAILevel` 0x006A53E0 ([`update_ai_level`]), a
/// placeable's `CCPlaceable::UpdateAILevel` 0x0074D840 ([`crate::world::objects::placeables::update_ai_level`]); any
/// other class's slot is `Stub::NoOp` (0x005BDCF0), so nothing.
pub(crate) fn request_ai_level_update(world: &mut World, o: u32) {
    match world.get(o).map(|c| c.kind) {
        Some(ObjectType::Creature) => update_ai_level(world, o),
        Some(ObjectType::Placeable) => crate::world::objects::placeables::update_ai_level(world, o),
        _ => {}
    }
}

/// `UpdateAILevel` for every creature: an area load or a change of the controlled creature's area (the exe's show/hide
/// pass 0x006AA890 and the full band pass of an area load, which run it).
pub fn update_all_ai_levels(world: &mut World) {
    let ecs = world.ecs_mut();
    let mut query = ecs.query::<(&ObjectId, &Object)>();
    let mut creatures: Vec<_> = query
        .iter(ecs)
        .filter(|(_, object)| object.kind == ObjectType::Creature)
        .map(|(id, _)| id.0)
        .collect();
    // Level changes append to the AI lists, whose order controls subsequent updates.
    creatures.sort_unstable();
    for id in creatures {
        update_ai_level(world, id);
    }
}

/// `SetAILevel` (command 222, `ScriptCommand::SETAILEVEL` 0x00659E40), on the object `GetObjectById` finds
/// (0x00659E80): -1 clears the lock (+0x2B4, 0x00659E9E) and runs the object's own `UpdateAILevel` (slot 0x154, `CALL
/// EDX` at 0x00659EA8: [`request_ai_level_update`], a creature's or a placeable's, nothing for another class). Any
/// other value goes through `ForScript_SetAILevel` (0x0064B480) and the lock is then set whatever it answered: it does
/// nothing while the lock is already set (a second pin is ignored), nothing for the level already held, and
/// `AIMaster::SetAILevel` (0x0064B400) takes only 0..=4 (an unsigned compare: another value stores nothing, though the
/// lock is set). The exe's five level lists are this stored level (`LevelList::AddUnique` 0x0064B2B0, `Remove`
/// 0x0064B210, `ClearAILevel` 0x0064B240 are the store and its undo).
pub fn set_ai_level(world: &mut World, o: u32, level: i32) {
    if world.object(o).is_none() {
        return; // JZ at 0x00659E89
    }
    let Some(c) = world.activity_mut(o) else { return };
    if level == -1 {
        c.ai_level.lock = false; // 0x00659E9E
        request_ai_level_update(world, o); // slot 0x154, CALL EDX at 0x00659EA8
        return;
    }
    for_script_set_ai_level(world, o, level); // CALL 0x0064B480 at 0x00659EC0
    if let Some(c) = world.activity_mut(o) {
        c.ai_level.lock = true; // 0x00659EC5
    }
}

/// `ScriptBackend::ForScript_SetAILevel` (0x0064B480) alone, as `Orders::Talk` (0x007F64C0) calls it on its target:
/// nothing while the lock (+0x2B4) is set or for the level held; -1 clears the level (`AIMaster::ClearAILevel`
/// 0x0064B240: a level of 0..=4 taken off its list, then slot 0x150 stores -1); 0..=4 stored (`AIMaster::SetAILevel`
/// 0x0064B400); anything else nothing. The lock is left as it is (the script command sets it after). The level held is
/// the object's +0x2B0 ([`ai_level`]): a placeable, trigger or area of effect holds 0 from its making, so 0 asked of a
/// new one keeps its place on list 0, and -1 takes it off.
pub(crate) fn for_script_set_ai_level(world: &mut World, o: u32, level: i32) {
    let Some(c) = world.activity(o) else { return };
    // ForScript_SetAILevel 0x0064B480: 0x0064B484 `cmp [eax+0x2b4], 0; jnz ret0`, 0x0064B491 `cmp [eax+0x2b0], edx;
    // jnz`.
    let locked = c.ai_level.lock;
    let held = ai_level(world, o); // +0x2B0, read at 0x0064B491
    if locked || held == level {
        return;
    }
    // ForScript_SetAILevel 0x0064B480: 0x0064B4A1 `cmp edx, -1; jnz`, then ClearAILevel 0x0064B240 (CALL at
    // 0x0064B4A7).
    if level == -1 {
        clear_ai_level(world, o); // CALL 0x0064B4A7
        return;
    }
    // ForScript_SetAILevel 0x0064B480: 0x0064B4AF `cmp edx, 4; ja ret0` (unsigned), then SetAILevel, which tests it
    // again.
    store_ai_level(world, o, level);
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::game::party::membership::ACTIVE;
    use crate::game::party::tests_support::OTHER_AREA;
    use crate::game::party::tests_support::banded_creature;
    use crate::math::Vec3;
    use crate::rendering::lod_band::set_band;
    use crate::scripting::commands::names::GET_AI_LEVEL;
    use crate::scripting::commands::names::SET_AI_LEVEL;
    use crate::scripting::commands::names::SET_COMBAT_STATE;
    use crate::scripting::commands::names::SET_FOLLOWER_STATE;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value::Int as I;
    use crate::scripting::value::Value::Object as O;
    use crate::test_support::call;

    /// The hero's area.
    fn hero_area(w: &World) -> u32 {
        w.place(w.hero()).unwrap().area
    }

    /// Fixture: a living placeable (health 1) in `area`.
    fn living_placeable(w: &mut World, area: u32) -> u32 {
        let p = w.add(ObjectType::Placeable, "p", "", area, Vec3::ZERO);
        w.placeable_mut(p).unwrap().durability.health = 1;
        p
    }

    /// Creatures in the hero's area holding no level (+0x2B0 -1) and in no list: placed, they were given one
    /// (SetLocation 0x00696F90 runs `UpdateAILevel`), which `ClearAILevel` (0x0064B240) takes back.
    pub(crate) fn unlevelled(w: &mut World, n: usize) -> Vec<u32> {
        let here = hero_area(w);
        (0..n)
            .map(|i| {
                let id = w.add(ObjectType::Creature, &format!("u{i}"), "", here, Vec3::ZERO);
                clear_ai_level(w, id);
                id
            })
            .collect()
    }

    #[test]
    fn updating_all_levels_appends_in_id_order_for_saved_ids() {
        let mut w = World::default();
        let here = hero_area(&w);
        let mut ids = Vec::new();
        for id in [900, 700, 800] {
            let id = w.add_as(Some(id), ObjectType::Creature, "", "", here, Vec3::ZERO);
            clear_ai_level(&mut w, id);
            ids.push(id);
        }
        update_all_ai_levels(&mut w);
        let listed: Vec<_> = w
            .slice()
            .list(1)
            .iter()
            .copied()
            .filter(|id| ids.contains(id))
            .collect();
        assert_eq!(listed, [700, 800, 900]);
    }

    /// The five level lists as they stand.
    fn all_lists(w: &World) -> Vec<Vec<u32>> {
        (0..5).map(|l| w.slice().list(l).to_vec()).collect()
    }

    /// `CCArea::SetCurrent` (0x006880E0) walks the area's list (+0x694): by current x, as every `OnPositionChanged`
    /// (0x00697AE0) re-sorts it with `ResortObjectByX` (0x0067F660), and of equal x the later joiner first, as
    /// `AddToObjectLists` (0x00682450) inserts it by `FindObjectIndexByX` (0x006824AB); the area is not in its own
    /// list.
    #[test]
    fn set_current_0x006880e0_walks_the_area_list_in_its_order() {
        /// Fixture: the x the first two joiners share.
        const SHARED_X: f32 = 5.0;
        /// Fixture: where the third joins, past the others.
        const FAR_X: f32 = 9.0;
        /// Fixture: where the third then moves, before the others and behind the hero (at 0).
        const NEAR_X: f32 = 1.0;
        let (mut w, area) = crate::test_support::world();
        let hero = w.hero();
        let first = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(SHARED_X, 0.0, 0.0));
        let second = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(SHARED_X, 3.0, 0.0));
        let moved = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(FAR_X, 0.0, 0.0));
        assert_eq!(objects_of_area(&w, area), [hero, second, first, moved]);
        w.place_mut(moved).unwrap().position = Vec3::new(NEAR_X, 0.0, 0.0);
        assert_eq!(objects_of_area(&w, area), [hero, moved, second, first]);
    }

    /// `CCObject::SetAILevel` 0x00699FC0 moves no list: `AIMaster::SetAILevel` (0x0064B400, slot 0x150 at 0x0064B467)
    /// and `ClearAILevel` (0x0064B240, slot 0x150 at 0x0064B277) move the lists and store through it, the level held
    /// and the list agreeing after each; the instance read's lone call (0x0069B18B) stores the level and appends to no
    /// list.
    #[test]
    fn set_ai_level_0x00699fc0_the_store_itself_moves_no_list() {
        let mut w = World::default();
        let c = unlevelled(&mut w, 1)[0];
        for_script_set_ai_level(&mut w, c, 1);
        assert_eq!((ai_level(&w, c), w.slice().list(1)), (1, &[c][..]));
        for_script_set_ai_level(&mut w, c, 2);
        assert_eq!(ai_level(&w, c), 2);
        assert!(w.slice().list(1).is_empty());
        assert_eq!(w.slice().list(2), &[c]);
        for_script_set_ai_level(&mut w, c, -1);
        assert_eq!(ai_level(&w, c), -1);
        assert!(w.slice().list(2).is_empty());
        let read = crate::world::area::InstanceReactions {
            ai_level: Some(3),
            ..Default::default()
        };
        w.read_instance_reactions(c, &read);
        assert_eq!(ai_level(&w, c), 3);
        assert!(w.slice().list(3).is_empty(), "the store appends to no list");
    }

    /// The stored level (+0x2B0) has three writers: `CCObject`'s constructor (-1, 0x00699B0A), its copy (0x00751A3F)
    /// and `CCObject::SetAILevel` (0x00699FC4), the body of slot +0x150, which `AIMaster::SetAILevel` (0x0064B467),
    /// `ClearAILevel` (0x0064B27B) and `CCObject::ReadFields` (0x0069AAD0, the call at 0x0069B18B) call. The read
    /// stores the instance's AILevel alone and sets the lock (+0x2B4, 0x0069B18D); what follows in the load,
    /// `CCCreature::RestoreState` (0x006A8AC0) and the creature's placing, runs `UpdateAILevel`, whose
    /// `ForScript_SetAILevel` (0x0064B480) returns at the lock, as a script's SetAILevel with a level does: the object
    /// holds its level on no list while the lock stands.
    #[test]
    fn read_fields_0x0069aad0_leaves_a_locked_level_on_no_list() {
        let mut w = World::default();
        let c = unlevelled(&mut w, 1)[0];
        let read = crate::world::area::InstanceReactions {
            ai_level: Some(3),
            ..Default::default()
        };
        w.read_instance_reactions(c, &read);
        update_ai_level(&mut w, c);
        set_ai_level(&mut w, c, 2);
        assert_eq!(ai_level(&w, c), 3);
        assert!((0..5).all(|level| !w.slice().list(level).contains(&c)));
    }

    /// `JNZ` at 0x0064B48B: with the lock set, no level asked changes the one held or its list.
    #[test]
    fn for_script_set_ai_level_0x0064b480_the_lock_holds_every_level() {
        let mut w = World::default();
        let c = unlevelled(&mut w, 1)[0];
        for_script_set_ai_level(&mut w, c, 2);
        w.activity_mut(c).unwrap().ai_level.lock = true;
        for level in [0, 3, 4, -1] {
            for_script_set_ai_level(&mut w, c, level);
            assert_eq!(ai_level(&w, c), 2, "{level}");
            assert_eq!(w.slice().list(2), &[c], "{level}");
        }
    }

    /// `JNZ` at 0x0064B497: the level held asked again returns before `AIMaster::SetAILevel`, so the object keeps its
    /// place in its list (SetAILevel itself would put it at the end).
    #[test]
    fn for_script_set_ai_level_0x0064b480_the_level_held_keeps_its_place() {
        let mut w = World::default();
        let ids = unlevelled(&mut w, 2);
        let (a, b) = (ids[0], ids[1]);
        for_script_set_ai_level(&mut w, a, 2);
        for_script_set_ai_level(&mut w, b, 2);
        assert_eq!(w.slice().list(2), &[a, b]);
        for_script_set_ai_level(&mut w, a, 2);
        assert_eq!(w.slice().list(2), &[a, b]);
        assert_eq!(ai_level(&w, a), 2);
    }

    /// The level held is +0x2B0, 0 for a placeable from its making (0x0074EF7A): 0 asked of a new one is the level
    /// held, and its place on list 0 is kept.
    #[test]
    fn for_script_set_ai_level_0x0064b480_a_new_placeable_already_holds_0() {
        let (mut w, here) = crate::test_support::world();
        let p = w.add(ObjectType::Placeable, "p", "", here, Vec3::ZERO);
        let q = w.add(ObjectType::Placeable, "q", "", here, Vec3::ZERO);
        crate::ai::ai_slice::begin_frame(&mut w, 16.0, false);
        let before = w.slice().list(0).to_vec();
        assert!(before.contains(&p) && before.contains(&q));
        for_script_set_ai_level(&mut w, p, 0);
        assert_eq!(w.slice().list(0), before.as_slice());
        assert_eq!(ai_level(&w, p), 0);
    }

    /// 0x0064B4A1, ClearAILevel (CALL 0x0064B4A7): -1 takes the object off its list and leaves it at -1.
    #[test]
    fn for_script_set_ai_level_0x0064b480_minus_1_clears_the_level() {
        let mut w = World::default();
        let ids = unlevelled(&mut w, 2);
        let (a, b) = (ids[0], ids[1]);
        for_script_set_ai_level(&mut w, a, 3);
        for_script_set_ai_level(&mut w, b, 3);
        for_script_set_ai_level(&mut w, a, -1);
        assert_eq!(ai_level(&w, a), -1);
        assert_eq!(w.slice().list(3), &[b]);
    }

    /// `JMP 0x0064B400`: a new level of 0..=4 is stored, the object leaving its old list for the end of the new one.
    #[test]
    fn for_script_set_ai_level_0x0064b480_a_new_level_moves_to_the_end_of_its_list() {
        let mut w = World::default();
        let ids = unlevelled(&mut w, 2);
        let (a, b) = (ids[0], ids[1]);
        // The two alone, in their list's order (the controlled hero holds 4 too).
        let ours = |w: &World, level: usize| {
            w.slice()
                .list(level)
                .iter()
                .copied()
                .filter(|o| [a, b].contains(o))
                .collect::<Vec<_>>()
        };
        for_script_set_ai_level(&mut w, a, 1);
        for_script_set_ai_level(&mut w, b, 4);
        for_script_set_ai_level(&mut w, a, 4);
        assert_eq!(ai_level(&w, a), 4);
        assert!(ours(&w, 1).is_empty());
        assert_eq!(ours(&w, 4), [b, a]);
        assert_eq!(w.slice().list(4).last(), Some(&a), "at the end of the list");
        for_script_set_ai_level(&mut w, a, 0);
        assert_eq!(ours(&w, 0), [a]);
        assert_eq!(ours(&w, 4), [b]);
    }

    /// `CMP EDX, 4; JA` at 0x0064B4AF is unsigned: past 4, and a negative other than -1, change nothing.
    #[test]
    fn for_script_set_ai_level_0x0064b480_past_4_or_another_negative_changes_nothing() {
        let mut w = World::default();
        let c = unlevelled(&mut w, 1)[0];
        for_script_set_ai_level(&mut w, c, 3);
        for level in [5, 100, -2, i32::MIN, i32::MAX] {
            for_script_set_ai_level(&mut w, c, level);
            assert_eq!(ai_level(&w, c), 3, "{level}");
            assert_eq!(w.slice().list(3), &[c], "{level}");
        }
    }

    /// The lock is not the function's: it leaves it unset. The script command SetAILevel (0x00659E40) sets it after the
    /// call whatever the call did, so a level past 4 pins the one held, and -1 unsets it.
    #[test]
    fn for_script_set_ai_level_0x0064b480_leaves_the_lock_to_the_script_command() {
        let mut w = World::default();
        let hero = w.hero();
        let c = unlevelled(&mut w, 1)[0];
        for_script_set_ai_level(&mut w, c, 2);
        assert!(!w.activity(c).unwrap().ai_level.lock);
        call(&mut w, hero, SET_AI_LEVEL, &[O(c), I(7)]);
        assert!(w.activity(c).unwrap().ai_level.lock);
        assert_eq!(ai_level(&w, c), 2);
        call(&mut w, hero, SET_AI_LEVEL, &[O(c), I(3)]);
        assert_eq!(ai_level(&w, c), 2, "pinned");
        call(&mut w, hero, SET_AI_LEVEL, &[O(c), I(-1)]);
        assert!(!w.activity(c).unwrap().ai_level.lock);
    }

    /// SETAILEVEL (0x00659E40) with -1: the lock cleared (0x00659E9E) and the object's own UpdateAILevel run (slot
    /// 0x154 at 0x00659EA8). A pinned creature in the hero's area takes the level 1 the engine chooses; a pinned
    /// placeable runs `CCPlaceable::UpdateAILevel` 0x0074D840 and takes the 1 a placeable in the controlled creature's
    /// area is given; an item, whose slot 0x154 is `Stub::NoOp` (0x005BDCF0), is only unlocked and keeps its level.
    #[test]
    fn setailevel_0x00659e40_minus_1_unlocks_and_lets_the_object_choose() {
        struct Case {
            name: &'static str,
            kind: ObjectType,
            pinned: i32,
            after: i32,
        }
        let cases = [
            Case {
                name: "a creature chooses",
                kind: ObjectType::Creature,
                pinned: 4,
                after: 1,
            },
            Case {
                name: "a placeable chooses",
                kind: ObjectType::Placeable,
                pinned: 3,
                after: 1,
            },
            Case {
                name: "another class only unlocks",
                kind: ObjectType::Item,
                pinned: 2,
                after: 2,
            },
        ];
        for case in cases {
            let mut w = World::default();
            let hero = w.hero();
            let here = hero_area(&w);
            let o = w.add(case.kind, "o", "", here, Vec3::ZERO);
            if let Some(h) = w.placeable_mut(o) {
                h.durability.health = 1;
            }
            call(&mut w, hero, SET_AI_LEVEL, &[O(o), I(case.pinned)]);
            assert_eq!(ai_level(&w, o), case.pinned, "{}", case.name);
            assert!(w.activity(o).unwrap().ai_level.lock, "{}", case.name);
            call(&mut w, hero, SET_AI_LEVEL, &[O(o), I(-1)]);
            assert!(!w.activity(o).unwrap().ai_level.lock, "{}", case.name);
            assert_eq!(ai_level(&w, o), case.after, "{}", case.name);
        }
    }

    /// Another value goes through ForScript_SetAILevel (CALL at 0x00659EC0): 0..=4 stored on an unlocked object. The
    /// command pushes nothing (0x00659ECF returns with the stack as popped), found object or not, -1 or not.
    #[test]
    fn setailevel_0x00659e40_a_level_is_stored_and_nothing_pushed() {
        let mut w = World::default();
        let hero = w.hero();
        for level in 0..=4 {
            let c = unlevelled(&mut w, 1)[0];
            assert!(call(&mut w, hero, SET_AI_LEVEL, &[O(c), I(level)]).is_empty());
            assert_eq!(ai_level(&w, c), level);
            assert_eq!(w.slice().list(level as usize).last(), Some(&c));
            assert!(call(&mut w, hero, SET_AI_LEVEL, &[O(c), I(-1)]).is_empty());
        }
        assert!(call(&mut w, hero, SET_AI_LEVEL, &[O(OBJECT_INVALID), I(2)]).is_empty());
    }

    /// 0x00659EC5: the lock is set after any value but -1, whatever was stored: past 4 stores nothing yet locks.
    #[test]
    fn setailevel_0x00659e40_any_other_value_locks() {
        let mut w = World::default();
        let hero = w.hero();
        for level in [2, 5, 100, -2] {
            let c = unlevelled(&mut w, 1)[0];
            call(&mut w, hero, SET_AI_LEVEL, &[O(c), I(level)]);
            assert!(w.activity(c).unwrap().ai_level.lock, "{level}");
        }
        let c = unlevelled(&mut w, 1)[0];
        call(&mut w, hero, SET_AI_LEVEL, &[O(c), I(9)]);
        assert_eq!(ai_level(&w, c), -1, "nothing stored");
        call(&mut w, hero, SET_AI_LEVEL, &[O(c), I(2)]);
        assert_eq!(ai_level(&w, c), -1, "the lock holds");
    }

    /// The first pin holds against a second and the engine's update (ForScript_SetAILevel's lock test, 0x0064B48B)
    /// until -1.
    #[test]
    fn setailevel_0x00659e40_the_first_pin_holds_until_minus_1() {
        let mut w = World::default();
        let hero = w.hero();
        let here = hero_area(&w);
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        call(&mut w, hero, SET_AI_LEVEL, &[O(c), I(0)]);
        call(&mut w, hero, SET_AI_LEVEL, &[O(c), I(3)]);
        update_ai_level(&mut w, c);
        assert_eq!(ai_level(&w, c), 0);
        call(&mut w, hero, SET_AI_LEVEL, &[O(c), I(-1)]);
        call(&mut w, hero, SET_AI_LEVEL, &[O(c), I(3)]);
        assert_eq!(ai_level(&w, c), 3);
    }

    /// `GetObjectById` (CALL 0x005D5BE0 at 0x00659E80) finds no area, module or party, and nothing for an unknown id
    /// (JZ 0x00659E89): no level and no lock is given.
    #[test]
    fn setailevel_0x00659e40_an_id_get_object_by_id_misses_changes_nothing() {
        let mut w = World::default();
        let hero = w.hero();
        let module = w.module();
        let party = w.party();
        let area = w.add(ObjectType::Area, "a", "a", module, Vec3::ZERO);
        assert!(w.get(area).is_some());
        for o in [area, module, party] {
            if w.get(o).is_none() {
                continue; // a world that holds no such object has nothing to change
            }
            let before = ai_level(&w, o);
            for level in [2, -1] {
                call(&mut w, hero, SET_AI_LEVEL, &[O(o), I(level)]);
                assert_eq!(ai_level(&w, o), before, "{o} {level}");
                assert!(!w.activity(o).unwrap().ai_level.lock, "{o} {level}");
            }
        }
        assert!(call(&mut w, hero, SET_AI_LEVEL, &[O(9999), I(2)]).is_empty());
        assert!(w.get(9999).is_none());
    }

    /// The levels in the exe's order (0x006A53E0, PARTY.md:519-526): controlled 4, combat 2 + band before the party and
    /// the area, a member 3, the area 1 + band, else -1; SetAILevel pins until a -1.
    #[test]
    fn ai_levels_in_the_exes_order() {
        let mut w = World::default();
        let hero = w.hero();
        let here = hero_area(&w);
        let near = w.add(ObjectType::Creature, "n", "", here, Vec3::ZERO);
        let far = w.add(ObjectType::Creature, "f", "", OTHER_AREA, Vec3::ZERO);
        let member = w.add(ObjectType::Creature, "m", "", here, Vec3::ZERO);
        call(&mut w, hero, SET_FOLLOWER_STATE, &[O(member), I(ACTIVE)]);
        assert_eq!(ai_level(&w, hero), 4);
        assert_eq!(ai_level(&w, near), 1);
        assert_eq!(ai_level(&w, far), -1);
        assert_eq!(ai_level(&w, member), 3);
        assert!(updated(&w, near) && !updated(&w, far));
        // The band adds 2 (0) or 1 (2) and is handed at once to the level.
        set_band(&mut w, near, Some(0));
        assert_eq!(ai_level(&w, near), 3);
        set_band(&mut w, near, Some(2));
        assert_eq!(ai_level(&w, near), 2);
        set_band(&mut w, near, Some(3));
        assert_eq!(ai_level(&w, near), 1);
        // Combat comes before the party and the area tests: a member 2..4, a creature of another area not -1.
        call(&mut w, hero, SET_COMBAT_STATE, &[O(member), I(1)]);
        assert_eq!(ai_level(&w, member), 2);
        set_band(&mut w, member, Some(0));
        assert_eq!(ai_level(&w, member), 4);
        call(&mut w, hero, SET_COMBAT_STATE, &[O(far), I(1)]);
        assert_eq!(ai_level(&w, far), 2);
        // Out of combat again, band 0: 1 + 2.
        call(&mut w, hero, SET_COMBAT_STATE, &[O(near), I(0)]);
        set_band(&mut w, near, Some(0));
        assert_eq!(call(&mut w, hero, GET_AI_LEVEL, &[O(near)]), [I(3)]);
        // A pin holds against the events, -1 chooses again.
        call(&mut w, hero, SET_AI_LEVEL, &[O(near), I(0)]);
        set_band(&mut w, near, Some(2));
        assert_eq!(ai_level(&w, near), 0);
        call(&mut w, hero, SET_AI_LEVEL, &[O(near), I(-1)]);
        assert_eq!(ai_level(&w, near), 2);
    }

    /// 0x007C49B0(creature, base), for a creature of the hero's area, alive or dead, in combat (base 2) or not (base
    /// 1), drawn at a band's level (none is the level -1, which the model holds for no band with no level free,
    /// 0x00A5D5D0).
    #[test]
    fn adjust_ai_level_for_band_0x007c49b0() {
        struct Case {
            name: &'static str,
            dead: bool,
            in_combat: bool,
            band: Option<i32>,
            level: i32,
        }
        let case = |name, dead, in_combat, band, level| Case {
            name,
            dead,
            in_combat,
            band,
            level,
        };
        let mut cases = Vec::new();
        // 0x007C49C8 / 0x007C49E9: a dead creature is one under its base, whatever its band (the JNZ at 0x007C49C8
        // jumps past the holder's slot 0x64 call at 0x007C49D3).
        for band in [None, Some(0), Some(2), Some(3)] {
            cases.push(case("dead is base less one", true, true, band, 1));
        }
        cases.extend([
            // 0x007C49D8 -> 0x007C49E4: a living creature drawn at level 0 is two over its base.
            case("level zero adds two", false, false, Some(0), 3),
            // 0x007C49DA..0x007C49DF: a living creature drawn at level 2 is one over its base.
            case("level two adds one", false, false, Some(2), 2),
            case("level two adds one in combat", false, true, Some(2), 3),
            // 0x007C49DD: any other level (3, or none: -1) adds nothing.
            case("level three adds nothing", false, false, Some(3), 1),
            case("no level adds nothing", false, false, None, 1),
            case("level three adds nothing in combat", false, true, Some(3), 2),
            case("no level adds nothing in combat", false, true, None, 2),
            // 0x007C49EE..0x007C49F7: a result at or under 0 is 0; a dead creature at base 1 is at 0, not -1 (which
            // would be "never updated").
            case("floors at zero", true, false, Some(0), 0),
            case("floors at zero with no level", true, false, None, 0),
            // 0x007C49F9..0x007C49FF: a result of 4 or more is 4; a living creature in combat (base 2) at level 0 is
            // at 4.
            case("caps at four", false, true, Some(0), 4),
        ]);
        for case in cases {
            let mut w = World::default();
            let c = banded_creature(&mut w);
            w.set_dead_for_test(c, case.dead);
            if case.in_combat {
                w.creature_data_mut(c)
                    .combat
                    .set_state(crate::game::combat::combat_data::CombatState::InCombat);
            }
            if case.band.is_none() {
                w.model_state_mut(c).unwrap().unavailable_levels = crate::rendering::model_lod_level::MODEL_LEVELS;
            }
            set_band(&mut w, c, case.band);
            assert_eq!(chosen_ai_level(&w, c), case.level, "{} {:?}", case.name, case.band);
        }
    }

    /// The level is stored and changes only where the engine runs UpdateAILevel: a state written behind its back is not
    /// seen until one of them.
    #[test]
    fn the_stored_level_changes_at_the_events() {
        let mut w = World::default();
        let here = hero_area(&w);
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        assert_eq!(ai_level(&w, c), 1);
        w.put_in_area(c, OTHER_AREA);
        assert_eq!(ai_level(&w, c), 1);
        update_ai_level(&mut w, c);
        assert_eq!(ai_level(&w, c), -1);
    }

    /// `CCPlaceable::UpdateAILevel` (0x0074D840): a dead placeable (`ForScript_IsDead` 0x00695300, health at or below
    /// 0; the JNZ at 0x0074D879) in the controlled creature's area is at level 0, not 1.
    #[test]
    fn update_ai_level_0x0074d840_a_dead_placeable_in_the_controlled_area_is_at_0() {
        let mut w = World::default();
        let here = hero_area(&w);
        let plate = living_placeable(&mut w, here);
        w.placeable_mut(plate).unwrap().durability.health = 0;
        crate::world::objects::placeables::update_ai_level(&mut w, plate);
        assert_eq!(ai_level(&w, plate), 0);
    }

    /// `CCPlaceable::UpdateAILevel` (0x0074D840): an inactive placeable (IsActive false, 0x0074D86C) keeps the -1 set
    /// at 0x0074D847, alive and in the controlled creature's area though it is; `ForScript_SetAILevel` takes it off its
    /// level.
    #[test]
    fn update_ai_level_0x0074d840_an_inactive_placeable_is_at_minus_1() {
        let mut w = World::default();
        let here = hero_area(&w);
        let plate = living_placeable(&mut w, here);
        crate::world::objects::placeables::update_ai_level(&mut w, plate);
        assert_eq!(ai_level(&w, plate), 1);
        w.activity_mut(plate).unwrap().active = false;
        crate::world::objects::placeables::update_ai_level(&mut w, plate);
        assert_eq!(ai_level(&w, plate), -1);
    }

    /// `CCPlaceable::UpdateAILevel` (0x0074D840) is a placeable's own: `GetPlaceableById` of the object's id must give
    /// the object back (0x0074D85B), so a creature handed to it keeps the level it holds.
    #[test]
    fn update_ai_level_0x0074d840_leaves_anything_but_a_placeable() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "", OTHER_AREA, Vec3::ZERO);
        let before = ai_level(&w, c);
        crate::world::objects::placeables::update_ai_level(&mut w, c);
        assert_eq!(ai_level(&w, c), before);
    }

    /// `CCObject::RequestAILevelUpdate` (0x00695170) on a creature runs its slot 0x154 (`CALL EDX` at 0x00695178),
    /// `CCCreature::UpdateAILevel` 0x006A53E0: a creature of the controlled creature's area, no band, takes level 1.
    #[test]
    fn request_ai_level_update_0x00695170_a_creature_takes_its_chosen_level() {
        let mut w = World::default();
        let here = hero_area(&w);
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        w.activity_mut(c).unwrap().ai_level.level = 3;
        request_ai_level_update(&mut w, c);
        assert_eq!(ai_level(&w, c), 1);
        assert_eq!(ai_level(&w, c), chosen_ai_level(&w, c));
    }

    /// `CCObject::RequestAILevelUpdate` (0x00695170) on a placeable runs `CCPlaceable::UpdateAILevel` 0x0074D840 (as
    /// `SetLocation` does, 0x00697042): 1 in the controlled creature's area (the answer the CALL at 0x0074D8AE hands
    /// `ForScript_SetAILevel`), 0 in another, a script's lock (+0x2B4) kept.
    #[test]
    fn request_ai_level_update_0x00695170_a_placeable_takes_1_here_and_0_elsewhere() {
        let (mut w, here) = crate::test_support::world();
        let p = living_placeable(&mut w, here);
        w.activity_mut(p).unwrap().ai_level.level = 0;
        request_ai_level_update(&mut w, p);
        assert_eq!(ai_level(&w, p), 1);
        w.put_in_area(p, OTHER_AREA);
        request_ai_level_update(&mut w, p);
        assert_eq!(ai_level(&w, p), 0);
        w.activity_mut(p).unwrap().ai_level.lock = true;
        w.put_in_area(p, here);
        request_ai_level_update(&mut w, p);
        assert_eq!(ai_level(&w, p), 0, "the lock holds");
    }

    /// `CCObject::RequestAILevelUpdate` (0x00695170) on any other object: its slot 0x154 is `Stub::NoOp` (0x005BDCF0),
    /// so a trigger keeps its level and no list changes.
    #[test]
    fn request_ai_level_update_0x00695170_another_object_changes_nothing() {
        let mut w = World::default();
        let here = hero_area(&w);
        let t = w.add(ObjectType::Trigger, "t", "", here, Vec3::ZERO);
        w.activity_mut(t).unwrap().ai_level.level = 2;
        let before = all_lists(&w);
        request_ai_level_update(&mut w, t);
        assert_eq!(ai_level(&w, t), 2);
        assert_eq!(all_lists(&w), before);
    }

    /// `CCArea::SetCurrent` (0x006880E0) asks each object of the area through slot 0xA4 (`RequestAILevelUpdate`
    /// 0x00695170): the area's placeable has its level chosen again as well as its creature. `RequestAILevelUpdate`
    /// reads nothing of its argument (`RET 0x4`), so `SetCurrent` does the same for the new area's `true` and the old
    /// one's `false`: asking an area again changes nothing.
    #[test]
    fn set_current_0x006880e0_updates_the_areas_placeables_too_whatever_the_flag() {
        let (mut w, here) = crate::test_support::world();
        let p = living_placeable(&mut w, here);
        let c = w.add(ObjectType::Creature, "c", "", here, Vec3::ZERO);
        w.activity_mut(p).unwrap().ai_level.level = 0;
        w.activity_mut(c).unwrap().ai_level.level = 3;
        set_current(&mut w, here);
        assert_eq!(ai_level(&w, p), 1);
        assert_eq!(ai_level(&w, c), 1);
        let once = (ai_level(&w, p), ai_level(&w, c), all_lists(&w));
        set_current(&mut w, here);
        assert_eq!((ai_level(&w, p), ai_level(&w, c), all_lists(&w)), once);
    }

    /// `AIMaster::ClearAILevel` (0x0064B240): an object at a level of 0..=4 is erased from that level's list
    /// (`LevelList::Remove` 0x0064B210, CALL at 0x0064B263), the others on it keeping their order; it then stores -1
    /// through slot 0x150 (CALL at 0x0064B27B): the object is no longer updated.
    #[test]
    fn clear_ai_level_0x0064b240_erases_the_object_from_its_list_in_order_and_leaves_it_at_minus_1() {
        let mut w = World::default();
        let ids = unlevelled(&mut w, 3);
        for &id in &ids {
            store_ai_level(&mut w, id, 2);
        }
        assert_eq!(w.slice().list(2), ids.as_slice());
        assert!(updated(&w, ids[1]));
        clear_ai_level(&mut w, ids[1]);
        assert_eq!(w.slice().list(2), &[ids[0], ids[2]]);
        assert!((0..5).all(|l| !w.slice().list(l).contains(&ids[1])));
        assert_eq!(ai_level(&w, ids[1]), -1);
        assert!(!updated(&w, ids[1]));
    }

    /// `LevelList::Remove` (0x0064B210) answers 1 whether or not the id was listed (MOV EAX,1 at 0x0064B22D), so
    /// `ClearAILevel` (0x0064B240) stores -1 (the `JNZ` at 0x0064B26D never taken) for an object holding a level its
    /// list does not have.
    #[test]
    fn clear_ai_level_0x0064b240_stores_minus_1_though_the_list_lacks_the_object() {
        let mut w = World::default();
        let ids = unlevelled(&mut w, 1);
        w.activity_mut(ids[0]).unwrap().ai_level.level = 1;
        assert!(w.slice().list(1).is_empty(), "held but not listed");
        clear_ai_level(&mut w, ids[0]);
        assert_eq!(ai_level(&w, ids[0]), -1);
    }

    /// `AIMaster::ClearAILevel` (0x0064B240) of an object holding a level outside 0..=4 (`CMP ESI, 4; JA` at
    /// 0x0064B24D, unsigned, -1 included) returns 0 untouched: its level and every list stay as they were.
    #[test]
    fn clear_ai_level_0x0064b240_a_level_outside_0_to_4_changes_nothing() {
        let mut w = World::default();
        let ids = unlevelled(&mut w, 2);
        store_ai_level(&mut w, ids[1], 2);
        let before = all_lists(&w);
        clear_ai_level(&mut w, ids[0]);
        assert_eq!(ai_level(&w, ids[0]), -1);
        assert_eq!(all_lists(&w), before);
        w.activity_mut(ids[0]).unwrap().ai_level.level = MAX_AI_LEVEL + 1;
        clear_ai_level(&mut w, ids[0]);
        assert_eq!(ai_level(&w, ids[0]), MAX_AI_LEVEL + 1);
        assert_eq!(all_lists(&w), before);
    }

    /// A placeable, a trigger and an area of effect hold level 0 from their making (`SetAILevel(this, 0)` in
    /// `CCPlaceable::InitFields` at 0x0074EF7A, 0x0079B20B and 0x007E6085), so `AIMaster::ClearAILevel` (0x0064B240),
    /// alone or as ForScript_SetAILevel's -1 (0x0064B4A1: -1 is not the level held), takes each off list 0 and leaves
    /// it at -1, where a later frame does not list it again.
    #[test]
    fn clear_ai_level_0x0064b240_takes_a_new_placeable_trigger_and_area_of_effect_off_level_0() {
        for by_script in [false, true] {
            let (mut w, here) = crate::test_support::world();
            let made: Vec<u32> = [ObjectType::Placeable, ObjectType::Trigger, ObjectType::AreaOfEffect]
                .into_iter()
                .map(|kind| w.add(kind, "o", "", here, Vec3::ZERO))
                .collect();
            crate::ai::ai_slice::begin_frame(&mut w, 16.0, false);
            for &o in &made {
                assert_eq!(ai_level(&w, o), 0, "{o}");
                assert!(w.slice().list(0).contains(&o), "{o} made at level 0");
                if by_script {
                    for_script_set_ai_level(&mut w, o, -1);
                } else {
                    clear_ai_level(&mut w, o);
                }
                assert_eq!(ai_level(&w, o), -1, "{o}");
                assert!(!w.slice().list(0).contains(&o), "{o}");
            }
            crate::ai::ai_slice::begin_frame(&mut w, 16.0, false);
            assert!(made.iter().all(|o| !w.slice().list(0).contains(o)));
        }
    }

    /// `AIMaster::SetAILevel` (0x0064B400) clears the level held before it lists the new one (CALL at 0x0064B420),
    /// reading the same +0x2B0: a new placeable moved to level 2 leaves list 0, on which it was made.
    #[test]
    fn clear_ai_level_0x0064b240_set_ai_level_moves_a_new_placeable_off_level_0() {
        let (mut w, here) = crate::test_support::world();
        let p = w.add(ObjectType::Placeable, "p", "", here, Vec3::ZERO);
        crate::ai::ai_slice::begin_frame(&mut w, 16.0, false);
        assert!(w.slice().list(0).contains(&p), "made at level 0");
        store_ai_level(&mut w, p, 2);
        assert!(!w.slice().list(0).contains(&p));
        assert_eq!(w.slice().list(2), &[p]);
        assert_eq!(ai_level(&w, p), 2);
    }

    /// `AIMaster::SetAILevel` (0x0064B400): `CMP EDI, 4; JA` at 0x0064B40C is unsigned, so a level above 4 and -1 alike
    /// return 0 before anything is touched: the object keeps its level and its place, no list changes. A null object
    /// (`TEST ESI, ESI; JZ` at 0x0064B414) returns 0 too.
    #[test]
    fn set_ai_level_0x0064b400_a_level_past_4_or_minus_1_or_no_object_changes_nothing() {
        let mut w = World::default();
        let ids = unlevelled(&mut w, 2);
        let (a, b) = (ids[0], ids[1]);
        store_ai_level(&mut w, a, 2);
        store_ai_level(&mut w, b, 2);
        let before = all_lists(&w);
        for level in [MAX_AI_LEVEL + 1, -1] {
            store_ai_level(&mut w, a, level);
            assert_eq!(ai_level(&w, a), 2);
            assert_eq!(all_lists(&w), before);
        }
        store_ai_level(&mut w, OBJECT_INVALID, 1);
        assert_eq!(all_lists(&w), before);
    }

    /// An object holding a level of 0..=4 is cleared from it first (`ClearAILevel`, CALL at 0x0064B420): it is listed
    /// at the new level only, the rest of the old list keeping their order. It is appended to the end of the new
    /// level's list (`AddUnique` 0x0064B451, a `push_back`), after those there in their order, and the level is stored
    /// on it (slot 0x150, CALL at 0x0064B467).
    #[test]
    fn set_ai_level_0x0064b400_moves_the_object_to_the_end_of_the_new_list() {
        let mut w = World::default();
        let ids = unlevelled(&mut w, 3);
        let (a, b, c) = (ids[0], ids[1], ids[2]);
        for id in [a, b, c] {
            store_ai_level(&mut w, id, 1);
        }
        store_ai_level(&mut w, b, 3);
        assert_eq!(w.slice().list(1), &[a, c]);
        assert_eq!(w.slice().list(3), &[b]);
        assert_eq!(ai_level(&w, b), 3);
        store_ai_level(&mut w, a, 3);
        assert_eq!(w.slice().list(3), &[b, a]);
        assert_eq!(ai_level(&w, a), 3);
    }

    /// The only test of +0x2B0 is against -1 (0x0064B416): set to the level it holds, the object is cleared
    /// (0x0064B420) and appended again (0x0064B451), so it goes to the end of its own list.
    #[test]
    fn set_ai_level_0x0064b400_the_level_held_set_again_goes_to_the_end() {
        let mut w = World::default();
        let ids = unlevelled(&mut w, 3);
        let (a, b, c) = (ids[0], ids[1], ids[2]);
        for id in [a, b, c] {
            store_ai_level(&mut w, id, 2);
        }
        store_ai_level(&mut w, a, 2);
        assert_eq!(w.slice().list(2), &[b, c, a]);
        assert_eq!(ai_level(&w, a), 2);
    }
}
