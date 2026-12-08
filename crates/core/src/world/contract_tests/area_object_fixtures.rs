//! Area membership, object lists, teams, and tag searches.

use super::{area, bare_world, call, functions, object, object_of, text, world};
use crate::math::Vec3;
use crate::scripting::value::Value;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// A module with two areas, "a" and "b", and the hero, alive and controlled, standing in "a": (world, hero, a, b), the
/// queue emptied.
pub(super) fn two_areas() -> (World, u32, u32, u32) {
    let (mut w, a) = world();
    let b = area(&mut w, "b");
    let hero = w.hero();
    w.set_dead_for_test(hero, false);
    assert!(crate::game::party::selection::set_selection_list(&mut w, &[hero], true));
    w.take_due_for_test();
    (w, hero, a, b)
}

/// A module with one area and nobody in it (the hero in no area): (world, area).
pub(super) fn empty_area() -> (World, u32) {
    let mut w = bare_world();
    let a = area(&mut w, "a");
    (w, a)
}

/// An object of `kind` at `x` made in no area and then entering `area` (`CCArea::AddObject` 0x0068BF90's lists).
pub(super) fn joined(w: &mut World, area: u32, kind: ObjectType, x: f32) -> u32 {
    let id = object(
        w,
        crate::scripting::value::OBJECT_INVALID,
        kind,
        "o",
        Vec3::new(x, 0.0, 0.0),
    );
    w.put_in_area(id, area);
    id
}

/// `id` entering `area` (or leaving its own for `OBJECT_INVALID`), the area's lists following it.
pub(super) fn enter(w: &mut World, id: u32, area: u32) {
    w.put_in_area(id, area);
}

/// `id` leaving its area (`CCObject::RemoveFromArea` 0x00697060's lists).
pub(super) fn leave(w: &mut World, id: u32) {
    w.remove_object(id);
}

/// `id` moved along x to `x` (`CCObject::OnPositionChanged` 0x00697AE0).
pub(super) fn moved_to_x(w: &mut World, id: u32, x: f32) {
    w.place_mut(id).expect("the object").position.x = x;
}

/// The frame's keeping of every area's x list as it stands.
pub(super) fn x_lists_kept(w: &mut World) {
    w.carry_areas_by_x();
}

/// The script's SetLocation of `object` into `area` at `at` (`ScriptCommand::SETLOCATION` 0x0065B3B0 through the
/// class's SetLocation).
pub(super) fn script_moves(w: &mut World, object: u32, area: u32, at: Vec3) {
    crate::game::commands::script_commands::set_location(&mut functions(w).game, object, area, at, None);
}

/// `CCObject::SetLocation(area, at, mode)` (0x00696F90) called by the engine: mode 0 a move, 1 a forced re-add.
pub(super) fn set_location_in_mode(w: &mut World, object: u32, area: u32, at: Vec3, mode: i32) {
    crate::game::commands::script_commands::class_set_location(&mut functions(w).game, object, area, at, mode);
}

/// The area's x-sorted list (+0x690), of `among` alone where it is given.
pub(super) fn by_x(w: &World, area: u32, among: &[u32]) -> Vec<u32> {
    w.objects_by_x(area)
        .into_iter()
        .filter(|id| among.is_empty() || among.contains(id))
        .collect()
}

/// The area's static list (+0x660) in its order.
pub(super) fn statics(w: &World, area: u32) -> Vec<u32> {
    w.area_lists(area).map_or_default(|a| a.statics().to_vec())
}

/// The area's mobile list (+0x680) in its order.
pub(super) fn mobiles(w: &World, area: u32) -> Vec<u32> {
    w.mobile_objects(area).to_vec()
}

/// The area's creature list as GetCreaturesInAOE walks it (`CCAreaOfEffectObject::GetCreaturesInAOE`): an area of
/// effect made in `area` that each of `creatures` stands in, and the creatures it answers, in the list's order.
pub(super) fn creatures_listed(w: &mut World, area: u32, creatures: &[u32]) -> Vec<u32> {
    let aoe = object(w, area, ObjectType::AreaOfEffect, "aoe", Vec3::ZERO);
    w.insert_part(aoe, crate::game::combat::aoe::AoeData::default());
    for &c in creatures {
        w.creature_data_mut(c).regions.push(aoe);
    }
    crate::game::combat::aoe::creatures_in(w, aoe)
}

/// The script's SetTeamId(o, team) (command 806), run by the hero.
pub(super) fn set_team(w: &mut World, o: u32, team: i32) {
    let hero = w.hero();
    call(
        w,
        hero,
        crate::scripting::commands::names::SET_TEAM_ID,
        &[Value::Object(o), Value::Int(team)],
    );
}

