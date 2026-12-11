//! Capture and restore the fields of an area of effect.

use paragon_core::world::state::object::ObjectType;
use paragon_formats::save::{NO_OBJECT, SavedAoe};

const IDENTITY: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// An area of effect as the save keeps it (0x007E4C70, DAOLib dev/script_commands/aoe.md): its object's place, facing
/// and event script, and its own fields. Not the creatures inside: no field of the creature's keeps its +0xBA8, which
/// its crossings build again after a load. `a` is its area of effect's part (none for another object), `state` its
/// script state, whose event script is kept.
pub fn aoe_of(
    o: &paragon_core::world::state::object::Object,
    a: Option<&paragon_core::game::combat::aoe::AoeData>,
    place: &paragon_core::world::state::object::place::Place,
    state: &paragon_core::world::state::script_variables::ScriptState,
) -> Option<SavedAoe> {
    let a = a?;
    Some(SavedAoe {
        id: Some(o.id),
        position: Some(place.position.to_array()),
        orientation: Some(place.saved_rotation(o, None).to_array()),
        event_script: Some(state.script.clone()),
        tag: Some(o.tag.clone()),
        row: Some(a.row),
        shape: Some(a.shape),
        radius: Some(a.radius),
        width: Some(a.width),
        length: Some(a.length),
        creator: Some(a.creator),
        duration_ms: Some(a.duration_ms),
        duration_type: Some(a.duration_type),
        linked: Some(a.linked),
        ability: Some(a.ability),
        flags: Some(a.flags),
        stationary: Some(a.stationary),
    })
}

/// An area of effect put back in `area` under its saved id, as its load (0x007E5060, the GFF4 part from 0x007E52C0)
/// reads it: the object's own fields (its place, turn, event script 16221 and tag), then its own fields as saved, which
/// core's `game::combat::aoe::read_fields` takes (its shape set again, its first heartbeat not to run, its tag its
/// row's Label again). No effect linked (+0x49C stays the constructor's -1, not saved); no owner (+0x118 is read only
/// by the older format's `LinkedToObject`). Nothing keeps who stood inside: the load's placement lists the creatures
/// inside again while the area is marked built from the tree, so none is sent ENTER (core's `save::game_load`).
pub fn restore_aoe(functions: &mut paragon_core::scripting::commands::Functions<'_>, area: u32, s: &SavedAoe) -> u32 {
    let pos = s.position.unwrap_or_default();
    let world = &mut *functions.game.world;
    let id = world.add_as(
        Some(s.id.unwrap_or(NO_OBJECT)),
        ObjectType::AreaOfEffect,
        s.tag.as_deref().unwrap_or(""),
        "",
        area,
        paragon_core::math::Vec3::from_array(pos),
    );
    if let Some(o) = world.place_mut(id) {
        o.load_rotation(paragon_core::math::Quat::from_array(s.orientation.unwrap_or(IDENTITY)));
    }
    if let Some(o) = world.script_state_mut(id) {
        o.script = s.event_script.clone().unwrap_or_default();
    }
    let saved = paragon_core::game::combat::aoe::AoeData {
        row: s.row.unwrap_or(0),
        shape: s.shape.unwrap_or(0),
        radius: s.radius.unwrap_or(0.0),
        width: s.width.unwrap_or(0.0),
        length: s.length.unwrap_or(0.0),
        creator: s
            .creator
            .filter(|&c| c != 0)
            .unwrap_or(paragon_core::scripting::value::OBJECT_INVALID),
        duration_ms: s.duration_ms.unwrap_or(0),
        duration_type: s.duration_type.unwrap_or(0),
        linked: s.linked.unwrap_or(false),
        ability: s.ability.unwrap_or(0),
        flags: s.flags_loaded().unwrap_or(0),
        stationary: s.stationary.unwrap_or(false),
        ..Default::default()
    };
    paragon_core::game::combat::aoe::read_fields(functions.game.world, functions.game.tables, id, saved);
    // Added to its area as the load builds it (slot 62, 0x007E60D0), its corners laid there.
    let world = &mut *functions.game.world;
    let facing = world
        .place(id)
        .map_or(0.0, paragon_core::world::state::object::place::Place::facing);
    if let Some(a) = world.aoe_mut(id) {
        a.place_corners(paragon_core::math::Vec3::from_array(pos), facing);
    }
    id
}
