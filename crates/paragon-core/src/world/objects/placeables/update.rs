use super::super::placeable::{NO_ROOM, Placeable, Rooms};
use crate::ai::ai_level;
use crate::game::party::selection;
use crate::math::angle::{HALF_TURN, wrap_degrees};
use crate::world::World;
use crate::world::creature::room_visibility;
use crate::world::game::Data;
use crate::world::rooms::{RoomSeen, RoomVisibility};
use crate::world::state::object::ObjectType;
use crate::world::state::object::place::Place;

/// Part of `CCPlaceable::SetFacingAngle`: `CCPlaceable::SetFacingAngle` (0x0074BB10): the angle a placeable is to turn
/// to (the engine's, degrees), turning begun; `placeable_turn` does the turning each update.
pub fn placeable_set_facing_angle(world: &mut World, o: u32, angle: f32) {
    if let Some(p) = world.placeable_mut(o) {
        p.turn_target = angle;
        p.turning = true;
    }
}

/// The angle left under which a placeable's turn is over (the float at 0x00B1BC9C, 1e-6, compared at 0x0074CED8).
const TURN_DONE: f32 = 1e-6;

/// `CCPlaceable::UpdateTurn` (0x0074CE50, run from its update): while turning (+0x6E0), the angle left to the target
/// (+0x6DC) is wrapped into -180..180 with both ends kept (`Angle::Wrap` 0x004EDD70, so a half turn left of exactly 180
/// turns the positive way). At or under 1e-6, or not a number (0x0074CEE3 taken on unordered), or with a turn rate
/// (+0x63C) that is not above 0 (0x0074CEF0, unordered too), the turn ends on the target itself; else the placeable
/// turns by the rate times `dt`, no further than the angle left (0x0074CEFB), the way of its sign (0x0074CF1D). The
/// facing is set (`SetOrientation`) on every update that is turning.
pub fn placeable_update_turn(world: &mut World, data: &dyn Data, o: u32, dt: f32) {
    if world.get(o).is_none_or(|p| p.kind != ObjectType::Placeable) {
        return;
    }
    let Some(&Placeable {
        turning: true,
        turn_target: target,
        ..
    }) = world.placeable(o)
    else {
        return;
    };
    let facing = world.place(o).map_or(0.0, Place::facing);
    let appearance = world.model_state(o).map_or(0, |m| m.appearance);
    let (at, done) = turn_step(
        facing,
        target,
        crate::tables::placeable_types::turn_rate(data, appearance),
        dt,
    );
    if done && let Some(turn) = world.placeable_mut(o) {
        turn.turning = false;
    }
    if let Some(place) = world.place_mut(o) {
        place.set_facing(at);
    }
}

fn turn_step(facing: f32, target: f32, rate: f32, dt: f32) -> (f32, bool) {
    // `Angle::Wrap(target - facing, -180, 180)` (CALL 0x004EDD70 at 0x0074CEAE): into [-180, 180], both ends kept.
    let left = wrap_degrees(target - facing, -HALF_TURN, HALF_TURN);
    // 0x0074CEDE `TEST AH, 0x41` and 0x0074CEED `TEST AH, 0x5; JP`: an unordered compare ends the turn as well.
    let done = left.is_nan() || left.abs() <= TURN_DONE || rate.is_nan() || rate <= 0.0;
    if done {
        (target, true)
    } else {
        let step = (rate * dt).min(left.abs());
        (facing + step.copysign(left), false)
    }
}

