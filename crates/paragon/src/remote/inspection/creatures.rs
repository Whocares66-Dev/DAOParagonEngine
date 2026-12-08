//! The drawings and rules state of creatures in the area.

use crate::remote::{float3, param, param_f64};
use crate::scripting::{Draws, rules};
use crate::world::level::hero::Walker;
use bevy::prelude::*;
use bevy::remote::BrpResult;
use paragon_core::game::commands::{mirror_facing, queue::Orders};
use paragon_core::world::state::{
    activity::Activity,
    object::{Object, place::Place},
    script_variables::ScriptState,
};
use serde_json::{Value, json};

/// Every creature of the script world placed in the area: id, tag, place, facing, its command
/// under way and how many wait, its ambient state, whether it has a conversation.
#[expect(
    clippy::unnecessary_wraps,
    reason = "a remote method's handler, registered with Bevy's remote plugin, answers a BrpResult whether or not it can fail"
)]
pub(in crate::remote) fn creatures(
    In(params): In<Option<Value>>,
    world: &World,
    placed: Query<(&Draws, Option<&Walker>)>,
) -> BrpResult {
    let range = float3(param(params.as_ref(), "near"))
        .zip(param_f64(params.as_ref(), "radius"))
        .map(|(center, radius)| {
            let radius = radius as f32;
            (paragon_core::math::Vec2::new(center[0], center[1]), radius * radius)
        });
    let script = rules::rules(world);
    let ground = crate::movement::ground::Ground::walk_of(world);
    let rooms = world.resource::<crate::world::rooms::RoomVisibility>();
    let mut out = Vec::new();
    for (draws, walker) in &placed {
        let Some(place) = world.get::<Place>(draws.0) else {
            continue;
        };
        if range.is_some_and(|(center, radius_squared)| place.position.xy().distance_squared(center) > radius_squared) {
            continue;
        }
        let (Some(id), Some(o), Some(state)) = (
            draws.id(world),
            world.get::<Object>(draws.0),
            world.get::<ScriptState>(draws.0),
        ) else {
            continue;
        };
        let dialog = o.dialog.is_set().then_some(o.dialog.conversation.as_str());
        let orders = world.get::<Orders>(draws.0);
        let activity = world.get::<Activity>(draws.0);
        // Its room and that room's seen state (0 never, 1 in view, 2 seen before) and darkness, as Eluvian's creatures
        // tool gives them (rooms.rs); `shown` is false for one the room visibility culls.
        let room = ground.and_then(|g| g.room_of(script, id));
        let seen = room
            .and_then(|r| rooms.state_of(r))
            .map(paragon_core::world::rooms::RoomSeen::number);
        out.push(json!({
            "id": id,
            "tag": o.tag,
            "position": place.position.to_array(),
            "facing": mirror_facing(place.facing()),
            "active": activity.is_some_and(|a| a.active),
            "script": state.script,
            "command": orders.and_then(|q| q.current.as_ref()).map(|c| json!({ "kind": c.kind, "ints": c.ints, "floats": c.floats, "objects": c.objects })),
            "queued": orders.map_or(0, |q| q.commands.len()),
            "ambient": state.locals.ints.get("AMBIENT_SYSTEM_STATE"),
            "room": room,
            "seen": seen,
            "dark": room.map(|r| rooms.dark_of(r)),
            "shown": paragon_core::world::creature::room_visibility::shown_in_its_room(script, rooms, id),
            "conversation": dialog,
            // The walker's speed, which the walk cycle is rated from (the controller's, `MovementAnimController`
            // [+0x134]).
            "speed": walker.map(|w| w.speed),
        }));
    }
    Ok(Value::Object(
        [("creatures".to_owned(), Value::Array(out))].into_iter().collect(),
    ))
}
