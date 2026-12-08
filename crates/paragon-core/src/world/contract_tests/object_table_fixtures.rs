//! Object identity, destruction, and ID pools.

use super::{bare_world, call, functions, object};
use crate::math::Vec3;
use crate::scripting::machine::Script;
use crate::scripting::value::Value;
use crate::world::World;
use crate::world::state::object::ObjectType;
use std::sync::Arc;

/// A script's IsObjectValid(o).
pub(super) fn is_valid(w: &mut World, o: u32) -> bool {
    let hero = w.hero();
    call(
        w,
        hero,
        crate::scripting::commands::names::IS_OBJECT_VALID,
        &[Value::Object(o)],
    ) == [Value::Int(1)]
}

/// A script's DestroyObject(o, ms).
pub(super) fn destroy_object(w: &mut World, o: u32, ms: i32) {
    let hero = w.hero();
    call(
        w,
        hero,
        crate::scripting::commands::names::DESTROY_OBJECT,
        &[Value::Object(o), Value::Int(ms)],
    );
}

/// A script's SetDestroyable(o, yes).
pub(super) fn set_destroyable(w: &mut World, o: u32, yes: bool) {
    let hero = w.hero();
    let args = [Value::Object(o), Value::Int(yes.into())];
    call(w, hero, crate::scripting::commands::names::SET_DESTROYABLE, &args);
}

/// A script's SetObjectActive(o, on) with no animation.
pub(super) fn set_active(w: &mut World, o: u32, on: bool) {
    let hero = w.hero();
    let args = [Value::Object(o), Value::Int(on.into()), Value::Int(0), Value::Int(0)];
    call(w, hero, crate::scripting::commands::names::SET_OBJECT_ACTIVE, &args);
}

/// A waypoint made in the module with the id `asked`, or with none asked (`WorldDatabase::AddObjectWithId` 0x004D6610).
pub(super) fn waypoint(w: &mut World, asked: Option<u32>) -> u32 {
    let module = w.module();
    w.add_as(asked, ObjectType::Waypoint, "w", "w", module, Vec3::ZERO)
}

/// The world's id counters saved and read into a new game's world (`WorldDatabase` 0x004D5AD0, 0x004D5D00).
pub(super) fn ids_saved_and_loaded(w: &World) -> World {
    let mut loaded = bare_world();
    for (pool, counter) in w.world_database_write_to_save() {
        loaded.load_id_pool(pool, counter);
    }
    loaded
}

/// Whether the app's lookup for "an object" by id (`CClientExoApp::GetObjectById` 0x005D5BE0) answers `id`.
pub(super) fn found_as_object(w: &World, id: u32) -> bool {
    w.object(id).is_some()
}

/// An object of `kind` tagged `tag` made from the resource `resref`, at the origin of `area`.
pub(super) fn object_from(w: &mut World, area: u32, kind: ObjectType, tag: &str, resref: &str) -> u32 {
    w.add(kind, tag, resref, area, Vec3::ZERO)
}

/// The module tagged `tag` and made from `resref`, as its file's load leaves it.
pub(super) fn module_named(w: &mut World, tag: &str, resref: &str) -> u32 {
    let module = w.module();
    w.retag(module, tag);
    w.get_mut(module).expect("the module").resref = resref.into();
    module
}

/// `id` destroyed at once, as its destructor runs (`CCObject::~CCObject` 0x0069A140).
pub(super) fn destroyed(w: &mut World, id: u32) {
    assert!(w.destroy(id).is_some(), "the object to destroy");
}

/// The objects `ids` let go with their area, as a list swap drops them with no event.
pub(super) fn unloaded(w: &mut World, ids: &[u32]) {
    w.unload(ids);
}

/// The objects the host was told are destroyed since the last look, taken, in the order destroyed: their entities'
/// despawns.
pub(super) fn destroyed_told(w: &mut World) -> Vec<u32> {
    let despawned = w.despawned();
    w.forget_despawned();
    despawned
}

/// The script's GetArea(o) (223), run by the hero.
pub(super) fn get_area(w: &mut World, o: u32) -> Value {
    let hero = w.hero();
    call(
        w,
        hero,
        crate::scripting::commands::names::GET_AREA,
        &[Value::Object(o)],
    )
    .pop()
    .expect("GetArea pushes one")
}

/// The script's IsDestroyable(o) (215) and SetDestroyable(o, value) (216), run by the hero.
pub(super) fn is_destroyable(w: &mut World, o: u32) -> Value {
    let hero = w.hero();
    call(
        w,
        hero,
        crate::scripting::commands::names::IS_DESTROYABLE,
        &[Value::Object(o)],
    )
    .pop()
    .expect("IsDestroyable pushes one")
}

pub(super) fn set_destroyable_to(w: &mut World, o: u32, value: i32) {
    let hero = w.hero();
    call(
        w,
        hero,
        crate::scripting::commands::names::SET_DESTROYABLE,
        &[Value::Object(o), Value::Int(value)],
    );
}