/// `CCPlaceable::AIUpdate` (0x0074D8C0, slot 0x160, the client pass's update of a placeable, every unpaused frame): its
/// rooms' state worked out, its shown-in-room flag (+0x23C) set from it and the state stored.
///
/// - The state (0 where the placeable is in no area, `CCObject::Area` 0x00695180 null at 0x0074D8DD): with +0x610 set,
///   the state (+0x100) of the room it stands in (+0x150, `stands_in`: the host's `CCObject::UpdateRoom`, whose
///   `SetRoom` 0x00695D10 keeps the room at +0x41C and its id at +0x150 together), 0 with none; with +0x610 clear, from
///   its RoomIDs (+0x6A8 first, then +0x6AC; -1 none, and 0 for one that names no room of the area,
///   `CCArea::GetRoomById` 0x0067B430 null at 0x0074D97F and 0x0074D99C):
///   [`InView`](crate::world::rooms::RoomSeen::InView) where either is in view, else
///   [`SeenBefore`](crate::world::rooms::RoomSeen::SeenBefore) where either was seen before, else
///   [`NeverSeen`](crate::world::rooms::RoomSeen::NeverSeen) (0x0074D9A4-0x0074D9C2).
/// - The collision event's byte (+0x6CD) cleared (0x0074D9D0), so it may be raised again
///   ([`crate::game::traps::raise_placeable_collision_event`]).
/// - +0x610 is `!door`: `InitFields` (0x0074EA90) sets it at 0x0074EC9A and `SetLocation` (0x00750B10) clears it at
///   0x00750C47, right after it registers the placeable as a door between its rooms (`RegisterDoorBetweenRooms`
///   0x0068C190, CALL at 0x00750C39); nothing else writes it but the copy (0x00752373). So `door` is whether the
///   placeable is a registered door ([`crate::world::rooms::door_of`], which reads the install's state table and so is
///   the host's to ask): a placeable with RoomIDs that is no door goes by the room it stands in.
/// - The flag (slot +0x134, `CCPlaceable::SetShownInRoom` 0x0074BDC0,
///   [`crate::world::creature::room_visibility::set_shown_in_room`]): set for a state other than 0 (0x0074D9F7), unless
///   +0x610 is set and the placeable has no room (+0x41C null, 0x0074D9D9-0x0074D9E9), cleared otherwise (0x0074DA10).
///   So a placeable is drawn, and its effects emit, in a room in view or seen before.
/// - The state stored (`SetRoomSeenState` 0x0074BDE0, CALL at 0x0074DA19; [`crate::world::rooms::room_seen_state`]),
///   which its slot 0x1A4 asks ([`crate::world::rooms::placeable_room_in_view`]).
///
/// INFERRED (#169): an area whose rooms the host does not hide (`rooms.engaged` clear: outdoors, a level of no rooms,
/// or no party in one) has every room in view; and the layout chunk a placeable stands in where it is over no room
/// ([`crate::world::rooms::LAYOUT_CHUNK`], whose +0x100 the host does not keep) is in view, as its darkness is 0.
///
/// Done elsewhere: its animation events (`DispatchAnimationEvents` 0x0069A600, at 0x0074D8C9) are the app's clip
/// readers; the fade
/// applied to a placeable shown (`ApplyFade` 0x00695080, at 0x0074D9FD) is the app's drawing of the stored fade; its
/// turn (`UpdateTurn` 0x0074CE50, at 0x0074DA28) is [`placeable_update_turn`], run in the placeable's world update.
///
/// - The darkness: with +0x610 set and a room, the room's darkness now (its slot +0x6C, `CRoom::GetDarknessLevel`
///   0x005D33E0, [`crate::world::rooms::RoomVisibility::darkness_of_room`]) against the one kept (+0x65C,
///   [`room_darkness`]): beyond [`DARKNESS_TOLERANCE`] (`Math::IsWithinTolerance` 0x004EDDE0 at 0x0074D932) it is kept
///   and answered, for the host to give its model's tint alpha (`GetModelObject` 0x006958D0, slot +0x110 =
///   `Object::SetTintAlpha` 0x00546970 at 0x0074D95A, [`crate::rendering::scene_object::ObjectTint::set_tint_alpha`]);
///   none otherwise.
pub fn placeable_ai_update(
    world: &mut World,
    rooms: &RoomVisibility,
    o: u32,
    door: bool,
    stands_in: Option<i32>,
) -> Option<f32> {
    world.get(o).filter(|p| p.kind == ObjectType::Placeable)?;
    let p_place = world.place(o)?;
    let in_area = world.get(p_place.area).is_some_and(|a| a.kind == ObjectType::Area);
    let has_standing = world.standing(o).is_some();
    let entity = world.entity_of(o)?;
    let ecs = world.ecs_mut();
    let (mut model, mut placeable) = (
        ecs.get::<crate::world::state::object::model_state::ModelState>(entity)
            .cloned(),
        ecs.get::<crate::world::objects::placeable::Placeable>(entity).cloned(),
    );
    let tint_alpha = placeable_ai_update_parts(
        rooms,
        in_area,
        door,
        stands_in,
        has_standing,
        model.as_mut(),
        placeable.as_mut(),
    );
    if let Some(model) = model
        && let Some(mut dst) = ecs.get_mut::<crate::world::state::object::model_state::ModelState>(entity)
    {
        *dst = model;
    }
    if let Some(placeable) = placeable
        && let Some(mut dst) = ecs.get_mut::<crate::world::objects::placeable::Placeable>(entity)
    {
        *dst = placeable;
    }
    tint_alpha
}

