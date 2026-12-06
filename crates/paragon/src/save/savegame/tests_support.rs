//! What the saved game's tests share.

use crate::save::savegame::area_overlay::aoe_of;
use bevy::prelude::*;
use daolib_sys::save::SavedEffect;
use paragon_core::world::World;
use paragon_core::world::state::object::ObjectType;

/// An area with an area of effect at (1, 2, 3) facing 90, its script "plate" and tag "t", its own fields `a`:
/// (world, area of effect).
pub(super) fn aoe_world(a: paragon_core::game::combat::aoe::AoeData) -> (World, u32) {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), paragon_core::math::Vec3::ZERO);
    let id = w.add(
        ObjectType::AreaOfEffect,
        "t",
        "",
        area,
        paragon_core::math::Vec3::new(1.0, 2.0, 3.0),
    );
    w.place_mut(id).unwrap().set_facing(90.0);
    w.script_state_mut(id).unwrap().script = "plate".into();
    w.insert_part(id, a);
    (w, id)
}

pub(super) fn saved(a: paragon_core::game::combat::aoe::AoeData) -> daolib_sys::save::SavedAoe {
    let (w, id) = aoe_world(a);
    aoe_of(
        w.get(id).unwrap(),
        w.aoe(id),
        w.place(id).unwrap(),
        w.script_state(id).unwrap(),
    )
    .unwrap()
}

/// A saved effect with every field its own value, so that a field put in another's place shows.
pub(super) fn saved_effect() -> SavedEffect {
    SavedEffect {
        id: 41,
        kind: 1014,
        duration_type: paragon_core::game::effects::DURATION_TEMPORARY,
        duration_ms: 12_000,
        elapsed_ms: 5000,
        animation: 148,
        priority: 981,
        creator: 77,
        ability: 10_001,
        flags: 0x30,
        engine: daolib_sys::save::DataArrays {
            ints: vec![1, 2, 3],
            floats: vec![0.5],
            bools: vec![1],
            objects: vec![9],
            strings: vec!["engine".into()],
            vectors: vec![[1.0, 2.0, 3.0]],
            quaternions: vec![[0.0, 0.0, 0.0, 1.0]],
        },
        data: daolib_sys::save::DataArrays {
            ints: vec![7, 8],
            floats: vec![1.5, 2.5],
            bools: vec![0, 1],
            objects: vec![21, 22],
            strings: vec!["script".into()],
            vectors: vec![[4.0, 5.0, 6.0], [0.25, 0.0, 0.0]],
            quaternions: vec![[1.0, 0.0, 0.0, 0.0]],
        },
    }
}