/// The script's GetTeam(team, kind) (command 808), run by the hero: the members it answers.
pub(super) fn team(w: &mut World, team: i32, kind: ObjectType) -> Vec<u32> {
    let hero = w.hero();
    let args = [Value::Int(team), Value::Int(kind.bit())];
    match call(w, hero, crate::scripting::commands::names::GET_TEAM, &args).as_slice() {
        [Value::Array(_, members)] => members.to_vec().iter().map(object_of).collect(),
        other => panic!("GetTeam answers one array, not {other:?}"),
    }
}

/// The objects of `area` nearest `at` of the kinds given, `count` asked, as the outward sweep over the area's x list
/// finds them (`CCArea::GetNearestObjectsToLocation` 0x00684DD0).
pub(super) fn nearest(w: &World, area: u32, at: Vec3, kinds: &[ObjectType], count: usize) -> Vec<u32> {
    let mask = kinds.iter().fold(0u32, |m, &k| m | k.bit() as u32);
    let info = |id: u32| {
        w.get(id)
            .zip(w.place(id))
            .map(|(o, place)| crate::world::area_index::Spatial {
                kind: o.kind.type_byte(),
                pos: place.position,
            })
    };
    crate::world::area_index::nearest_objects(&w.objects_by_x(area), at, mask, count, info, |id| {
        w.place(id).map(|o| o.position.x)
    })
}

/// The script's GetObjectByTag(tag, nth) (command 211), run by the hero.
pub(super) fn by_tag(w: &mut World, tag: &str, nth: i32) -> u32 {
    let hero = w.hero();
    object_of(
        &call(
            w,
            hero,
            crate::scripting::commands::names::GET_OBJECT_BY_TAG,
            &[text(tag), Value::Int(nth)],
        )[0],
    )
}

/// The script's SetTag(o, tag) (command 210), run by the hero.
pub(super) fn set_tag(w: &mut World, o: u32, tag: &str) {
    let hero = w.hero();
    call(
        w,
        hero,
        crate::scripting::commands::names::SET_TAG,
        &[Value::Object(o), text(tag)],
    );
}

/// `o`'s tag, as GetTag answers it.
pub(super) fn tag_of(w: &World, o: u32) -> String {
    w.get(o).expect("the object").tag.clone()
}

/// `o` of the character type `t` (`CCCreature` +0x7C4: 1 the hero's); an object of another class has none.
pub(super) fn of_char_type(w: &mut World, o: u32, t: i32) {
    if let Some(c) = w.creature_mut(o) {
        c.profile.char_type = t;
    }
}

/// A script command of one object argument run by `caller`: the one cell it answers.
pub(super) fn ask_of(w: &mut World, caller: u32, command: u16, o: u32) -> Value {
    call(w, caller, command, &[Value::Object(o)])[0].clone()
}

/// The engine's `CCModule::GetObjectIdByTag(tag, type, skip)` (0x005FF580).
pub(super) fn id_by_tag(w: &World, tag: &str, kind: ObjectType, skip: usize) -> Option<u32> {
    w.get_object_id_by_tag(tag, kind, skip)
}

/// The engine's `CCModule::GetWaypointIdByTag(tag)` (0x005FF890).
pub(super) fn waypoint_by_tag(w: &World, tag: &str) -> Option<u32> {
    w.get_waypoint_id_by_tag(tag)
}

/// The script's GetObjectsInArea(area[, tag]) (command 707), run by `caller`: the objects of the array it answers.
pub(super) fn objects_in_area(w: &mut World, caller: u32, area: u32, tag: Option<&str>) -> Vec<u32> {
    let mut cells = vec![Value::Object(area)];
    cells.extend(tag.map(text));
    match call(
        w,
        caller,
        crate::scripting::commands::names::GET_OBJECTS_IN_AREA,
        &cells,
    )
    .as_slice()
    {
        [Value::Array(_, members)] => members.to_vec().iter().map(object_of).collect(),
        other => panic!("GetObjectsInArea answers one array, not {other:?}"),
    }
}

/// `c`'s current team and the team it began with (`CCObject` +0x3C4, +0x3C8), as a team change leaves them.
pub(super) fn teams(w: &mut World, c: u32, current: i32, original: i32) {
    let side = &mut w.standing_mut(c).expect("the creature").allegiance;
    side.team = current;
    side.original_team = original;
}

/// `c`'s current team.
pub(super) fn team_now(w: &World, c: u32) -> i32 {
    w.team_of(c)
}

/// `area`'s list of `team`'s creatures, in the order they joined it.
pub(super) fn team_list(w: &World, area: u32, team: i32) -> Vec<u32> {
    w.area_lists(area)
        .map_or_default(|l| l.team(ObjectType::Creature.type_byte(), team).to_vec())
}

/// `c` moved into `team` by the area (`CCArea::RemoveObjectFromTeam` then `AddObjectToTeam`), as SetTeamId moves it.
pub(super) fn team_changed(w: &mut World, c: u32, team: i32) {
    w.change_team(c, team);
}
