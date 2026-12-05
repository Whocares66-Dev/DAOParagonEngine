//! What the performer's tests share.

use crate::creature::clipset::ClipSet;
use crate::scripting::performer::Performer;
use crate::scripting::rules;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::world::state::object::ObjectType;

pub(super) fn figure_of_row(row: i32) -> Performer {
    let mut p = Performer::new(AnimationNodeIndex::new(0), HashMap::default());
    p.appearance_row = row;
    p
}

/// A creature in the script world and drawn, with what its commands keep on its entity.
pub(super) fn creature(app: &mut App) -> (Entity, u32) {
    let id = {
        let w = rules::rules_mut(app.world_mut());
        let area = w.add(ObjectType::Area, "a", "a", w.module(), paragon_core::math::Vec3::ZERO);
        w.add(ObjectType::Creature, "c", "c", area, paragon_core::math::Vec3::ZERO)
    };
    let node = AnimationNodeIndex::new(1);
    let entity = crate::scripting::objects::spawn_drawing(
        app.world_mut(),
        id,
        (
            Performer::new(node, HashMap::default()),
            crate::world::level::Walker::default(),
            AnimationPlayer::default(),
            ClipSet::new(),
            Transform::IDENTITY,
        ),
    );
    (entity, id)
}

pub(super) fn set(app: &mut App, id: u32, key: &'static str, value: i32) {
    let w = rules::rules_mut(app.world_mut());
    // The combat state as a script's SetCombatState sets it, the enter or the leave run inside the call.
    if key == "combat_state" {
        paragon_core::game::combat::combat_state::set_combat_state(
            &mut paragon_core::scripting::delivery::functions(w).game,
            id,
            value,
        );
        return;
    }
    // The combat record's other words as they are named, written as they are.
    let o = w.get_mut(id).unwrap();
    if !o.creature_data_mut().unwrap().combat.set_word(key, value) {
        w.set_object_field(id, key, paragon_core::world::state::record::Value::Int(value));
    }
}

/// Both hands' drawn bytes, as a clip's two events leave them.
pub(super) fn hands(app: &mut App, id: u32, drawn: bool) {
    let w = rules::rules_mut(app.world_mut());
    w.get_mut(id)
        .unwrap()
        .creature_data_mut()
        .unwrap()
        .combat
        .set_weapons_drawn(drawn, paragon_core::game::combat::combat_data::DrawnHand::Both);
}