/// Whether `o`'s destroy is pending (`CCObject` +0x2BD).
pub(super) fn destroy_pending(w: &World, o: u32) -> bool {
    w.activity(o).is_some_and(|x| x.destroy_pending)
}

/// An area of effect in `area`, attached to `owner` (its owner link, +0x118).
pub(super) fn attached_aoe(w: &mut World, area: u32, owner: u32) -> u32 {
    let a = object(w, area, ObjectType::AreaOfEffect, "aoe", Vec3::ZERO);
    w.aoe_mut(a).expect("its record").owner = owner;
    a
}

/// The owner an area of effect is attached to.
pub(super) fn owner_of(w: &World, a: u32) -> u32 {
    w.aoe(a).expect("its record").owner
}

/// The script's GetNameStrRef over `cell` (838), run by the hero above a 5 the test left beneath: the stack, or the
/// failure.
pub(super) fn get_name_strref(w: &mut World, cell: Value) -> Result<Vec<Value>, String> {
    use crate::scripting::machine::{Machine, Op};
    #[rustfmt::skip]
    let ops = vec![
        Op::Const(Value::Int(5)),
        Op::Const(cell),
        Op::Action { command: crate::scripting::commands::names::GET_NAME_STRREF, args: 1 },
        Op::Retn,
    ];
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = w.hero();
    let ran = machine.run(&script, &mut functions(w));
    ran.map(|_| machine.stack().to_vec()).map_err(|e| format!("{e:?}"))
}

/// The script's SetLocName(o, strref) (307), run by the hero.
pub(super) fn set_loc_name(w: &mut World, o: u32, strref: i32) {
    let hero = w.hero();
    call(
        w,
        hero,
        crate::scripting::commands::names::SET_LOC_NAME,
        &[Value::Object(o), Value::Int(strref)],
    );
}

/// The world's id pools' last ids, pool 0 to 2.
pub(super) fn id_cursors(w: &World) -> [u32; 3] {
    w.id_cursors()
}

/// A load's reading of a pool's saved last id (`WorldDatabase::ReadFromSave` 0x004D5D00).
pub(super) fn pool_loaded(w: &mut World, pool: u32, last: u32) {
    w.load_id_pool(pool, last);
}

/// The pools a save writes, in order, as (pool, last id) (`WorldDatabase::WriteToSave` 0x004D5AD0).
pub(super) fn pools_written(w: &World) -> Vec<(u32, u32)> {
    w.world_database_write_to_save().into_iter().collect()
}

/// A waypoint made with the id `asked`, which may be OBJECT_INVALID.
pub(super) fn waypoint_asked(w: &mut World, asked: u32, tag: &str) -> u32 {
    let module = w.module();
    w.add_as(Some(asked), ObjectType::Waypoint, tag, tag, module, Vec3::ZERO)
}

/// The engine's GetGameObjectById (`CClientExoApp::GetGameObjectById` 0x005D5840): (id, kind) of what it finds.
pub(super) fn game_object(w: &World, id: u32) -> Option<(u32, ObjectType)> {
    w.get(id).map(|o| (o.id, o.kind))
}

/// The object table's id pools as a new world's database makes them (`WorldDatabase::CreateIdPools` 0x004D59A0).
pub(super) fn fresh_ids() -> crate::world::area_index::WorldIds {
    crate::world::area_index::WorldIds::default()
}

/// The id pools with each pool's cursor read from a save as `cursors` gives it.
pub(super) fn ids_at(cursors: [u32; 3]) -> crate::world::area_index::WorldIds {
    let mut ids = fresh_ids();
    for (pool, cursor) in (0u32..).zip(cursors) {
        ids.load(pool, cursor);
    }
    ids
}

/// One pool of ids from `base` below `limit`, its cursor at `cursor` (a save's), not wrapped.
pub(super) fn pool(base: u32, limit: u32, cursor: u32) -> crate::world::area_index::IdPool {
    let mut p = crate::world::area_index::IdPool::new(base, limit);
    p.load(cursor);
    p
}

/// A pool from `base` below `limit` that has given its last id and wrapped to base - 1 (handing that one out).
pub(super) fn wrapped_pool(base: u32, limit: u32) -> crate::world::area_index::IdPool {
    let mut p = pool(base, limit, limit - 1);
    assert_eq!(p.take_next(|_| false), Some(base - 1));
    p
}

/// `o`'s template, the resource GetResRef answers.
pub(super) fn resref_of(w: &World, o: u32) -> String {
    w.get(o).expect("the object").resref.clone()
}

/// The script's GetResRef(o) (command 208), run by `caller`: its answer.
pub(super) fn get_resref(w: &mut World, caller: u32, o: u32) -> Value {
    call(
        w,
        caller,
        crate::scripting::commands::names::GET_RES_REF,
        &[Value::Object(o)],
    )[0]
    .clone()
}