/// Typed-component core of [`placeable_ai_update`], allowing ECS systems to update a placeable's room state and
/// darkness directly without exclusive `&mut World` access.
pub fn placeable_ai_update_parts(
    rooms: &RoomVisibility,
    in_area: bool,
    door: bool,
    stands_in: Option<i32>,
    has_standing: bool,
    model: Option<&mut crate::world::state::object::model_state::ModelState>,
    placeable: Option<&mut crate::world::objects::placeable::Placeable>,
) -> Option<f32> {
    // The room +0x150 names, as the area is asked for it (0x0074D8F6): a door does not ask.
    let own_room = stands_in.filter(|_| in_area && !door);
    let state = if !in_area {
        RoomSeen::NeverSeen
    } else if door {
        let door_rooms = placeable.as_deref().filter(|_| has_standing).map(|p| &p.rooms);
        door_room_state(rooms, door_rooms)
    } else {
        // The room's +0x100 at 0x0074D95C; in view where the host keeps none for it, INFERRED (see the doc).
        own_room.map_or(RoomSeen::NeverSeen, |room| {
            rooms.state_of(room).unwrap_or(RoomSeen::InView)
        })
    };
    // 0x0074D905-0x0074D95A: the darkness of the room a +0x610 placeable stands in, given to its model on a change.
    let kept = placeable.as_deref().map_or(0.0, |p| p.room_darkness);
    let tint_alpha = own_room
        .and_then(|room| rooms.darkness_of_room(|| Some(room)))
        .filter(|d| !crate::world::area::within_tolerance(*d, kept, DARKNESS_TOLERANCE));
    // 0x0074D9D9-0x0074D9E9: +0x41C is the room `stands_in` names (`SetRoom` 0x00695D10 writes both together).
    let shown = state != RoomSeen::NeverSeen && (door || stands_in.is_some());
    if let Some(model) = model {
        room_visibility::set_model_shown_in_room(model, shown);
    }
    if let Some(h) = placeable {
        h.collision_event_raised = false; // 0x0074D9D0
        if let Some(d) = tint_alpha {
            h.room_darkness = d; // 0x0074D944
        }
        h.rooms.seen = state;
    }
    tint_alpha
}

fn door_room_state(rooms: &RoomVisibility, door: Option<&Rooms>) -> RoomSeen {
    use RoomSeen::{InView, NeverSeen, SeenBefore};

    // 0x0074D978 and 0x0074D995, each room's +0x100 (0x0074D981, 0x0074D99E).
    let Some(door) = door else { return NeverSeen };
    let [a, b] = [door.room_1, door.room_2].map(|room| match room {
        NO_ROOM => NeverSeen,
        _ if !rooms.engaged => InView,
        _ => rooms.state.get(&room).copied().unwrap_or(NeverSeen),
    });
    if a == InView || b == InView {
        InView
    } else if a == SeenBefore || b == SeenBefore {
        SeenBefore
    } else {
        NeverSeen
    }
}

/// How far a placeable's room darkness may move before its model is given it again: the float 1e-6 at 0x00B1BC9C,
/// loaded at 0x0074D912.
pub const DARKNESS_TOLERANCE: f32 = 1e-6;

/// A placeable's kept room darkness (+0x65C): 0.0 as `InitFields` (0x0074EA90, FLDZ at 0x0074EE0C) leaves it, until
/// [`placeable_ai_update`] keeps another.
pub fn room_darkness(world: &World, o: u32) -> f32 {
    world.placeable(o).map_or(0.0, |p| p.room_darkness)
}

/// `CCPlaceable::UpdateAILevel` (slot 0x154, 0x0074D840) run for a placeable, from `CCObject::SetLocation`
/// (0x00697042): the level [`chosen_ai_level`] gives (the placeable active, alive and in the controlled creature's
/// area: the player must exist, 0x0074D87E) goes to `ForScript_SetAILevel` (0x0064B480, `CALL` at 0x0074D8AE), which
/// honours the lock (+0x2B4). A placeable holds level 0 from its making (`CCPlaceable::InitFields`, `SetAILevel(this,
/// 0)` at 0x0074EF7A). Not a placeable: nothing.
pub fn update_ai_level(world: &mut World, o: u32) {
    let Some(_) = world.get(o).filter(|p| p.kind == ObjectType::Placeable) else {
        return;
    };
    let controlled = selection::controlled(world.party_state());
    let area = world.place(o).map(|at| at.area);
    let in_controlled_area = world.place(controlled).is_some_and(|c| Some(c.area) == area);
    let active = world
        .activity(o)
        .is_some_and(crate::world::state::activity::Activity::is_active);
    let level = chosen_ai_level(active, world.is_dead(o), in_controlled_area);
    ai_level::for_script_set_ai_level(world, o, level);
}

/// The level a placeable, a trigger and an area of effect are made at: `AIMaster::SetAILevel(this, 0)` in
/// `CCPlaceable::InitFields` (the push of 0 at 0x0074EF7A), `CCTrigger::CCTrigger` (0x0079B20B) and
/// `CCAreaOfEffectObject::CCAreaOfEffectObject` (0x007E6085).
pub(crate) const INITIAL_AI_LEVEL: i32 = 0;

/// The level [`update_ai_level`] chooses: a placeable that exists (`GetPlaceableById` of its own id gives itself) and
/// is active (`active`: the +0x70 subobject's slot 0x6C, `CALL EDX` at 0x0074D868, `CCObject::IsActive` 0x00699FA0,
/// vtable 0x00B1BF5C) is at level 0, or 1 if it is alive (`ForScript_IsDead` 0) and in the area the controlled creature
/// is in (+0x254 against `GetControlledCreatureAreaId`); any other is -1 (`ForScript_SetAILevel` takes it).
pub fn chosen_ai_level(active: bool, dead: bool, in_controlled_area: bool) -> i32 {
    match (active, !dead && in_controlled_area) {
        (false, _) => -1,
        (true, false) => 0,
        (true, true) => 1,
    }
}
