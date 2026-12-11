//! Capture and restore the fields of an area of effect.

use paragon_core::world::state::object::ObjectType;

/// An area of effect as the save keeps it (0x007E4C70, DAOLib dev/script_commands/aoe.md): its object's place, facing
/// and event script, and its own fields. Not the creatures inside: no field of the creature's keeps its +0xBA8, which
/// its crossings build again after a load. `a` is its area of effect's part (none for another object), `state` its
/// script state, whose event script is kept.
pub fn aoe_of(
    o: &paragon_core::world::state::object::Object,
    a: Option<&paragon_core::game::combat::aoe::AoeData>,
    place: &paragon_core::world::state::object::place::Place,
    state: &paragon_core::world::state::script_variables::ScriptState,
) -> Option<paragon_assets::save::SavedAoe> {
    let a = a?;
    Some(paragon_assets::save::SavedAoe {
        id: o.id,
        position: place.position.to_array(),
        orientation: place.saved_rotation(o, None).to_array(),
        event_script: state.script.clone(),
        tag: o.tag.clone(),
        row: a.row,
        shape: a.shape,
        radius: a.radius,
        width: a.width,
        length: a.length,
        creator: a.creator,
        duration_ms: a.duration_ms,
        duration_type: a.duration_type,
        linked: a.linked,
        ability: a.ability,
        flags: a.flags,
        stationary: a.stationary,
    })
}

/// An area of effect put back in `area` under its saved id, as its load (0x007E5060, the GFF4 part from 0x007E52C0)
/// reads it: the object's own fields (its place, turn, event script 16221 and tag), then its own fields as saved, which
/// core's `game::combat::aoe::read_fields` takes (its shape set again, its first heartbeat not to run, its tag its
/// row's Label again). No effect linked (+0x49C stays the constructor's -1, not saved); no owner (+0x118 is read only
/// by the older format's `LinkedToObject`). Nothing keeps who stood inside: the load's placement lists the creatures
/// inside again while the area is marked built from the tree, so none is sent ENTER (core's `save::game_load`).
pub fn restore_aoe(
    functions: &mut paragon_core::scripting::commands::Functions<'_>,
    area: u32,
    s: &paragon_assets::save::SavedAoe,
) -> u32 {
    let world = &mut *functions.game.world;
    let id = world.add_as(
        Some(s.id),
        ObjectType::AreaOfEffect,
        &s.tag,
        "",
        area,
        paragon_core::math::Vec3::from_array(s.position),
    );
    if let Some(o) = world.place_mut(id) {
        o.load_rotation(paragon_core::math::Quat::from_array(s.orientation));
    }
    if let Some(o) = world.script_state_mut(id) {
        o.script = s.event_script.clone();
    }
    let saved = paragon_core::game::combat::aoe::AoeData {
        row: s.row,
        shape: s.shape,
        radius: s.radius,
        width: s.width,
        length: s.length,
        creator: if s.creator == 0 {
            paragon_core::scripting::value::OBJECT_INVALID
        } else {
            s.creator
        },
        duration_ms: s.duration_ms,
        duration_type: s.duration_type,
        linked: s.linked,
        ability: s.ability,
        flags: s.flags,
        stationary: s.stationary,
        ..Default::default()
    };
    paragon_core::game::combat::aoe::read_fields(functions.game.world, functions.game.tables, id, saved);
    // Added to its area as the load builds it (slot 62, 0x007E60D0), its corners laid there.
    let world = &mut *functions.game.world;
    let facing = world
        .place(id)
        .map_or(0.0, paragon_core::world::state::object::place::Place::facing);
    if let Some(a) = world.aoe_mut(id) {
        a.place_corners(paragon_core::math::Vec3::from_array(s.position), facing);
    }
    id
}
